/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

const assert = require("node:assert/strict");
const { spawnSync } = require("node:child_process");
const { mkdtempSync, realpathSync, rmSync, symlinkSync } = require("node:fs");
const { tmpdir } = require("node:os");
const { join } = require("node:path");
const { test } = require("node:test");

const runner = join(__dirname, "run-workspace-test-shard.cjs");

test("workspace shards partition Cargo harnesses and preserve their invocation", (t) => {
  const cwd = mkdtempSync(join(tmpdir(), "workspace shard "));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));

  for (const [pkg, name, selected] of [
    ["blueice-bluets", "ge5_source_maps-0123456789abcdef", ["bluets-ge", "bluets-ge5"]],
    ["blueice-bluets", "ge2_module_helpers-0123456789abcdef", ["bluets-ge", "bluets-ge1-4"]],
    ["blueice-bluets", "diagnostics_matrix-0123456789abcdef", ["bluets-ge", "bluets-ge1-4"]],
    ["blueice-bluets", "option_combinations_oracle-0123456789abcdef", ["workspace", "workspace-bluets"]],
    ["another-crate", "ge4_options-0123456789abcdef", ["workspace", "workspace-rest"]],
  ]) {
    const executable = join(cwd, name);
    symlinkSync(process.execPath, executable);
    for (const shard of ["workspace", "workspace-bluets", "workspace-rest", "bluets-ge", "bluets-ge1-4", "bluets-ge5"]) {
      const child = spawnSync(process.execPath, [
        runner, shard, executable, "-p",
        "JSON.stringify([process.cwd(), process.env.CARGO_PKG_NAME, process.argv[1]])",
        "argument with spaces",
      ], { cwd, env: { ...process.env, CARGO_PKG_NAME: pkg }, encoding: "utf8" });
      assert.equal(child.status, 0, child.stderr);
      assert.equal(child.stdout.trim(), selected.includes(shard)
        ? JSON.stringify([realpathSync(cwd), pkg, "argument with spaces"])
        : "", `${pkg}/${name} (${shard})`);
    }
  }
});

test("workspace runner returns harness failures and rejects an invalid shard", () => {
  const run = (shard) => spawnSync(process.execPath, [
    runner, shard, process.execPath, "-e", "process.exit(17)",
  ], { env: { ...process.env, CARGO_PKG_NAME: "blueice-bluets" }, encoding: "utf8" });
  assert.equal(run("workspace").status, 17);
  assert.equal(run("workspace-bluets").status, 17);
  assert.equal(run("workspace-rest").status, 0);
  const invalid = run("unknown");
  assert.equal(invalid.status, 1);
  assert.match(invalid.stderr, /Unknown workspace test shard/);
});
