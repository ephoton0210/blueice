// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
'use strict';
const { spawnSync } = require('node:child_process');
const { createHash } = require('node:crypto');
const path = require('node:path');
const legacy = require('../../development/browser_core/phase-18-bluets/tools/oracle_shards.cjs');

const SHARDS = ['core', 'checker', 'project', 'ge2', 'ge5-1', 'ge5-2', 'ge5-3', 'other', 'unit'];
const PACKAGES = ['-p', 'blueice-bluets', '-p', 'blueice-bluets-bluejs'];

function groupOtherTest(name) {
    if (name.startsWith('ge2_')) return 'ge2';
    if (name.startsWith('ge5_')) {
        // Stable across new test files and across runner architectures.
        const hash = createHash('sha256').update(`${name}.rs`).digest();
        return `ge5-${1 + hash[0] % 3}`;
    }
    return 'other';
}

function commands(root, shard) {
    if (shard === 'unit') {
        return [
            ['cargo', 'test', ...PACKAGES, '--lib', '--bins', '--examples', '--no-fail-fast', '--', '--ignored'],
            ['cargo', 'test', ...PACKAGES, '--doc', '--no-fail-fast', '--', '--ignored'],
        ];
    }
    if (shard !== 'other' && legacy.SHARDS.includes(shard)) return legacy.commands(root, shard);

    const result = [];
    for (const { package: name, tests } of legacy.plan(root).other) {
        const selected = tests.filter((file) => groupOtherTest(file) === shard);
        if (selected.length) {
            result.push(['cargo', 'test', '-p', name, ...selected.flatMap((file) => ['--test', file]),
                '--no-fail-fast', '--', '--ignored']);
        }
    }
    return result;
}

function main(shard) {
    if (!SHARDS.includes(shard)) throw new Error(`Unknown Windows Oracle shard: ${shard}`);
    const root = path.resolve(__dirname, '../..');
    let failed = false;
    for (const [command, ...args] of commands(root, shard)) {
        console.log(`::group::${command} ${args.join(' ')}`);
        const result = spawnSync(command, args, { cwd: root, stdio: 'inherit' });
        console.log('::endgroup::');
        if (result.error) console.error(result.error);
        if (result.status !== 0) failed = true;
    }
    if (failed) process.exitCode = 1;
}

if (require.main === module) main(process.argv[2]);
module.exports = { SHARDS, commands };
