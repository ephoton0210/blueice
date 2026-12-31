// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
'use strict';

const assert = require('node:assert/strict');
const { execFileSync, spawnSync } = require('node:child_process');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const test = require('node:test');
const { pathToFileURL } = require('node:url');
const { ensureInventorySource } = require('./ensure-bluets-inventory-source.cjs');

const measurementPath = 'development/browser_core/phase-18-bluets/COMPATIBILITY_MEASUREMENT.json';

function git(cwd, args) {
    return execFileSync('git', args, { cwd, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }).trim();
}

function putMeasurement(root, revision, tree) {
    const filename = path.join(root, measurementPath);
    fs.mkdirSync(path.dirname(filename), { recursive: true });
    fs.writeFileSync(filename, JSON.stringify({
        runner_base_revision: revision,
        source_revision: `backend-tree:${tree}`,
    }));
}

function shallowFixture(t) {
    const directory = fs.mkdtempSync(path.join(os.tmpdir(), 'bluets-source-pin-'));
    t.after(() => fs.rmSync(directory, { recursive: true, force: true }));
    const origin = path.join(directory, 'origin');
    const checkout = path.join(directory, 'checkout');
    fs.mkdirSync(path.join(origin, 'backend'), { recursive: true });
    git(origin, ['init', '--quiet']);
    git(origin, ['config', 'user.name', 'BlueTS inventory test']);
    git(origin, ['config', 'user.email', 'inventory-test@example.invalid']);
    git(origin, ['config', 'commit.gpgsign', 'false']);
    const input = path.join(origin, 'backend', 'source.rs');
    fs.writeFileSync(input, '// measured source\n');
    git(origin, ['add', 'backend']);
    git(origin, ['commit', '--quiet', '-m', 'Measure backend tree']);
    const revision = git(origin, ['rev-parse', 'HEAD']);
    const tree = git(origin, ['rev-parse', 'HEAD:backend']);
    fs.writeFileSync(input, '// later backend changes\n');
    putMeasurement(origin, revision, tree);
    git(origin, ['add', 'backend', measurementPath]);
    git(origin, ['commit', '--quiet', '-m', 'Land unrelated backend changes']);
    git(directory, ['clone', '--quiet', '--depth=1', pathToFileURL(origin).href, checkout]);
    assert.equal(git(checkout, ['rev-parse', '--is-shallow-repository']), 'true');
    assert.notEqual(spawnSync('git', ['cat-file', '-t', tree], { cwd: checkout }).status, 0);
    return { checkout, revision, tree };
}

test('fills in the measured tree without replacing a shallow CI checkout', (t) => {
    const { checkout, revision, tree } = shallowFixture(t);
    const head = git(checkout, ['rev-parse', 'HEAD']);
    const refs = git(checkout, ['show-ref']);
    ensureInventorySource(checkout);
    assert.equal(git(checkout, ['cat-file', '-t', tree]), 'tree');
    assert.equal(git(checkout, ['rev-parse', `${revision}:backend`]), tree);
    assert.equal(git(checkout, ['rev-parse', 'HEAD']), head);
    assert.equal(git(checkout, ['show-ref']), refs);
    assert.equal(git(checkout, ['status', '--porcelain']), '');

    git(checkout, ['remote', 'remove', 'origin']);
    assert.doesNotThrow(() => ensureInventorySource(checkout));
});

test('fails closed when the measurement revision does not name the recorded backend tree', (t) => {
    const { checkout, revision } = shallowFixture(t);
    putMeasurement(checkout, revision, '0'.repeat(40));
    assert.throws(() => ensureInventorySource(checkout), /does not contain the recorded backend tree/);
});

test('requires exact object IDs before attempting a fetch', (t) => {
    const { checkout, tree } = shallowFixture(t);
    putMeasurement(checkout, 'refs/heads/main', tree);
    assert.throws(() => ensureInventorySource(checkout), /invalid BlueTS inventory source pin/);
});
