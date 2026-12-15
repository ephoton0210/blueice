// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

import assert from "node:assert/strict";
import { once } from "node:events";
import { createConnection } from "node:net";
import test from "node:test";
import { setTimeout as delay } from "node:timers/promises";
import { serveHtml } from "../src/serve-fixture.js";

test("fixture cleanup releases a connection with an unfinished request", { timeout: 5_000 }, async (t) => {
  const fixture = await serveHtml("<p>fixture</p>");
  const { hostname, port } = new URL(fixture.url);
  const connection = createConnection({ host: hostname, port: Number(port) });

  const timeout = new AbortController();
  let closing;
  try {
    await once(connection, "connect", { signal: t.signal });
    const response = once(connection, "data", { signal: t.signal });
    connection.write("POST / HTTP/1.1\r\nHost: localhost\r\nContent-Length: 100\r\n\r\npartial");
    await response;

    closing = fixture.close();
    const closed = await Promise.race([
      closing.then(() => true),
      delay(1_000, false, { signal: timeout.signal }),
    ]);
    assert.equal(closed, true, "fixture cleanup must not wait for the remaining request body");
  } finally {
    timeout.abort();
    connection.destroy();
    await (closing ?? fixture.close());
  }
});
