// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const test = require('node:test');
const { compilerPath } = require('./ge5_inputs.cjs');
const { oracleCommands, appendEnvironment, appendGe5Environment } = require('./select_oracle_commands.cjs');

test('selects explicit npm shims on Windows and Unix', () => {
    const root = path.join('temporary root', 'bluets-oracles');
    assert.deepEqual(oracleCommands(root, 'win32'), {
        typescript: path.join(root, 'node_modules', '.bin', 'tsc.cmd'),
        acorn: path.join(root, 'node_modules', '.bin', 'acorn.cmd'),
    });
    assert.deepEqual(oracleCommands(root, 'darwin'), {
        typescript: path.join(root, 'node_modules', '.bin', 'tsc'),
        acorn: path.join(root, 'node_modules', '.bin', 'acorn'),
    });
});

test('exports both absolute commands through the Actions environment file', () => {
    const directory = fs.mkdtempSync(path.join(os.tmpdir(), 'bluets-oracle-env-'));
    const file = path.join(directory, 'github-env');
    try {
        const commands = oracleCommands(path.join(directory, 'installed oracles'), 'win32');
        appendEnvironment(file, commands);
        assert.equal(fs.readFileSync(file, 'utf8'),
            `BLUEICE_BLUETSC_ORACLE=${commands.typescript}\n` +
            `BLUEICE_ACORN_ORACLE=${commands.acorn}\n`);
    } finally {
        fs.rmSync(directory, { recursive: true, force: true });
    }
});

test('exports the real compiler digest and a fresh directory for GE5 observations', () => {
    const directory = fs.mkdtempSync(path.join(os.tmpdir(), 'bluets-oracle-env-'));
    const file = path.join(directory, 'github-env');
    const executable = path.join(directory, 'bluetsc.exe');
    try {
        fs.writeFileSync(executable, 'abc');
        const artifact = {
            reason: 'compiler-artifact',
            target: { name: 'bluetsc', kind: ['bin'] },
            profile: { test: false },
            executable,
        };
        appendGe5Environment(file, directory, [
            { ...artifact, profile: { test: true }, executable: path.join(directory, 'harness.exe') },
            artifact,
        ]);
        const environment = Object.fromEntries(fs.readFileSync(file, 'utf8').trim().split('\n')
            .map(line => line.split('=')));
        assert.equal(environment.BLUEICE_GE5_CLI_BINARY, executable);
        assert.equal(environment.BLUEICE_GE5_EXPECTED_COMPILER_SHA256,
            'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad');
        const observations = environment.BLUEICE_GE5_ADJACENT_OBSERVATION_DIRECTORY;
        assert.equal(path.dirname(observations), directory);
        assert.deepEqual(fs.readdirSync(observations), []);
    } finally {
        fs.rmSync(directory, { recursive: true, force: true });
    }
});

test('selects the built GE5 compiler on Windows and Unix', () => {
    const root = path.resolve('workspace');
    const built = path.join(root, 'artifacts', 'real-bluetsc.exe');
    assert.equal(compilerPath(root, { BLUEICE_GE5_CLI_BINARY: built }, 'win32'), built);
    assert.equal(compilerPath(root, {}, 'win32'), path.join(root, 'target', 'debug', 'bluetsc.exe'));
    assert.equal(compilerPath(root, {}, 'linux'), path.join(root, 'target', 'debug', 'bluetsc'));
});
