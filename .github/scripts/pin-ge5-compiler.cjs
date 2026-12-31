// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

'use strict';

const { createHash } = require('node:crypto');
const fs = require('node:fs');
const path = require('node:path');

const {
    BLUEICE_GE5_CLI_BINARY: compiler,
    BLUEICE_GE5_EXPECTED_COMPILER_SHA256: expectedDigest,
    GITHUB_ENV: githubEnv,
    RUNNER_TEMP: runnerTemp,
} = process.env;
if (!compiler || !expectedDigest || !githubEnv || !runnerTemp) {
    throw new Error('The selected GE5 compiler, its digest, and the runner environment are required');
}

// Package-scoped shard builds can relink the executable in Cargo's target directory.
const directory = fs.mkdtempSync(path.join(runnerTemp, 'bluets-ge5-compiler-'));
const pinned = path.join(directory, path.basename(compiler));
fs.copyFileSync(compiler, pinned);
const actualDigest = createHash('sha256').update(fs.readFileSync(pinned)).digest('hex');
if (actualDigest !== expectedDigest) {
    throw new Error('The GE5 compiler does not match the selected digest');
}
fs.appendFileSync(githubEnv, `BLUEICE_GE5_CLI_BINARY=${pinned}\n`);
