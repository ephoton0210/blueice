// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

import assert from "node:assert/strict";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { setTimeout as delay } from "node:timers/promises";
import { BlueIceRuntime } from "../src/blueice-runtime.js";

const listener = `#!/usr/bin/env node
const { mkdirSync, writeFileSync } = require("node:fs");
const { createServer } = require("node:net");
const { basename, join } = require("node:path");
const directory = process.env.XDG_RUNTIME_DIR;
const launcher = basename(process.argv[1]) === "launcher.cjs";
const role = launcher ? "launcher" : "gatekeeper";
const socket = launcher ? "core.sock" : "ai-gatekeeper.sock";
mkdirSync(join(directory, "blueice"), { recursive: true });
writeFileSync(join(directory, role + ".pid"), String(process.pid));
createServer(connection => connection.end()).listen(join(directory, "blueice", socket));
`;

test("closes the gatekeeper after the launcher has already exited by signal", { timeout: 10_000 }, async (t) => {
  const directory = await mkdtemp(join(tmpdir(), "bi-"));
  const launcher = join(directory, "launcher.cjs");
  const gatekeeper = join(directory, "gatekeeper.cjs");
  const environment = {
    XDG_RUNTIME_DIR: directory,
    BLUEICE_LAUNCHER_BIN: launcher,
    BLUEICE_GATEKEEPER_BIN: gatekeeper,
  };
  const previous = Object.fromEntries(Object.keys(environment).map((name) => [name, process.env[name]]));
  Object.assign(process.env, environment);

  const pidFor = async (role) => Number(await readFile(join(directory, `${role}.pid`), "utf8"));
  t.after(async () => {
    for (const role of ["launcher", "gatekeeper"]) {
      try {
        process.kill(await pidFor(role), "SIGKILL");
      } catch (error) {
        if (error.code !== "ENOENT" && error.code !== "ESRCH") throw error;
      }
    }
    for (const [name, value] of Object.entries(previous)) {
      if (value === undefined) delete process.env[name];
      else process.env[name] = value;
    }
    await rm(directory, { recursive: true, force: true });
  });

  await Promise.all([launcher, gatekeeper].map((path) => writeFile(path, listener, { mode: 0o700 })));
  const runtime = await BlueIceRuntime.ensureReady();
  const launcherPid = await pidFor("launcher");
  const gatekeeperPid = await pidFor("gatekeeper");
  process.kill(launcherPid, "SIGTERM");
  while (true) {
    try {
      process.kill(launcherPid, 0);
    } catch (error) {
      if (error.code !== "ESRCH") throw error;
      break;
    }
    await delay(20, undefined, { signal: t.signal });
  }

  const timeout = new AbortController();
  try {
    const closed = await Promise.race([
      runtime.close().then(() => true),
      delay(2_000, false, { signal: timeout.signal }),
    ]);
    assert.equal(closed, true, "cleanup must not wait for a launcher that has already exited");
    assert.throws(() => process.kill(gatekeeperPid, 0), { code: "ESRCH" });
  } finally {
    timeout.abort();
  }
});
