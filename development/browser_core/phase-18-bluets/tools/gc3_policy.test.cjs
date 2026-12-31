// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

const test = require('node:test'), assert = require('node:assert/strict');
const {ownerDenial, verify} = require('./gc3_policy.cjs');
const {executionError, executionScript, redactCaptureRoot} = require('./gc3_protocol.cjs');
const native = require('../../../../backend/bluets/tests/fixtures/gc3_compositions/reference.json');

test('physical framing equals every frozen Native execution command', () => {
  for (const row of native.cases.filter(row => row.execution)) {
    assert.equal(executionScript(row.execution.format === 'ESM'), row.execution.command[2]);
  }
});

test('capture root aliases preserve the exact framed execution error', () => {
  const row = native.cases.find(value => value.execution?.stderr.includes('Require stack:'));
  const expected = row.execution.stderr;
  for (const root of ['/private/tmp/native-capture', 'D:\\a\\_temp\\native-capture']) {
    const record = JSON.parse(expected);
    record.message = record.message.replace(/<root>\/[^\n]+/g, value => {
      const path = value.replace('<root>', root);
      return root.includes('\\') ? path.replaceAll('/', '\\') : path;
    });
    assert.equal(executionError(JSON.stringify(record) + '\n', ['/tmp/native-capture', root]), expected);
  }
  assert.equal(executionError('unframed stderr\n', ['/tmp/native-capture']), 'unframed stderr\n');
});

test('Windows verbatim fixture paths retain the full Native diagnostic', () => {
  const row = native.cases.find(value => value.id ===
    'jsx-provider-missing-runtime-declarations/missing-runtime-declarations-prod-node16-cjs');
  const expected = row.diagnostics.find(value => value.message.includes('<root>/')).message;
  const unrelated = String.raw`\\?\D:\another-fixture\file.cjs`;
  for (const [root, verbatim] of [
    [String.raw`D:\a\_temp\gc3-capture`, String.raw`\\?\D:\a\_temp\gc3-capture`],
    [String.raw`\\server\share\gc3-capture`, String.raw`\\?\UNC\server\share\gc3-capture`],
  ]) {
    for (const separator of ['\\', '/']) {
      const message = expected.replace(/<root>\/[^']+/g, file =>
        file.replace('<root>', verbatim).replaceAll('/', separator));
      assert.equal(redactCaptureRoot(message, [root]), expected);
    }
    assert.equal(redactCaptureRoot(unrelated, [root]), unrelated);
  }
});

test('owner denial cannot be satisfied by a generic compiler rejection', () => {
  const row = {verdict: 'reject', compiler: {exit: 1}, files: [], options: {lib: ['ES2022', 'DOM']},
    rawDiagnostics: [{btsCode: 'BTS1001', rawMessage: 'unsupported compiler option `lib` value `DOM`'}],
    unstructuredDiagnosticLines: [], authoredInputMutations: []};
  const role = {reason: 'Host libraries remain owner supplied'};
  assert(ownerDenial(row, role));
  for (const change of [{compiler: {exit: 2}}, {compiler: {exit: 1, signal: 'SIGABRT'}},
    {files: ['unexpected.js']}, {rawDiagnostics: [{btsCode: 'BTS1001', rawMessage: 'unrelated parse failure'}]},
    {unstructuredDiagnosticLines: ['panic']}, {authoredInputMutations: ['changed']}]) {
    assert.equal(ownerDenial({...row, ...change}, role), false);
  }
  assert.equal(ownerDenial(row, {reason: 'unknown policy'}), false);
});

test('partial or duplicated case reports never establish complete acceptance', () => {
  assert.throws(() => verify({cases: []}, {caseRoles: {}}, native), /every frozen row/);
  assert.throws(() => verify({cases: native.cases}, {caseRoles: {}}, native));
});
