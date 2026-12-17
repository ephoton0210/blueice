/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

const { spawnSync } = require("node:child_process");
const { basename } = require("node:path");

const [shard, executable, ...args] = process.argv.slice(2);
if (shard !== "workspace" && shard !== "bluets-ge") {
  console.error(`Unknown workspace test shard: ${shard}`);
  process.exit(1);
}
if (!executable || !process.env.CARGO_PKG_NAME) {
  console.error("Expected a test executable and its package from Cargo");
  process.exit(1);
}

const target = basename(executable).replace(/-[0-9a-f]+$/, "");
const assigned = process.env.CARGO_PKG_NAME === "blueice-bluets"
  && /^(ge[1-5]_.+|diagnostics_matrix)$/.test(target) ? "bluets-ge" : "workspace";
if (shard === assigned) {
  const result = spawnSync(executable, args, { stdio: "inherit" });
  if (result.error || result.signal) {
    console.error(result.error || `Test executable terminated by ${result.signal}`);
  }
  process.exitCode = result.status ?? 1;
}
