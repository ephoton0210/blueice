// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
'use strict';
const assert = require('node:assert/strict');
const path = require('node:path');
const test = require('node:test');
const legacy = require('../../development/browser_core/phase-18-bluets/tools/oracle_shards.cjs');
const { SHARDS, commands } = require('./windows-oracle-shards.cjs');

const root = path.resolve(__dirname, '../..');
const integrationShards = SHARDS.filter((shard) => shard !== 'unit');

function integrationTargets(command) {
    return command.flatMap((arg, index) => arg === '--test' ? [`${command[3]}:${command[index + 1]}`] : []);
}

test('Windows shards preserve every integration target exactly once', () => {
    const original = legacy.SHARDS.flatMap((shard) => legacy.commands(root, shard)).flatMap(integrationTargets);
    const split = integrationShards.flatMap((shard) => commands(root, shard)).flatMap(integrationTargets);
    assert.deepEqual(split.slice().sort(), original.sort());
    assert.equal(new Set(split).size, split.length);
});

test('the large GE2 and GE5 suites run in separate jobs', () => {
    for (const shard of ['ge2', 'ge5-1', 'ge5-2', 'ge5-3']) {
        const targets = commands(root, shard).flatMap(integrationTargets);
        assert.ok(targets.length > 0, `${shard} has no test targets`);
        assert.ok(targets.every((name) => name.split(':')[1].startsWith(shard.split('-')[0] + '_')));
    }
    assert.ok(commands(root, 'other').flatMap(integrationTargets).every((name) => !/:ge[25]_/.test(name)));
});

test('the unit job covers the non-integration Cargo targets for both crates', () => {
    const packages = ['-p', 'blueice-bluets', '-p', 'blueice-bluets-bluejs'];
    assert.deepEqual(commands(root, 'unit'), [
        ['cargo', 'test', ...packages, '--lib', '--bins', '--examples', '--no-fail-fast', '--', '--ignored'],
        ['cargo', 'test', ...packages, '--doc', '--no-fail-fast', '--', '--ignored'],
    ]);
});

test('commands run all ignored tests in their selected Cargo targets', () => {
    for (const shard of SHARDS) {
        for (const command of commands(root, shard)) {
            assert.ok(command.includes('--no-fail-fast'));
            assert.deepEqual(command.slice(-2), ['--', '--ignored']);
        }
    }
});
