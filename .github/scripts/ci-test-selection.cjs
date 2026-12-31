/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

const { execFileSync, spawnSync } = require("node:child_process");
const { appendFileSync } = require("node:fs");
const path = require("node:path");

const packageName = /^[A-Za-z0-9][A-Za-z0-9_-]*$/;
const revision = /^[0-9a-f]{40}$/;
const blueTs = "blueice-bluets";
const blueTsShards = new Set(["workspace-bluets", "bluets-ge", "bluets-ge1-4", "bluets-ge5"]);
const workspaceShards = new Set(["", "workspace", "workspace-rest", ...blueTsShards]);

// Cargo metadata cannot see tests that launch another workspace executable or
// read another package's source directly. Keep these edges in the reverse walk.
const testConsumers = {
  "blueice-engine": ["blueice-automation", "blueice-launcher", "blueice-frontend-reference"],
  "blueice-bluets-bluejs": [blueTs],
};
const externalTestInputs = new Map([
  ["backend/core/engine/tests/compiler_program_roots.rs", blueTs],
]);

function changedRustFiles(diff) {
  let decoded;
  try {
    decoded = new TextDecoder("utf-8", { fatal: true }).decode(diff);
  } catch {
    return null;
  }
  const fields = decoded.split("\0");
  if (fields.pop() !== "" || fields.length === 0 || fields.length % 2 !== 0) return null;

  const paths = [];
  for (let i = 0; i < fields.length; i += 2) {
    // --no-renames makes deletions (including a rename's old path) explicit.
    // A regular Rust source edit or addition is the only supported shape.
    const header = fields[i];
    const file = fields[i + 1];
    if (!/^:(?:100644 100644 [0-9a-f]+ [0-9a-f]+ M|000000 100644 [0-9a-f]+ [0-9a-f]+ A)$/.test(header) ||
        !file.endsWith(".rs") || /[\\\r\n]/.test(file) ||
        file.split("/").some((part) => !part || part === "." || part === "..") ||
        path.posix.basename(file) === "build.rs") {
      return null;
    }
    paths.push(file);
  }
  return paths;
}

function planPackages(metadata, files, root) {
  if (!files?.length || metadata?.workspace_root !== root ||
      !Array.isArray(metadata.workspace_members) || !Array.isArray(metadata.packages)) return null;

  const packages = new Map();
  const directories = new Map();
  const reverseDeps = new Map();
  const members = new Set(metadata.workspace_members);
  for (const entry of metadata.packages) {
    if (!members.has(entry.id)) continue;
    if (typeof entry.name !== "string" || !packageName.test(entry.name) || packages.has(entry.name) ||
        typeof entry.manifest_path !== "string" || !path.isAbsolute(entry.manifest_path) ||
        !Array.isArray(entry.dependencies) || !Array.isArray(entry.targets)) return null;
    const directory = path.dirname(entry.manifest_path);
    const relative = path.relative(root, directory);
    if (!relative.startsWith(`backend${path.sep}`) || directories.has(directory)) return null;
    packages.set(entry.name, entry);
    directories.set(directory, entry.name);
    reverseDeps.set(entry.name, new Set());
  }
  if (!packages.size || packages.size !== members.size) return null;

  for (const [name, entry] of packages) {
    // All declared local edges matter, including optional, target-specific,
    // development and build dependencies; CI uses several runner targets.
    for (const dependency of entry.dependencies) {
      if (dependency.path == null) continue;
      const producer = directories.get(dependency.path);
      if (!producer) return null;
      reverseDeps.get(producer).add(name);
    }
  }
  for (const [producer, consumers] of Object.entries(testConsumers)) {
    if (!packages.has(producer)) continue;
    for (const consumer of consumers) {
      if (!packages.has(consumer)) return null;
      reverseDeps.get(producer).add(consumer);
    }
  }

  const owners = [...directories].map(([directory, name]) => [
    path.relative(root, directory).split(path.sep).join("/") + "/", name,
  ]).sort(([a], [b]) => b.length - a.length);
  const affected = new Set();
  for (const file of files) {
    const owner = owners.find(([prefix]) => file.startsWith(prefix));
    if (!owner || !/^(?:src|tests|examples|benches)\/.+\.rs$/.test(file.slice(owner[0].length))) return null;
    affected.add(owner[1]);
    const consumer = externalTestInputs.get(file);
    if (consumer) {
      if (!packages.has(consumer)) return null;
      affected.add(consumer);
    }
  }
  // Set iteration also visits packages added during the walk. Each package
  // appears once even when test consumers create cycles.
  for (const name of affected) {
    for (const consumer of reverseDeps.get(name)) affected.add(consumer);
  }
  if (affected.size === packages.size) return null;

  const selected = [...affected].sort();
  const doctestPackages = selected.filter((name) =>
    packages.get(name).targets.some((target) => target.doctest === true));
  return { packages: selected, doctestPackages };
}

function selectTestPlan() {
  const { GITHUB_EVENT_NAME, GITHUB_SHA, PR_BASE } = process.env;
  if (GITHUB_EVENT_NAME !== "pull_request" || !revision.test(PR_BASE) || !revision.test(GITHUB_SHA)) return null;
  const options = { timeout: 30000, maxBuffer: 8 * 1024 * 1024 };
  try {
    const parents = execFileSync("git", ["rev-list", "--parents", "-n", "1", "HEAD"], options)
      .toString().trim().split(" ");
    // Select from the exact merge checkout against its first parent, which
    // must be the base GitHub supplied for this pull-request event.
    if (parents.length !== 3 || parents[0] !== GITHUB_SHA || parents[1] !== PR_BASE) return null;
    const diff = execFileSync("git", ["diff", "--no-renames", "--raw", "-z", PR_BASE, GITHUB_SHA, "--"], options);
    const files = changedRustFiles(diff);
    if (!files) return null;
    const metadata = JSON.parse(execFileSync("cargo", [
      "metadata", "--locked", "--offline", "--no-deps", "--format-version", "1",
    ], options));
    return planPackages(metadata, files, process.cwd());
  } catch {
    console.log("Unable to establish affected packages; run the full test suite.");
    return null;
  }
}

function cargoTestArgs(encoded, shard, args) {
  if (!encoded) return ["test", "--workspace", ...args];
  if (!workspaceShards.has(shard)) throw new Error("Unknown CI workspace shard");

  const { packages, doctestPackages } = JSON.parse(encoded);
  if (!Array.isArray(packages) || !packages.length ||
      packages.some((name) => typeof name !== "string" || !packageName.test(name)) ||
      new Set(packages).size !== packages.length ||
      !Array.isArray(doctestPackages) || new Set(doctestPackages).size !== doctestPackages.length ||
      doctestPackages.some((name) => !packages.includes(name))) {
    throw new Error("Invalid affected Cargo test plan");
  }
  let selected = args.includes("--doc") ? doctestPackages : packages;
  if (blueTsShards.has(shard)) selected = selected.filter((name) => name === blueTs);
  if (shard === "workspace-rest") selected = selected.filter((name) => name !== blueTs);
  return selected.length ? ["test", "--locked", ...selected.flatMap((name) => ["-p", name]), ...args] : null;
}

if (require.main === module) {
  const [command, ...args] = process.argv.slice(2);
  if (command === "select") {
    const plan = selectTestPlan();
    const summary = plan ? `Affected Rust packages: ${plan.packages.join(", ")}` : "Full workspace Rust tests";
    appendFileSync(process.env.GITHUB_OUTPUT, `test_plan=${plan ? JSON.stringify(plan) : ""}\n`);
    if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, `${summary}\n`);
    console.log(summary);
  } else if (command === "test") {
    const cargoArgs = cargoTestArgs(process.env.BLUEICE_CI_TEST_PLAN, process.env.WORKSPACE_SHARD ?? "", args);
    if (cargoArgs) {
      const result = spawnSync("cargo", cargoArgs, { stdio: "inherit" });
      if (result.error || result.signal) console.error(result.error || `Cargo terminated by ${result.signal}`);
      process.exitCode = result.status ?? 1;
    } else {
      console.log("No affected packages belong to this test shard.");
    }
  } else {
    throw new Error("Expected select or test");
  }
}

module.exports = { changedRustFiles, planPackages, cargoTestArgs };
