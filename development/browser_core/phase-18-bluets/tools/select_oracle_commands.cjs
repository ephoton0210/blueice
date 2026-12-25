// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

const fs = require('node:fs');
const path = require('node:path');
const { createHash } = require('node:crypto');
const { execFileSync } = require('node:child_process');
const { compilerExecutable } = require('./measure_compatibility_cases.cjs');
const repository = path.resolve(__dirname, '../../../..');
const loadTypeScript = require(path.join(repository,
    'backend/bluets/tests/fixtures/oracle_support/load_typescript.cjs'));
const loadAcorn = require(path.join(repository,
    'backend/bluets/tests/fixtures/oracle_support/load_acorn.cjs'));

function oracleCommands(installRoot, platform = process.platform) {
    const suffix = platform === 'win32' ? '.cmd' : '';
    const bin = path.join(installRoot, 'node_modules', '.bin');
    return {
        typescript: path.join(bin, `tsc${suffix}`),
        acorn: path.join(bin, `acorn${suffix}`),
    };
}

function appendEnvironment(file, commands) {
    fs.appendFileSync(file,
        `BLUEICE_BLUETSC_ORACLE=${commands.typescript}\n` +
        `BLUEICE_ACORN_ORACLE=${commands.acorn}\n`);
}

function appendGe5Environment(file, temp, messages) {
    const compiler = compilerExecutable(messages);
    const digest = createHash('sha256').update(fs.readFileSync(compiler)).digest('hex');
    const observations = fs.mkdtempSync(path.join(temp, 'bluets-ge5-'));
    fs.appendFileSync(file,
        `BLUEICE_GE5_CLI_BINARY=${compiler}\n` +
        `BLUEICE_GE5_EXPECTED_COMPILER_SHA256=${digest}\n` +
        `BLUEICE_GE5_ADJACENT_OBSERVATION_DIRECTORY=${observations}\n`);
}

function main() {
    if (!process.env.RUNNER_TEMP || !process.env.GITHUB_ENV) {
        throw new Error('RUNNER_TEMP and GITHUB_ENV must be set by GitHub Actions');
    }
    const commands = oracleCommands(path.join(process.env.RUNNER_TEMP, 'bluets-oracles'));
    const ts = loadTypeScript(commands.typescript);
    const acorn = loadAcorn(commands.acorn);
    if (!fs.statSync(loadTypeScript.cliPath(commands.typescript)).isFile()) {
        throw new Error('Pinned TypeScript CLI is missing');
    }
    appendEnvironment(process.env.GITHUB_ENV, commands);
    process.stdout.write(`Pinned TypeScript ${ts.version}, Acorn ${acorn.version}\n`);
    const bluetsOnly = process.argv.includes('--ge5-bluets-only');
    if (process.argv.includes('--ge5') || bluetsOnly) {
        const artifacts = execFileSync('cargo', [
            'test', '--locked', '--no-run', '-p', 'blueice-bluets',
            ...(!bluetsOnly ? ['-p', 'blueice-bluets-bluejs'] : []), '--message-format=json',
        ], {
            cwd: repository,
            encoding: 'utf8',
            maxBuffer: 32 * 1024 * 1024,
            stdio: ['ignore', 'pipe', 'inherit'],
        });
        const messages = artifacts.split(/\r?\n/).filter(Boolean).map(JSON.parse);
        appendGe5Environment(process.env.GITHUB_ENV, process.env.RUNNER_TEMP, messages);
    }
}

if (require.main === module) main();
module.exports = { oracleCommands, appendEnvironment, appendGe5Environment };
