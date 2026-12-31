// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

'use strict';

const assert = require('node:assert/strict');
const { spawnSync } = require('node:child_process');
const { createHash } = require('node:crypto');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const test = require('node:test');

function fixture(t) {
    const directory = fs.mkdtempSync(path.join(os.tmpdir(), 'BlueTSC runner '));
    t.after(() => fs.rmSync(directory, { recursive: true, force: true }));
    const compiler = path.join(directory, 'bluetsc.exe');
    const githubEnv = path.join(directory, 'github.env');
    const original = 'the compiler selected by Cargo';
    const digest = createHash('sha256').update(original).digest('hex');
    fs.writeFileSync(compiler, original);
    return { directory, compiler, githubEnv, original, digest };
}

function pin({ directory, compiler, githubEnv }, digest) {
    return spawnSync(process.execPath, [path.join(__dirname, 'pin-ge5-compiler.cjs')], {
        encoding: 'utf8',
        env: {
            ...process.env,
            RUNNER_TEMP: directory,
            GITHUB_ENV: githubEnv,
            BLUEICE_GE5_CLI_BINARY: compiler,
            BLUEICE_GE5_EXPECTED_COMPILER_SHA256: digest,
        },
    });
}

test('the exported compiler still matches the original digest after Cargo replaces its binary', (t) => {
    const files = fixture(t);
    const result = pin(files, files.digest);
    assert.equal(result.status, 0, result.stderr);
    const exported = fs.readFileSync(files.githubEnv, 'utf8');
    const pinned = /^BLUEICE_GE5_CLI_BINARY=(.+)$/m.exec(exported)?.[1];
    assert.ok(pinned);
    assert.notEqual(pinned, files.compiler);
    assert.equal(path.basename(pinned), 'bluetsc.exe');
    assert.equal(path.dirname(path.dirname(pinned)), files.directory);
    fs.writeFileSync(files.compiler, 'the compiler built for a different Cargo package selection');
    assert.equal(fs.readFileSync(pinned, 'utf8'), files.original);
    assert.equal(createHash('sha256').update(fs.readFileSync(pinned)).digest('hex'), files.digest);
});

test('a binary that already differs from the selected digest is rejected before export', (t) => {
    const files = fixture(t);
    fs.writeFileSync(files.compiler, 'a compiler replaced before pinning');
    const result = pin(files, files.digest);
    assert.equal(result.status, 1, result.stderr);
    assert.match(result.stderr, /does not match the selected digest/);
    assert.equal(fs.existsSync(files.githubEnv), false);
});
