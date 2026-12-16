# Phase 17 — Automation, DevTools, and Dynamic Web Networking

[← Back to plan](../BROWSER_CORE_PLAN.md)

**Status**: Slice 1 foundations and safe inspection are implemented. Later slices are in progress — BlueIce has multi-tab/context IPC/MCP control, sealed compiler queries and a bounded owner-scoped BlueJS debugger endpoint with generation-fenced execution controls. Puppeteer still drives Chromium only in the differential-test harness. Complete native DevTools, Selenium/WebDriver/BiDi, Playwright/CDP adapters, API/SOAP workbench, `fetch`, `XMLHttpRequest` and the general page-originated request service remain open.

> **Sequencing note (2026-10-13):** the first vertical slice of `fetch`/XHR, the page event loop, the DOM read/write surface and cookies is scheduled by [Phase 27](../phase-27-browsable-web-mvp/PLAN.md). Items it lands are checked off here, in the owning phase.

**2026-10-15 engine prerequisite (M1k):** The public page runtime now supports
owner-installed asynchronous functions and branded methods, opaque Promise
completion tokens, queued networking/UI service delivery, cancellation and
bounded wait/payload ownership. This supplies the engine host-wait mechanism;
request-service policy and private IPC, complete Fetch/XHR semantics and native
Core UI source integration remain open. See
[the host async contract](../phase-13-bluejs-engine/HOST_ASYNC_OPERATIONS.md).

## Objective

Give BlueIce the capabilities users expect from Chrome DevTools, Playwright and Selenium, plus a Postman-like HTTP/SOAP workbench and a page JavaScript debugger, while preserving its central invariant: every human, AI and automation client observes and acts on the same `core`, `Page`, script realm and render pass. Add complete standards-profiled AJAX (`fetch` and `XMLHttpRequest`), PJAX-compatible history/document-update semantics, and a declared complete SOAP interoperability profile so pages and API operators can dynamically receive, validate and send data without full-document navigation.

This phase is feature-equivalence work, not a claim of immediate drop-in protocol compatibility with every version of those projects. The [research note](../research/automation-and-dynamic-networking.md) records the evidence and the compatibility boundary.

## Current-state correction

Puppeteer currently drives a real Chromium only inside Phase 15's differential-testing harness. It is not an API for driving BlueIce. Core context identities, compiler/MCP catalog queries and bounded BlueJS debugger control are now implemented. Full storage isolation, locator waiting, standard automation streams, complete debugger/DevTools UI, network observation/interception, the HTTP/SOAP workspace and browser Web APIs for asynchronous data exchange remain separate requirements. Context identities do not establish full cookie/cache/storage partitioning.

## Decisions

### A single native automation service

Add a versioned `blueice_ipc::automation` protocol and a `core`-owned automation service. It is bidirectional and long-lived, like the existing script and extension protocols, but has a distinct vocabulary and version because it serves privileged browser-control clients rather than a page's JavaScript realm or an extension capability grant.

`blueice-automation` is a thin adapter process that connects through the Phase 8 launcher rendezvous socket; it does not own a second `core` or maintain a shadow DOM/network state. It exposes secure external transports and translates them to the internal protocol. A future native DevTools UI is another client of this service. This produces one source of truth:

```text
DevTools UI ─────┐
WebDriver/BiDi ──┼─> blueice-automation ─> Automation IPC ─> launcher ─> core
Playwright API ──┤                                        │             │
MCP adapter ─────┘                                        └── events ───┘
                                                               same Page / script realm / render pass
```

The service has the following semantic groups. Each command and event carries a protocol version, a caller request ID, `context_id`, `tab_id` where applicable, and a server-assigned sequence number for subscriptions.

- **Browser/context/page lifecycle**: create/close a browser context, open/close/navigate pages, viewport/visibility controls, current URL/title and screenshot.
- **Inspection**: full DOM, computed style, accessibility snapshot, layout bounds, screenshot and stable node identity. DevTools overlays/highlights must use the existing `NodeId` rather than a parallel selector-only identity.
- **Locators and waiting**: CSS, text and role/name locator resolution; `attached`, `visible`, `enabled`, `stable`, URL, network-idle and explicit event predicates. A resolved handle is scoped to its document generation and becomes *stale* after navigation or removal; it never silently retargets a similarly matching element.
- **Input and actions**: pointer, wheel, keyboard, focus, type, select and drag actions, with coordinate actions converted through the same layout/hit-test path as the reference frontend.
- **Script/runtime**: evaluate in a named page realm, structured serializable results/errors, console messages, exception events, breakpoints/pause/resume once BlueJS debugging hooks exist.
- **Network and tracing**: request lifecycle subscriptions, bounded metadata/body retention, request blocking/fulfilment/continuation, console/runtime events and trace spans.
- **API workspace**: explicitly user-authored HTTP/SOAP requests and saved collections, with a separate initiator/profile from a page and a fully auditable request lifecycle.

`TabManager` gains a `BrowserContextId -> TabId -> Page` ownership layer before external context APIs are exposed. The existing single default context preserves the current `tab_id` behavior. Cookie/cache/storage isolation is a required part of a usable context once those stores exist; until then, the implementation may expose only the default context rather than falsely claim incognito isolation.

### DevTools capability, not an imported Chrome frontend

Build a first-party, platform-neutral DevTools UI connected to the automation service. The initial panels are Elements (DOM/styles/layout/overlay), Console (BlueJS logs/errors), Network (request lifecycle and body preview), Accessibility and rendering diagnostics. Sources/debugger, performance timeline, storage and protocol-monitor panels follow once their backing data exists.

The DevTools UI uses the BlueIce automation protocol. A separately versioned, opt-in CDP compatibility endpoint can subsequently expose a supported subset of `Target`, `Page`, `DOM`, `Runtime`, `Debugger`, `Network`, `Input`, `Accessibility` and `Log`. Its discovery document lists exactly those domains/methods and the BlueIce protocol version. Unsupported methods return a structured `MethodNotFound`/`Unsupported` error; BlueIce must not advertise Chrome's moving tip-of-tree protocol or bundle Chrome's frontend as if it were our own.

### Page JavaScript debugger

Build a Sources-style debugger for page scripts, backed by BlueJS rather than simulated from console logs. BlueJS records `script_id`, URL/inline-script provenance, source text, line/column-to-bytecode locations and executable safe points as it compiles a page script. A dedicated full-duplex `blueice_ipc::debugger` channel connects `core` and the out-of-process BlueJS host; it is separate from `blueice_ipc::script`'s high-frequency DOM requests and from the public automation protocol. The internal debugger vocabulary then provides:

- line/column and URL breakpoints; resolved locations; enable/disable/remove; conditional and hit-count breakpoints after ordinary breakpoints are correct;
- pause-on-caught/uncaught exception, event-listener and Fetch/XHR URL breakpoints; logpoints follow as a non-pausing convenience feature;
- `paused`/`resumed`/`scriptParsed`/`scriptFailedToParse` events containing pause reason, call stack, lexical/global scope snapshots and async causal parent where available;
- resume, pause-next-statement, step into/over/out, and evaluate on a paused call frame; every frame/object handle is generation-bound and released when execution resumes;
- Sources UI: source tree/editor, breakpoint list, call stack, scopes, watches and console. Source maps are required when [Phase 18 BlueTS](../phase-18-bluets/PLAN.md) supplies TypeScript source-level debugging; generic source-map import, local-workspace file overrides, live-edit and heap profiling are later work.

Pausing freezes only the target tab's JavaScript realm. Its already-received network bodies may be buffered within quotas, but its callbacks and further script tasks do not execute until resume; other tabs, frame presentation and automation observers remain live. A non-debug automation mutation for the paused tab is rejected or explicitly queued, never interleaved invisibly with a paused stack. Debugger control and paused-frame evaluation require the controller lease, bounded fuel/time and an observer-visible audit event.

This supplies the native backing for the advertised CDP `Debugger`/`Runtime` subset and the AI-facing MCP debug environment; adapters come after breakpoint, step and scope semantics are proven through the native interface. [Phase 12's MCP debug contract](../phase-12-mcp-server/DEBUG_ENVIRONMENT.md) maps target discovery, resources/tools/events, handle generations, authorization and bounded AI-facing serialization onto these same operations rather than introducing a parallel debugger. [Phase 19's Development Workbench](../phase-19-development-workbench/PLAN.md) consumes these target handles when a frontend candidate needs live page/BlueJS/BlueTS diagnosis; it does not duplicate the page debugger.

### Playwright-shaped workflow

Publish `@blueice/automation`, a TypeScript client library over the native endpoint. Its primary model intentionally matches the useful Playwright workflow:

```ts
const browser = await blueice.launch();
const context = await browser.newContext();
const page = await context.newPage();
await page.goto(url);
await page.getByRole("button", { name: "Save" }).click();
await page.waitForResponse("**/api/save");
```

The first release includes browser/context/page lifecycle, locators, automatic actionability waiting, navigation/waiting, input, screenshots, DOM/AX inspection, script evaluation, console/error events and request/response observation. Route interception, download artifacts, tracing/HAR and video follow in that order.

This is a source-compatible *shape* where practical, documented per method; it is not a promise that upstream Playwright's private browser-server protocol, all browser engines, test-runner fixtures or every selector extension works unchanged. A later Playwright Test adapter can run a supported test subset against `@blueice/automation` and report explicit unsupported capabilities rather than quietly routing tests to Chromium.

### Selenium interoperability: W3C WebDriver then BiDi

`blueice-automation` exposes a W3C WebDriver HTTP endpoint so standard Selenium language bindings can create a BlueIce session. The first conformance slice covers session lifecycle, navigation/history, window/viewport, element finding, element state/attributes/text, click/send-keys/clear, actions, screenshots, script execution and explicit errors for stale/no-such-element conditions.

The same session can advertise a WebDriver BiDi WebSocket URL. Implement `session`, `browser`, `browsingContext`, `input`, `script`, `log` and `network` incrementally, starting with subscriptions and request events before interception. BiDi is the eventful Selenium path; classic WebDriver remains for broad client compatibility. Neither endpoint may expose `core`'s private Unix IPC directly.

### API and SOAP workbench

Build a first-party API workspace with the focused manual-testing flow users expect from Postman: collections/folders, environments with variable interpolation, request history, request/response examples and generated `curl` snippets. Its request editor supports URL/method/query/headers, raw text/JSON/XML/binary bodies, URL-encoded and multipart forms, Basic/Bearer/API-key authentication, timeout/redirect policy and a distinct selected cookie jar. Secrets reside in the OS-backed secret store or an encrypted local store, are masked in UI/logs/traces by default and never appear in an AI/MCP result without an explicit privileged export.

SOAP is a first-class editor mode, not merely syntax highlighting. “Complete SOAP support” is a versioned, testable interoperability commitment, not an unbounded promise to execute every proprietary `WS-*` extension. The shipping profile implements SOAP 1.1 and 1.2 envelope, fault, HTTP binding and encoding rules; XML 1.0 plus Namespaces; WSDL 1.1 and 2.0; XSD 1.0 and 1.1 message validation; `SOAPAction` and `application/soap+xml` action handling; MTOM/XOP multipart attachments; WS-Addressing 1.0; and WS-Security 1.1 username-token, timestamp, X.509 signature and encryption flows. It also understands WS-Policy assertions needed to negotiate those declared features and reports the exact selected binding, policy assertions and capability version with every operation.

The workbench provides raw XML editing/formatting/validation, generated-but-reviewable request templates, namespace-aware XML tree/text views, attachment inspection, response-header/timing display and clear SOAP Fault rendering. A WSDL/XSD import is first resolved into a content-addressed dependency bundle: each `import`/`include`/`redefine` location is presented to the operator, fetched only under the API-workspace network policy, pinned by URI and hash, and made reviewable before parsing. There is therefore complete support for dependency graphs without an unapproved document silently sending traffic or changing on a later fetch. Operation invocation remains explicit; importing a service must never call it or generate executable client code behind the operator's back.

The SOAP profile is implemented over the canonical hardened XML/XSD layer shared by the workbench and page XML APIs. The API-workspace SOAP mode disables all DTD processing, external entities, entity expansion, external schemas and stylesheet transforms even though the document engine can inspect bounded internal DTD declarations in its separately selected XML mode; XML depth, attribute, node, attachment, decompressed-byte and validation-work budgets are enforced. WS-Security keys live only in the selected secret store, canonicalization/signature/encryption failures are surfaced without exposing key material, and all generated or received XML stays untrusted data in DevTools/MCP. Other WS-* specifications can be added only as separately versioned, capability-negotiated modules with their normative semantics and test corpus; an unsupported assertion fails before a request is sent rather than being ignored.

`ApiWorkspace` is a consciously privileged, operator-created client context, separate from a tab's browser context. It can send an arbitrary user-authored HTTP/SOAP request and therefore is **not** subject to page CORS, but it is not a generic unauthenticated remote automation escape hatch: send requires a controller lease plus `api:send` authorization, records the initiator and policy decision, and follows the same URL/TLS/proxy/resource/gatekeeper policy as other network requests. It never silently shares a page's cookies, credentials or CORS authority. It reuses `blueice-net`'s transport, decoding, cancellation and event model with `initiator = api-workspace`; there is no separate unsafe HTTP stack.

### Dynamic networking / AJAX

The browser-facing APIs are standard `fetch()` and `XMLHttpRequest`, implemented over one request service. Do not add a BlueIce-specific script `ajax()` API: sites need the standard contracts, while automation gets observation and test-control through the separate network event/routing capabilities above.

`blueice-net` is refactored from `fetch(url) -> FetchedPage` into an asynchronous request service whose public internal model is intentionally byte-oriented:

```text
RequestStart { url, method, headers, body, initiator, mode, credentials, redirect }
  -> ResponseHeaders { final_url, status, headers, response_type }
  -> BodyChunk { bytes, encoded_bytes, decoded_bytes }
  -> Complete | Failed | Aborted
```

`core` owns actual network I/O, redirects, cookies/cache as they arrive, policy checks and event emission. The out-of-process BlueJS host asks for start/abort/body-read operations through a dedicated `blueice_ipc::network` module; it never gets direct sockets or a way around the gatekeeper. A request is bound to its initiating document, origin and browser context.

Required semantics are delivered in stages, but the finished compatibility target is the relevant [Fetch](https://fetch.spec.whatwg.org/) and [XMLHttpRequest](https://xhr.spec.whatwg.org/) standards rather than a text-only `GET` shortcut:

- Request construction: relative URL resolution, method, headers, body bytes, URL-encoded forms, `FormData`/multipart when form upload lands, and streamed upload where the host runtime supports it. Forbidden headers, referrer/credentials mode and redirect behavior are enforced at the browser boundary.
- Receiving and decoding: incremental response bytes; HTTP transfer/content decoding delegated to a maintained HTTP/TLS stack; MIME/charset parsing with BOM/declared charset fallback; `text()`, `json()`, `blob()`, `arrayBuffer()`, `formData()` and binary response handling. JSON is parsed only on explicit `json()`/`responseType = "json"`, so invalid JSON becomes a normal observable parse error rather than corrupting transport state. XML `responseXML`, XHR `responseType = "document"`, `DOMParser` and `XMLSerializer` use the same hardened XML layer as SOAP and expose parser errors without entity/network side effects.
- Security: same-origin policy, CORS response filtering and preflight, credentials/cookie policy, mixed-content policy once secure-context support exists, size/time/resource limits, cancellation and redirects. A same-origin implementation that silently reads cross-origin bodies is not an acceptable first release.
- Fetch: Promise-returning `fetch(input, init)`, `Request`, `Response`, `Headers`, `AbortController`, cache/referrer/integrity/keepalive/redirect modes, CORS filtering and a one-consumer body model; resolve the promise at headers, then expose body completion asynchronously. Streaming upload/download, cloning/teeing, `Blob`/`FormData` and all standard body readers share bounded backpressure and cancellation semantics.
- XHR: `open`, `setRequestHeader`, `send`, `abort`, timeout, `readyState`, status/response headers, upload progress and all standard `loadstart`/`progress`/`load`/`error`/`abort`/`timeout`/`loadend` event ordering. Implement `""`/`text`, `json`, `arraybuffer`, `blob` and `document` response types, MIME override, `responseXML`, CORS and the standard synchronous-XHR restrictions. A synchronous request blocks only its owning realm/event loop according to the platform contract; it never blocks `core`, other tabs, frame presentation or the network service, and its timeout/policy/resource result remains observable.
- Live transports: Server-Sent Events is a follow-up sharing the streaming path. WebSocket and WebTransport are separate protocol work, owned by Phase 20's browser-platform profile rather than substituted for AJAX; all three use the same origin/CSP/permission/resource/event-accounting boundary.

The existing navigation path uses this same request service with `destination = document`, but retains its own page-commit semantics. A Fetch/XHR response never replaces the document unless page JavaScript explicitly mutates it.

### PJAX is first-class dynamic-navigation compatibility

PJAX is an application convention rather than a web-platform standard, so BlueIce must not invent a proprietary `pjax()` API and call that compatibility. A site using jquery-pjax, Turbolinks/Turbo-style navigation or its own equivalent works when the standard building blocks work together: Fetch/XHR, URL and encoding APIs, DOM parsing/mutation, `History.pushState`/`replaceState`, `popstate`/`hashchange`, scroll restoration, focus, title/base-URL updates, lifecycle events, cancellation and cache revalidation. These capabilities belong to the same page realm and document generation model, not a secondary PJAX renderer.

`core` therefore records a causal `PjaxNavigation` trace when a script-initiated request is followed by a history entry and document-subtree replacement. This is an observation and debugging model, not a new page API: the trace links request, response, source script/event, old/new DOM nodes, history entry, scroll/focus outcome and rendered frame generation. A failed or cancelled request cannot partially commit a history entry; back/forward restores the entry's URL/state and dispatches the correct events before a new request is allowed to win. Full-document navigation continues to use its normal commit path, so DevTools, MCP, automation and the Development Workbench can distinguish navigation, AJAX-only mutation and PJAX without guessing from a URL change.

PJAX compatibility tests use deterministic local fixtures representing fragment responses, redirects, cache validators, concurrent navigation races, back/forward, hash-only transitions, preserved/permanent nodes, focus/scroll restoration, malformed fragments and aborts. The same fixture must produce equivalent visible DOM, history and request/event ordering in BlueIce and a reference browser; framework packages are test inputs, not privileged host integrations.

### Event ordering, resource budgets, and access control

One `AutomationEvent` stream carries navigation, DOM-document generation, render, console, exception, network and `PjaxNavigation` lifecycle events. It is ordered per browser context by a monotonic sequence number; event payloads contain stable IDs and causal parent IDs (`request_id`, initiator script/event) when known. Subscriptions declare metadata-only vs. body-preview access. Body capture is opt-in, redacted for sensitive headers by default, bounded by per-request and per-context byte limits, and emits an explicit `BodyEvicted`/`EventsDropped` marker on eviction or backpressure.

**Memory-mode interaction (Phase 8):** Performance mode adds no artificial automation/DevTools cap. Recommended minimum-memory mode creates screenshots, trace buffers, DevTools/API response previews, SOAP XML trees, and `waitFor*` retention with low-retention/streaming settings, but does not evict an inactive tab’s retained state before its longer timeout; timeout hibernation releases it. Extreme memory mode reserves these artifacts to the initiating tab (or the separate API-workspace account) before capture, gives active-tab work priority, and can reject optional capture or the allocating operation once the tab/fleet hard budget is exhausted; it considers an inactive tab’s artifacts only when room is needed. Event streams must state an eviction/resource result rather than silently losing observable state. The shared [Phase 8 policy](../phase-8-live-core-hotswap/PLAN.md#user-selectable-memory-modes-design-resolved-not-implemented) governs the limits and reclaim order.

Automation and DevTools can list a Hibernated/Dormant tab’s bounded session metadata, group, residency state and restore reason, but there is no DOM, screenshot, script realm, request history, or debugger target to inspect. A read that needs live page state returns `TabNotResident`; activation/reload is an explicit controller-authorized operation and emits the new runtime `TabId` mapping for a post-restart session key. This prevents a background catalog from quietly allocating memory just because an observer lists or inspects it.

The default external endpoint is a per-user Unix socket protected by filesystem permissions plus a generated capability token. TCP is disabled by default; loopback requires explicit opt-in and non-loopback requires TLS plus operator authentication. Read-only inspector sessions can coexist. Mutating commands, script evaluation, request routing/interception, debugger pause and `ApiWorkspace` sends require an exclusive controller lease plus the narrow capability appropriate to that action, surfaced to all observers as an event. Phase 7 determines the gatekeeper policy for navigation, script-originated network requests, interception and API-workspace sends; losing its required clearance fails closed before I/O.

[Phase 12's network-and-data MCP contract](../phase-12-mcp-server/NETWORK_DATA_ENVIRONMENT.md) maps this one native request/PJAX/API-workspace service and Phase 19's XML/XSD/XHTML/JSON/YAML document services to target-bound AI tools, resources and events. It adds no alternate request client, parser, schema engine or authority: `network_*` observes/controls the native page path, `api_*` invokes only registered API-workspace operations, and `dev_*` validates immutable registered documents.

## Wiring design (resolved 2026-09-22)

Slice 1 item 1 (`Define AutomationCommand/AutomationReply/AutomationEvent, capabilities negotiation, error taxonomy, context/tab identities, event sequencing and controller leases in blueice_ipc`) is implemented: `backend/ipc/src/automation.rs`, a new internal wire protocol distinct from the external `ClientMessage`/`ServerMessage` protocol, the same way `blueice_ipc::extension` and `blueice_ipc::gatekeeper` are their own protocols rather than variants bolted onto the client-facing one — see that file's own module docs for why. This is a minimal first slice in the same deliberate sense Phases 7/8/9 used it: the structural concerns (protocol version, `Hello` handshake, capability negotiation, controller-lease exclusivity, a closed error taxonomy, per-context event sequencing) are real; each of the plan's seven command groups above has one or two representative commands, not the full surface its own section eventually describes.

What exists:

- `AUTOMATION_PROTOCOL_VERSION`, independent of the external client protocol's own `PROTOCOL_VERSION` and every other internal protocol's version in this crate.
- `Capability` (`Lifecycle`/`Inspection`/`LocatorsAndWaiting`/`Input`/`ScriptRuntime`/`NetworkAndTracing`/`ApiWorkspace`) — a closed enum matching the plan's own seven semantic groups, not a free-form extension-defined string.
- `AutomationRequest::Hello { client_name, requested_capabilities }` / `AutomationReply::HelloAck { protocol_version, granted_capabilities }` — the long-lived handshake this protocol needs (unlike `blueice_ipc::gatekeeper`'s deliberately handshake-less one-shot shape).
- `BrowserContextId`, plus `CreateContext`/`CloseContext` — the identity `TabManager`'s eventual `BrowserContextId -> TabId -> Page` layer (Slice 1 item 2, not yet done) will own; a newtype over the same representation `tab_id` already uses on the wire.
- One or two representative commands per group: `GetDom` (inspection, reusing `blueice_dom::dump`'s existing format), `ResolveLocator` (locators), `Click` (input, reusing `NodeAction::Click`'s semantics), `Evaluate` (script/runtime — a wire-shape placeholder; no real BlueJS execution wired up yet), `SubscribeNetworkEvents` (network/tracing), `ApiWorkspaceSend` (API workspace).
- `ControllerLease` and `AcquireControllerLease`/`ReleaseControllerLease` — the exclusivity token every mutating command requires per the plan's own rule, shaped as a typed capability token crossing the wire (the same "a token proves the precondition, not a runtime convention" pattern `phase-7-local-ai/PLAN.md`'s `GatekeeperClearance` established for an in-process capability, applied here at the protocol-message level).
- `AutomationError` (`CapabilityNotGranted`/`NoControllerLease`/`NoSuchTarget`/`StaleHandle`/`Unsupported`/`Internal`) — a closed taxonomy a client can branch on, matching `GatekeeperReply::Rejected`/`ExtensionReply::CapabilityDenied`'s "structured, never a bare string" precedent.
- `AutomationEvent` (`Navigated`/`ConsoleMessage`/`NetworkRequestStarted`/`NetworkRequestFinished`), each carrying `context_id` and a monotonic per-context `sequence` a client can use to detect a gap.
- `default_automation_socket_path()` — this protocol's own internal per-user socket, distinct from every other internal protocol's; declares the real POSIX `getuid()` directly via `extern "C"` from the start (rather than the Linux-only `/proc/self/status` parse `blueice_ipc::gatekeeper`, `blueice-launcher` and `blueice_ipc::extension` each had before `feature/css-wpt-conformance`'s fix — see that branch's own commit for the concrete cross-process failure this avoids), verified against a real independent process (`id -u`) the same way.

Since item 1 landed, `AutomationRequest`/`AutomationReply` also grew `OpenTab { context_id }`/`TabOpened { tab_id }` (item 2's `BrowserContextId -> TabId -> Page` layer needed a way to actually open a tab *in* a context over this protocol) and `GetAccessibilityTree`/`Screenshot` (item 4's inspection surface) — each with its own round-trip test in `backend/ipc/src/automation.rs`.

**Slice 1 item 2** (`Refactor TabManager to own the default browser context without changing existing tab_id clients`) is done: `backend/core/engine/src/tabs.rs`'s `TabManager` gained `contexts: HashMap<BrowserContextId, Vec<TabId>>` / `tab_context: HashMap<TabId, BrowserContextId>` / `next_context_id` / `default_context`, plus `default_context()`, `create_context()`, `close_context()`, `context_of()`, `context_ids()` and `open_tab_in_context()`. `TabManager::new()` now creates a `default_context` (id `1`) containing the default tab, and the pre-existing `open_tab()` is now `open_tab_in_context(self.default_context)` under the hood — every pre-Phase-17 caller (the external `ClientMessage` protocol, `blueice-mcp-server`) is byte-for-byte unaffected, exactly the plan's own requirement. 19 tests cover context creation/closing (including that closing a context closes every tab under it, without touching other contexts), ID non-reuse, and `open_tab_in_context`'s success/failure paths.

**Slice 1 item 3** (`Add an internal automation service in core, then the local-token blueice-automation adapter process. Prove two observers see the same frame/DOM generation and a controller action is reflected to both`) is done, in three layers:

- `backend/core/engine/src/automation_service.rs` — `handle_automation_request` dispatches every `AutomationRequest` variant against a live `TabManager` and an `AutomationServiceState` (per-connection granted capabilities, the shared controller lease, and the session's current frame-generation counter, mirrored in via `observe_generation`). Capability enforcement and lease exclusivity are real, not stubbed: a request without its capability gets `CapabilityNotGranted`; context and tab lifecycle commands and `Click` also require the controller lease; `AcquireControllerLease` fails `ControllerLeaseHeldByAnotherClient` while another connection holds it; `forget_connection` releases a departed connection's capabilities and lease. `resolve_locator` calls the real `blueice_css::select` (a new public `querySelectorAll`-shaped entry point this phase added to `blueice-css` specifically for this, with its own tests, rather than reaching into that crate's private selector-matching internals). `Evaluate`/`ApiWorkspaceSend` remain the documented `Unsupported` placeholders item 1 already described. 20 unit tests.
- Multi-connection support: `AutomationRequestSenderFactory` (`Clone`, wraps one shared `mpsc::Sender`) mints one `AutomationRequestSender` per accepted connection, all feeding the single session-owned `AutomationRequestReceiver` — proven directly by a test in which two independently-created senders enqueue onto one receiver and both get served. `session.rs`'s `run_session_with_script_and_automation_requests` drains it once per poll tick (same `POLL_INTERVAL` mechanism Phase 7's gated-navigation completions already use), after calling `AutomationServiceState::observe_generation` so `GetAccessibilityTree` can stamp its snapshot with the session's real current generation (`Page` itself has no generation counter of its own — only `session.rs`'s single session-wide one).
- `backend/automation` (crate `blueice-automation`) — the local-token adapter process. Issues a fresh 32-byte `/dev/urandom` token on every start, written to a per-user file (`default_token_path`, the same `extern "C" fn getuid()`-derived-path pattern automation.rs itself uses) via atomic replacement with `0600` permissions; a connecting client's first frame must be `{"token": "..."}`, checked in constant time, before this process connects to `core`'s real automation socket at all and proxies bytes bidirectionally, raw and unmodified, until either side closes — a wrong token closes the connection without `core`'s socket ever being touched. Unlike the script socket, `blueice-core`'s own `--automation-socket` listener spawns one thread per accepted connection (multiple simultaneous automation observers is the whole point here). 6 unit tests in `lib.rs` (token generation/comparison/preamble-parsing, and the proxy's own logic against a fake "core" over `UnixStream::pair`) plus 6 for `main.rs`'s argument parsing, plus a 2-test real-subprocess suite (`tests/automation_binary.rs`) spawning both the real `blueice-automation` and a real `blueice-core` together.
- The two-observer proof itself: `backend/core/engine/tests/core_binary.rs`'s `real_subprocess_lets_two_automation_connections_observe_shared_tab_manager_state` spawns one real `blueice-core` with `--automation-socket`, connects two independent automation clients, has connection A (`Lifecycle`) create a context and open a tab in it, then has connection B (`Inspection`, never told that tab's ID by anything other than the shared `core` process itself) successfully `GetDom` it — and confirms B's own attempt at A's `Lifecycle`-gated `OpenTab` is rejected, proving capability grants stay genuinely per-connection even while `TabManager` state is shared. One real caveat this test (and the `blueice-automation`/TypeScript ones below) had to work around and now documents: `core`'s dispatch loop — and so all automation-request draining — doesn't start until a frontend client completes the ordinary `ClientMessage::Hello` handshake on the *primary* socket (`main` blocks in `listener.accept()` until then); an automation-only client currently cannot drive `core` before some frontend has connected at least once. That's a real, currently-unresolved limitation of this slice's process-startup order, not a documented non-goal — worth revisiting in a later slice (e.g. an automation connection triggering the same "session is live" state a frontend connection does).

**Slice 1 item 4** (`Ship DOM/AX/style/layout inspection, screenshot, navigation, locator resolution, basic waiting and input. Add the initial Elements/Accessibility DevTools panels and the TypeScript browser/context/page/locator client surface`) is done in the same deliberately-representative sense as item 1, with two commands and two client-visible tools explicitly deferred and documented rather than silently skipped:

- **Inspection**: `GetDom` (item 1), `GetAccessibilityTree` (new — the same accessibility-tree-shaped `AiSnapshot` schema `ClientMessage::GetRepresentation` already exposes externally, stamped with the session's real current generation), and `Screenshot` (new — `Page::render_visible()` → `blueice_raster::Pixmap::encode_png` → base64 on the wire). `encode_png` is a new public, in-memory (`Vec<u8>`, no temp file) PNG encoder on `Pixmap`, with `save_png` refactored to call it — `blueice-mcp-server`'s own `screenshot` tool previously round-tripped through a temp file for the same bytes this now returns directly. `AiNode`'s existing `bounds` field is this slice's layout-inspection surface; a dedicated per-node computed-style query (a DevTools "Styles pane" -- equivalent) does not exist yet and is left to a later slice.
- **Locators and waiting**: `ResolveLocator` (item 1) is the locator half. *Waiting* is explicitly not implemented in this slice: `handle_automation_request` runs synchronously on the one core session thread, so a server-side blocking wait would stall every other tab/client sharing that thread for the wait's whole duration — the same reason Phase 7's gated navigation had to become an asynchronous two-phase operation rather than a synchronous one. A caller today gets the same effect by polling `ResolveLocator` itself; a real non-blocking wait needs the same deferred-reply mechanism a later slice would also need for automation-driven navigation (see below).
- **Input**: `Click` (item 1), unchanged.
- **Navigation**: explicitly not implemented in this slice, for the same documented reason `AutomationRequest::Click` itself already gives for not following a link's href — a navigable action needs the async, gatekeeper-reviewed completion path `session.rs`'s own dispatch loop drives (`begin_gated_navigation`/`apply_completion`), which this synchronous request/reply channel doesn't reach into yet. Both this and waiting are natural candidates for Slice 2 or a dedicated follow-up once the automation dispatch boundary supports a deferred reply (the request's own `mpsc::SyncSender<AutomationReply>` reply channel would need to be handed to, and eventually fired by, a background thread the way `Completion`s already are).
- **DevTools Elements/Accessibility panels**: built as `clients/automation/`'s `devtools/inspect.ts`, a real terminal inspection tool, not a browser-hosted graphical panel — deliberately, not as a shortcut: a browser sandbox has no API to open a raw Unix-domain socket at all, so an HTML/JS panel would need its own WebSocket-bridge relay process in front of this protocol's direct-socket transport, which this slice doesn't build. The Elements panel prints the tab's raw `blueice_dom::dump` text verbatim (deliberately not re-parsed into a second tree structure in TypeScript — that would just be a second implementation of that format with its own chance to drift from the real one); the Accessibility panel is a real nested tree built from the live snapshot's own `parent`/`children` ID fields (`buildAccessibilityTree`/`formatAccessibilityTree` in `clients/automation/src/devtools.ts`, both pure and unit-tested), then printed. A real subprocess test (`clients/automation/tests/devtools_inspect_cli.test.ts`) runs the actual CLI against real spawned `blueice-core`/`blueice-automation` processes and checks its stdout. The interactive graphical panel itself (and the transport it needs) is later work.
- **The TypeScript client**: `clients/automation/` (package `@blueice/automation`) — `Browser`/`BrowserContext`/`Page`/`Locator` classes over the real wire protocol, connecting through a real `blueice-automation` adapter (never `core`'s automation socket directly, which has no authentication of its own). Runs as plain `.ts` under Node's native type-stripping — no build step, no bundler, no `tsc` dependency for this minimal slice (this repository's pinned Node version's type-stripping does reject TypeScript's constructor-parameter-property shorthand as more than type erasure, so this codebase avoids that one syntax form). `Browser.page(tabId)` is a small necessary addition beyond a literal reading of "browser/context/page/locator": this protocol has no tab-enumeration command of its own (unlike the external `ClientMessage::ListTabs`), so attaching to an already-known tab ID (starting with the default tab every fresh `core` process has) needs some entry point other than `BrowserContext.newPage`. 11 tests total: 6 pure unit tests of `devtools.ts`'s tree-building/formatting, and 5 real-subprocess tests (`client.test.ts`, `devtools_inspect_cli.test.ts`) spawning real `blueice-core`/`blueice-automation` binaries plus small Node-native stand-ins for a clearing `ai-gatekeeper` and a fixture HTTP server (neither part of the client library itself, just test setup for getting real content into a tab this synchronous protocol can't navigate to on its own yet).

## Delivery order and acceptance

### Slice 1 — foundations and safe inspection

1. Define `AutomationCommand`/`AutomationReply`/`AutomationEvent`, capabilities negotiation, error taxonomy, context/tab identities, event sequencing and controller leases in `blueice_ipc`.
2. Refactor `TabManager` to own the default browser context without changing existing `tab_id` clients.
3. Add an internal automation service in `core`, then the local-token `blueice-automation` adapter process. Prove two observers see the same frame/DOM generation and a controller action is reflected to both.
4. Ship DOM/AX/style/layout inspection, screenshot, navigation, locator resolution, basic waiting and input. Add the initial Elements/Accessibility DevTools panels and the TypeScript browser/context/page/locator client surface.

### Slice 2 — complete API/SOAP workbench and page debugger

1. Build `ApiWorkspace` on the common request service: collections/environments/secrets, HTTP request editor, response/timing/history display and a public local-socket UI/API test.
2. Add the declared SOAP interoperability profile: safe XML/XSD 1.0/1.1 processing, SOAP 1.1/1.2, WSDL 1.1/2.0 dependency bundles, MTOM/XOP, WS-Addressing, WS-Policy and WS-Security. Test local services for `SOAPAction`, content type, namespaces, normal/Fault responses, import graphs, XSD 1.1 types/assertions, attachments, signatures/encryption, unsupported policy assertions, malformed XML, blocked external entities and secret redaction.
3. Add BlueJS source metadata and instruction-boundary debugger hooks. Test script parsing, line breakpoints, scopes, exception breakpoints, pause/resume, each stepping mode, call-frame evaluation limits, task blocking while paused and other-tab liveness.
4. Deliver the DevTools Sources panel and native `Debugger`/`Runtime` commands before exposing their explicitly supported CDP counterparts.

### Slice 3 — standards-based browser automation

1. Implement the WebDriver HTTP baseline and run a scoped W3C WebDriver conformance corpus plus real Selenium client smoke tests.
2. Add BiDi session/subscription, browsing-context, log, input and script modules; prove reconnect, unsubscribe, stale-element and multi-context isolation behavior.
3. Implement the documented CDP subset only after each underlying capability exists, with discovery/capabilities tests. Do not make CDP a prerequisite for the native service.

### Slice 4 — complete Fetch/XHR transport and PJAX primitives

1. Build `blueice-net`'s asynchronous request state machine with local HTTP fixtures for redirects, status errors, chunked bodies, compressed payloads, malformed charset/JSON/XML, cancellation, timeout, upload body integrity, cache/revalidation and CORS/preflight.
2. Add the BlueJS/core network IPC and event-loop integration for the full Fetch surface, including streamed bodies/uploads, standard body consumers, abort/backpressure, credentials/cookies/cache and CORS.
3. Implement all advertised XHR semantics as a compatibility facade over those handles, including `document`/XML responses, synchronous-XHR restrictions, upload/download progress and state/event ordering against deterministic local servers.
4. Implement the History/URL/DOM/event primitives and the native causal `PjaxNavigation` trace. Validate reference-browser PJAX fixtures, race/cancellation behavior and history/scroll/focus restoration.
5. Feed the same request/PJAX lifecycle into DevTools, Playwright-shaped `waitForResponse`/routing and BiDi network subscriptions. There is no second network implementation in any adapter.

### Slice 5 — advanced tooling and regression testing

1. Add Network/Console panels, response-body preview/redaction, route interception, trace export and supported Playwright-style artifacts.
2. Add BlueJS dynamic-page fixtures to `differential-testing/`: drive the same local server from BlueIce and Chromium, compare visible DOM/frame output and assert request order, method/body, redirects, CORS result, cancellation and decoded payload behavior.
3. Add DevTools, debugger, API-workbench and automation real-process tests through public WebDriver/BiDi/TypeScript/UI interfaces; retain unit/integration coverage in the underlying Rust crates. Add only stable, scoped conformance tests to CI; live external-server tests remain opt-in.

## Explicit non-goals for the first release

- Universal Chrome DevTools frontend/CDP compatibility, or copying Google's branded frontend.
- Speaking Playwright's private browser-server protocol or claiming all upstream Playwright Test features work unchanged.
- A generic external HTTP endpoint that bypasses page policy or Phase 7 review. The controller-authorized `ApiWorkspace` is a distinct human/API-client context, not a page-CORS bypass.
- Service Workers, HTTP/3-specific APIs, HAR/video fidelity or a complete performance profiler. WebSocket/WebTransport are deferred to Phase 20 rather than permanently excluded.
- Unapproved or unpinned WSDL/XSD dependency fetching, generated executable SOAP client code, automatic request execution after import, or silently ignoring an unsupported SOAP/WS-* policy assertion.
- Persisting full response bodies, credentials or sensitive headers without explicit bounded capture policy.

## Checklist

- [x] Read and record the external API/specification boundaries — [`research/automation-and-dynamic-networking.md`](../research/automation-and-dynamic-networking.md)
- [x] Decide that DevTools, Playwright-shaped workflows, Selenium/WebDriver and CDP compatibility share one native automation service
- [x] Decide that Fetch/XHR share one `core`-owned request service and that BlueJS has no direct socket access
- [x] Define the compatibility, security, event-ordering and staged-delivery contracts above
- [x] Define and implement the versioned `blueice_ipc::automation` module and public error/capability schema (`backend/ipc/src/automation.rs`) — see "Wiring design" above.
- [ ] Complete the independent `blueice_ipc::network` and `blueice_ipc::debugger` slices. The debugger protocol already supplies its framed handshake, generation identities, capability reports, and structured errors.
- [x] Refactor `TabManager` around browser contexts while retaining the current default-tab wire compatibility — Slice 1 item 2, see "Wiring design" above
- [x] Build the local, authenticated automation adapter and inspection/locator/input slice — Slice 1 items 3-4, see "Wiring design" above
- [ ] Build the first-party DevTools Elements, Accessibility, Console, Network and Sources panels — Slice 1's own initial Elements/Accessibility panels are done as a terminal tool (`clients/automation/devtools/inspect.ts`), see "Wiring design" above; an interactive graphical panel, and Console/Network/Sources, remain later work
- [ ] Build the controller-authorized API workspace, request collections/environments/secret handling and common request-event integration
- [ ] Implement the declared SOAP 1.1/1.2, XML/XSD 1.0/1.1, WSDL 1.1/2.0, MTOM/XOP, WS-Addressing/Policy/Security interoperability profile and its safe dependency resolver
- [ ] Add BlueJS source metadata and executable source locations at compile time, then native page-debugger breakpoints, pause/step/stack/scope semantics
- [x] Publish and test the `@blueice/automation` browser/context/page/locator client library — `clients/automation/`, see "Wiring design" above (a representative Slice 1 subset, not the full eventual Playwright-shaped surface Slice 3 still asks for)
- [ ] Implement the W3C WebDriver baseline and real Selenium integration tests
- [ ] Implement WebDriver BiDi subscriptions, log/script/input/network modules
- [ ] Implement the explicitly advertised CDP subset and discovery tests
- [ ] Replace `blueice-net`'s synchronous text GET with the asynchronous request state machine
- [ ] Wire the full Fetch surface, Promise/event-loop integration, origin/CORS/credentials/cache policy and cancellation through BlueJS/core IPC
- [ ] Implement full XHR over the same request handles, including XML/document and standard synchronous restrictions, and validate event ordering
- [ ] Implement PJAX-compatible History/DOM/event semantics plus causal dynamic-navigation tracing
- [ ] Extend Chromium differential testing with AJAX/PJAX/SOAP dynamic-page/network fixtures and add scoped conformance coverage to CI
