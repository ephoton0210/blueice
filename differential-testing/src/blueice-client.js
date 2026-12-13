// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// A thin wrapper over the official MCP TypeScript/JS SDK
// (`@modelcontextprotocol/sdk`) for talking to `blueice-mcp-server` --
// reused rather than hand-rolling JSON-RPC-over-stdio, the same
// "solved infrastructure" reasoning the Rust side used `rmcp` for
// (`backend/mcp-server`). Exposes exactly the three tool calls this
// harness needs (`navigate`, `get_dom`, `screenshot`), not a general
// MCP-tool-calling facade.

import { existsSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StdioClientTransport } from "@modelcontextprotocol/sdk/client/stdio.js";

const __dirname = dirname(fileURLToPath(import.meta.url));
const UNTRUSTED_PAGE_PREFIX = "The following is content extracted from a web page";
const UNTRUSTED_CONTENT_MARKER = "--- BEGIN UNTRUSTED PAGE CONTENT ---";

/**
 * MCP deliberately prefixes page-derived values with a prompt-injection
 * warning. The harness consumes those values as machine data, so remove only
 * that first, transport-owned prefix; a marker inside the page itself remains
 * ordinary page data after it.
 */
export function unwrapUntrustedPageContent(text) {
  if (!text.startsWith(UNTRUSTED_PAGE_PREFIX)) return text;
  const marker = text.indexOf(UNTRUSTED_CONTENT_MARKER);
  if (marker === -1) return text;
  return text.slice(marker + UNTRUSTED_CONTENT_MARKER.length).replace(/^\r?\n/, "");
}

/**
 * `blueice-mcp-server` lands in the Cargo workspace's shared `target/`
 * dir, same as every other workspace binary. Defaults to the debug
 * profile; override with `BLUEICE_MCP_SERVER_BIN` for a release build
 * or a non-default target directory.
 */
function findMcpServerBinary() {
  if (process.env.BLUEICE_MCP_SERVER_BIN) return process.env.BLUEICE_MCP_SERVER_BIN;
  const repoRoot = join(__dirname, "../..");
  const path = join(repoRoot, "target/debug/blueice-mcp-server");
  if (!existsSync(path)) {
    throw new Error(`blueice-mcp-server binary not found at ${path} -- run \`cargo build --workspace\` first, or set BLUEICE_MCP_SERVER_BIN`);
  }
  return path;
}

export class BlueIceClient {
  #client;
  #transport;

  async connect() {
    const runtimeEnv = {};
    for (const key of ["XDG_RUNTIME_DIR", "TMPDIR"]) {
      if (process.env[key] !== undefined) runtimeEnv[key] = process.env[key];
    }
    this.#transport = new StdioClientTransport({
      command: findMcpServerBinary(),
      env: runtimeEnv,
    });
    this.#client = new Client({ name: "blueice-differential-testing", version: "0.1.0" });
    await this.#client.connect(this.#transport);
  }

  async #callTool(name, args) {
    const result = await this.#client.callTool({ name, arguments: args ?? {} });
    if (result.isError) {
      throw new Error(`blueice-mcp-server tool "${name}" failed: ${JSON.stringify(result.content)}`);
    }
    return result;
  }

  /** Navigates BlueIce to `url`, returning `{ error, snapshot }` (see `blueice_mcp_server::ToolOutcome`). */
  async navigate(url, tabId) {
    const result = await this.#callTool("navigate", { url, tab_id: tabId });
    return JSON.parse(unwrapUntrustedPageContent(result.content[0].text));
  }

  /** The full, unfiltered DOM tree dump (`blueice_dom::dump`'s format). */
  async getDom() {
    const result = await this.#callTool("get_dom");
    return unwrapUntrustedPageContent(result.content[0].text);
  }

  /** The current page's AI-facing snapshot, without performing any action. */
  async getPageRepresentation(tabId) {
    const result = await this.#callTool("get_page_representation", { tab_id: tabId });
    return JSON.parse(unwrapUntrustedPageContent(result.content[0].text));
  }

  /** A PNG screenshot of the most recently rendered frame, as a `Buffer`. */
  async screenshotPng(tabId) {
    const result = await this.#callTool("screenshot", { tab_id: tabId });
    const image = result.content.find((c) => c.type === "image");
    if (!image) throw new Error('screenshot tool did not return an "image" content block');
    return Buffer.from(image.data, "base64");
  }

  /** Captures a URL in a fresh tab and closes it even if navigation fails. */
  async capturePng(url, timeoutMs = 5000) {
    const response = await this.#callTool("open_tab");
    const { tab_id: tabId } = JSON.parse(unwrapUntrustedPageContent(response.content[0].text));
    try {
      const { error } = await this.navigate(url, tabId);
      if (error) throw new Error(error);

      // Gated navigation can finish after navigate returns. The snapshot
      // identifies the requested page, and reading it drains its frame.
      const deadline = Date.now() + timeoutMs;
      while (Date.now() < deadline) {
        const snapshot = await this.getPageRepresentation(tabId);
        if (snapshot.url === url) return await this.screenshotPng(tabId);
        await new Promise((resolve) => setTimeout(resolve, 100));
      }
      throw new Error(`Timed out waiting for ${url} to render`);
    } finally {
      await this.#callTool("close_tab", { tab_id: tabId });
    }
  }

  async close() {
    await this.#client?.close();
  }
}
