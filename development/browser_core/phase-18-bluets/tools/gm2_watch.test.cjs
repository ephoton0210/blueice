// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

const assert = require('node:assert/strict');
const path = require('node:path');
const test = require('node:test');
const loadTypeScript = require('../../../../backend/bluets/tests/fixtures/oracle_support/load_typescript.cjs');
const {watch} = require('../../../../backend/bluets/tests/fixtures/gm2_build_interop/cases.json');
const observe = require('./gm2_observations.cjs');
const {run} = require('./gm2_watch.cjs');

test('a package deletion settles after separate native file watcher notifications', async () => {
  const ts = loadTypeScript(process.env.BLUEICE_BLUETSC_ORACLE || 'tsc');
  assert.equal(ts.version, '5.9.3');
  const workflow = watch.find(value => value.id === 'package-commonjs');
  const delayed = new Set();
  let deleting = false;
  const system = {...ts.sys, watchFile(filename, callback, ...options) {
    if (!/(?:[/\\]src[/\\]main\.ts|[/\\]tsconfig\.json)$/.test(filename)) {
      return ts.sys.watchFile(filename, callback, ...options);
    }
    const pending = new Set();
    const watcher = ts.sys.watchFile(filename, (...args) => {
      if (!deleting) {
        callback(...args);
        return;
      }
      delayed.add(path.basename(filename));
      // Deliver config and source notifications after the deletion can start a build.
      const timer = setTimeout(() => {
        pending.delete(timer);
        callback(...args);
      }, 900);
      pending.add(timer);
    }, ...options);
    return {close() {
      for (const timer of pending) clearTimeout(timer);
      watcher.close();
    }};
  }};
  const rows = await run({...ts, sys: system}, workflow, (root, _workflow, inputs, compilation) => {
    const outputs = observe.collect(root, inputs);
    if (deleting) {
      assert.equal(compilation.exit, 0);
      assert.match(outputs['out/main.d.ts'], /from 'pkg';/);
    }
    return {...compilation, outputs};
  }, row => {
    if (row.step === 'burst') deleting = true;
  });
  assert.deepEqual(rows.map(row => row.id), workflow.steps.map(step => step.id));
  assert.deepEqual(delayed, new Set(['main.ts', 'tsconfig.json']));
  assert.deepEqual(rows.at(-1).events, [{kind: 'build', project: 'tsconfig.json'}]);
});
