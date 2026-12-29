/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

const assert = require("node:assert/strict");
const path = require("node:path");
const { test } = require("node:test");
const { changedRustFiles, planPackages, cargoTestArgs } = require("./ci-test-selection.cjs");

const root = path.resolve("workspace");
function member(name, options = {}) {
  const directory = options.directory ?? `backend/${name}`;
  return {
    id: name,
    name,
    manifest_path: path.join(root, directory, "Cargo.toml"),
    dependencies: (options.dependencies ?? []).map((dependency) => ({
      kind: dependency.kind ?? null,
      optional: dependency.optional ?? false,
      path: path.join(root, dependency.directory),
      target: dependency.target ?? null,
    })),
    targets: [{ kind: [options.binOnly ? "bin" : "lib"], doctest: !options.binOnly }],
  };
}

function metadata(...packages) {
  return { workspace_root: root, workspace_members: packages.map(({ id }) => id), packages };
}

function change(pathname, state = "M", previous = "100644", next = "100644") {
  return Buffer.from(`:${previous} ${next} ${"1".repeat(40)} ${"2".repeat(40)} ${state}\0${pathname}\0`);
}

test("reads regular Rust file additions and edits without splitting paths", () => {
  assert.deepEqual(changedRustFiles(Buffer.concat([
    change("backend/a/src/lib.rs"),
    change("backend/b/tests/more cases.rs", "A", "000000"),
  ])), ["backend/a/src/lib.rs", "backend/b/tests/more cases.rs"]);
});

test("uncertain changes select full CI", () => {
  for (const input of [
    Buffer.alloc(0), change("Cargo.toml"), change("backend/a/build.rs"),
    change("backend/a/src/lib.rs", "D", "100644", "000000"),
    change("backend/a/src/lib.rs", "M", "120000"),
    change("backend/a/src/lib.rs", "R100"),
    change("backend/a/tests/../src/lib.rs"),
    change("backend/a/tests/shared\nfile.rs"),
    Buffer.concat([change("backend/a/tests/lib.rs").subarray(0, -1), Buffer.from([0xff, 0])]),
  ]) {
    assert.equal(changedRustFiles(input), null);
  }
});

test("walks normal, optional, dev, build, and target-specific reverse dependencies", () => {
  const a = member("a");
  const b = member("b", { dependencies: [{ directory: "backend/a", kind: "dev" }] });
  const c = member("c", {
    binOnly: true,
    dependencies: [{ directory: "backend/b", kind: "build", optional: true, target: "cfg(windows)" }],
  });
  const d = member("d");
  const e = member("e", { dependencies: [{ directory: "backend/c" }] });
  const project = metadata(a, b, c, d, e);
  assert.deepEqual(planPackages(project, ["backend/a/src/lib.rs"], root), {
    packages: ["a", "b", "c", "e"], doctestPackages: ["a", "b", "e"],
  });
  assert.deepEqual(planPackages(project, ["backend/d/tests/routes.rs"], root), {
    packages: ["d"], doctestPackages: ["d"],
  });
  assert.equal(planPackages(project, ["backend/a/tools/shared.rs"], root), null);
  assert.equal(planPackages(project, ["backend/unknown/src/lib.rs"], root), null);
});

test("adds audited subprocess and shared test source consumers", () => {
  const engine = member("blueice-engine", { directory: "backend/core/engine" });
  const automation = member("blueice-automation");
  const launcher = member("blueice-launcher");
  const frontend = member("blueice-frontend-reference");
  const bluets = member("blueice-bluets", { directory: "backend/bluets" });
  const bridge = member("blueice-bluets-bluejs", {
    directory: "backend/bluets-bluejs", dependencies: [{ directory: "backend/bluets" }],
  });
  const project = metadata(engine, automation, launcher, frontend, bluets, bridge, member("unrelated"));
  assert.deepEqual(planPackages(project, ["backend/core/engine/src/lib.rs"], root).packages, [
    "blueice-automation", "blueice-engine", "blueice-frontend-reference", "blueice-launcher",
  ]);
  assert.deepEqual(planPackages(project, ["backend/bluets-bluejs/src/lib.rs"], root).packages, [
    "blueice-bluets", "blueice-bluets-bluejs",
  ]);
  assert.ok(planPackages(project, ["backend/core/engine/tests/compiler_program_roots.rs"], root)
    .packages.includes("blueice-bluets"));
  assert.equal(planPackages(metadata(engine), ["backend/core/engine/src/lib.rs"], root), null);
});

test("rejects incomplete workspace metadata and graph entries it cannot resolve", () => {
  const a = member("a", { dependencies: [{ directory: "backend/unlisted" }] });
  const input = metadata(a);
  assert.equal(planPackages(input, ["backend/a/src/lib.rs"], root), null);
  assert.equal(planPackages({ ...input, workspace_members: ["different"] }, ["backend/a/src/lib.rs"], root), null);
  assert.equal(planPackages({ ...input, workspace_root: path.dirname(root) }, ["backend/a/src/lib.rs"], root), null);
});

test("builds the existing full Cargo invocation and filters only affected test runs", () => {
  const ordinary = ["--", "--test-threads=2"];
  const intel = ["--tests", "--config", "target.x86_64-apple-darwin.runner=[\"node\",\"runner with spaces\"]", ...ordinary];
  const docs = ["--doc", ...ordinary];
  const packages = ["blueice-bluets", "blueice-dom", "blueice-launcher"];
  const plan = JSON.stringify({ packages, doctestPackages: ["blueice-bluets", "blueice-dom"] });
  assert.deepEqual(cargoTestArgs("", "", ordinary), ["test", "--workspace", ...ordinary]);
  assert.deepEqual(cargoTestArgs("", "bluets-ge5", intel), ["test", "--workspace", ...intel]);
  assert.deepEqual(cargoTestArgs(plan, "", ordinary), ["test", "--locked", ...packages.flatMap((n) => ["-p", n]), ...ordinary]);
  assert.deepEqual(cargoTestArgs(plan, "workspace-rest", intel), ["test", "--locked", "-p", "blueice-dom", "-p", "blueice-launcher", ...intel]);
  for (const shard of ["workspace-bluets", "bluets-ge1-4", "bluets-ge5"]) {
    assert.deepEqual(cargoTestArgs(plan, shard, intel), ["test", "--locked", "-p", "blueice-bluets", ...intel]);
  }
  assert.deepEqual(cargoTestArgs(plan, "", docs), ["test", "--locked", "-p", "blueice-bluets", "-p", "blueice-dom", ...docs]);
  const binPlan = JSON.stringify({ packages: ["blueice-launcher"], doctestPackages: [] });
  assert.equal(cargoTestArgs(binPlan, "bluets-ge5", intel), null);
  assert.equal(cargoTestArgs(binPlan, "", docs), null);
  assert.throws(() => cargoTestArgs(plan, "unknown", intel));
  assert.throws(() => cargoTestArgs(JSON.stringify({ packages: ["--release"], doctestPackages: [] }), "", ordinary));
  assert.throws(() => cargoTestArgs(JSON.stringify({ packages: ["a"], doctestPackages: ["other"] }), "", docs));
  assert.throws(() => cargoTestArgs(JSON.stringify({ packages: [], doctestPackages: [] }), "", ordinary));
});
