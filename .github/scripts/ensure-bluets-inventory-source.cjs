// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
'use strict';

const { execFileSync, spawnSync } = require('node:child_process');
const { readFileSync } = require('node:fs');
const path = require('node:path');

const measurementPath = 'development/browser_core/phase-18-bluets/COMPATIBILITY_MEASUREMENT.json';

function hasTree(root, tree) {
    const result = spawnSync('git', ['cat-file', '-t', tree], { cwd: root, encoding: 'utf8' });
    if (result.error) throw result.error;
    return result.status === 0 && result.stdout.trim() === 'tree';
}

function ensureInventorySource(root) {
    const { runner_base_revision: revision, source_revision: source } =
        JSON.parse(readFileSync(path.join(root, measurementPath), 'utf8'));
    const tree = /^backend-tree:([0-9a-f]{40})$/.exec(source)?.[1];
    if (typeof revision !== 'string' || !/^[0-9a-f]{40}$/.test(revision) || !tree) {
        throw new Error('invalid BlueTS inventory source pin');
    }
    if (hasTree(root, tree)) return;

    // A merge can change the complete backend tree while preserving every
    // measured input. Keep CI's tested checkout and retrieve the recorded tree.
    execFileSync('git', ['fetch', '--no-tags', '--depth=1', '--no-write-fetch-head', 'origin', revision], {
        cwd: root,
        stdio: 'inherit',
    });
    const backend = execFileSync('git', ['rev-parse', '--verify', `${revision}:backend`], {
        cwd: root,
        encoding: 'utf8',
    }).trim();
    if (backend !== tree || !hasTree(root, tree)) {
        throw new Error('the BlueTS measurement revision does not contain the recorded backend tree');
    }
}

if (require.main === module) ensureInventorySource(path.resolve(__dirname, '../..'));

module.exports = { ensureInventorySource };
