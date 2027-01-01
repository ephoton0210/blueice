# Phase 27 — Browsable Web MVP: Event Loop, Page DOM, and AJAX

[← Back to plan](../BROWSER_CORE_PLAN.md)

**Status**: In progress — branch `feature/browsable-web-mvp` is cut from
`feature/phase-7-6-8-9-followup` with `feature/test262-remaining-failures`
(PR #25) merged in (see "Integration record"). The integrated
`feature/bluejs-browser-integration-gaps` branch completes M1a checkpoints,
M0a compatibility, M1b session-driven timers and M1c's separate animation-frame
render entry with real frame/Representation acceptance. M1d bounds document
scheduling work and owned payloads, including ShadowRealms. M1e charges that
payload to Core's live per-tab ledger. M1f restores collectible Promise state
and awaited for-await cleanup with bounded timer-poll regressions. M1g adds
document-owned finalization tasks, automatic checkpoint discovery and shared
browser-task admission across ShadowRealms. M1 remains
in progress for task-source ordering and broader host-buffer/aggregate
accounting. M1h adds native DOM callback cleanup with a shared 256-job budget,
preserved dispatch fuel and rooted frames during module jobs; script-driven
dispatch retains its enclosing JavaScript ordering. The
[milestone record](../phase-13-bluejs-engine/BROWSER_INTEGRATION_MILESTONES.md#milestone-record)
tracks its acceptance without closing M1 as a whole.

M1i shares timer/browser work in one bounded document task entry. Core can
publish a render pass after each selected task; ready browser work and future
abort deadlines participate in wake scheduling. The existing render entry
stays separate. General logical source associations, network/UI ordering and
broader host-buffer policy keep M1 in progress.

M1j replaces storage-group scheduling with logical document task sources and
one page timeout clock. Same-source order spans same-document realms; source
selection rotates before returning to Core. Real network/UI ingress, broader
host buffers keep M1 in progress; M1o/M1p below supply reporting. See
[the policy](../phase-13-bluejs-engine/HOST_TASK_SOURCES.md).

M1k adds owner-installed Promise-returning service operations and branded async
methods. Opaque completions join document task sources and existing admission;
realm teardown cancels unfinished waits. This establishes the engine host-wait
mechanism while real network/UI ingress, external service buffers and reporting
keep M1 in progress. See
[the contract](../phase-13-bluejs-engine/HOST_ASYNC_OPERATIONS.md).

M1l installs top-level `window`, `self`, `top` and `parent` in the active
File DOM v13 profile. Generated host-member signatures and an independent
real Core/child global-inventory test cover JavaScript and checked BlueTS.
The typed profile remains a bounded installed surface; nested browsing
contexts and WindowProxy remain open; M1o/M1p below supply global
error/rejection delivery. See [the global contract](../phase-13-bluejs-engine/WINDOW_GLOBALS.md).

M1m completes console's MCP route. File DOM v14 adds typed,
bounded page logging; private v60 drains one document's copied records through
Core to MCP `get_console_messages`. Real mixed-language MCP acceptance passes,
including task/native-click output and navigation isolation. Rust/build/Clippy
gates pass and the complete Test262 inventory matches M1l; see the
[milestone record](../phase-13-bluejs-engine/BROWSER_INTEGRATION_MILESTONES.md#milestone-record).
The M1o/M1p follow-ups below supply exception and rejection reporting; the
remaining M1 policy work stays open.

M1n's checked host-boundary correction is accepted. Missing member
chains now fail before a checked page's earlier DOM writes can run; ambient
callable queries retain their declarations and local shadows. The existing
installed surface is unchanged. Complete compiler/bridge and related host/MCP
acceptance, workspace build/Clippy/formatting and pinned Test262 gates pass. See the
[live acceptance record](../phase-13-bluejs-engine/BROWSER_INTEGRATION_MILESTONES.md#milestone-record).

M1o's exception-reporting follow-up is accepted. File DOM v15
dispatches cancelable error events and sends uncanceled bounded diagnostics
through the existing Core/MCP console channel. Real pages and the official
MCP client verify continuation after task/native-listener throws. Related
Rust, format, workspace Clippy/build and complete pinned Test262 gates pass.
Final evidence is recorded in the
[milestone record](../phase-13-bluejs-engine/BROWSER_INTEGRATION_MILESTONES.md#milestone-record).
M1p now implements general page rejection tracking; broader host-buffer policy
keeps M1 open.

M1p's rejection follow-up is accepted. File DOM v16 installs both
global rejection events with immutable-profile compatibility. Pending roots,
weak outstanding notifications, cancellation, early/late handlers and
navigation are covered by public VM/profile and real Core/MCP acceptance.
Uncanceled copied diagnostics use the existing private v60 console route.
All 37 related Rust targets, formatting and workspace/all-target Clippy/build
pass. The complete pinned Test262 inventory matches M1o; final evidence is in the
[milestone record](../phase-13-bluejs-engine/BROWSER_INTEGRATION_MILESTONES.md#milestone-record);
see [the rejection contract](../phase-13-bluejs-engine/HOST_PROMISE_REJECTIONS.md).

M1q is in progress. A verified source-provenance foundation supplies original
classic JavaScript statement positions through the real Core/child error
handler and charges immutable maps with installed code. The cleanup follow-up
preserves these origins through finalizers, ignored iterator-close failures
and cross-script generator resumption. Bounded optional source records now
pass through private v61, exact-document Core validation and MCP's untrusted
frame, with message/source byte accounting. Typed, expression,
module and asynchronous positions remain required; see
[the live record](../phase-13-bluejs-engine/BROWSER_INTEGRATION_MILESTONES.md#milestone-record).

## Objective

Let an ordinary script-driven page work end to end in the one `core`: HTML
arrives, its scripts run, they read and write the DOM, fetch data, and the
result is painted in the same render pass the human and the AI both observe.
The reference page is "fetch JSON, render a list with `innerHTML`, click to
update it" — small, but it exercises every layer a real site needs.

Phases 17, 20 and 21 already own the *complete* versions of these features.
This phase is the **vertical slice through them**, ordered so that something
a person can look at works as early as possible. It does not replace those
phases; each milestone lands as a checked item in the phase that owns the
full feature, and the owning plan is updated in the same commit.

## Current state (verified 2026-10-13, not inferred)

What exists:

- BlueJS is a complete engine (Test262 99.995%); a core-owned executor
  (`backend/core/engine/src/script/javascript.rs`) runs `<script>` declarations
  in one bounded realm per tab/document, behind the opt-in
  `blueice-core --inline-bluejs` / out-of-process page-host options. The
  default session does not construct it.
- Three fixed, owner-selected DOM profiles with generated typings
  (`core-script-dom-text-v1`, `-mutation-v1`, `-event-v1`): `getElementById`,
  `textContent`, `createElement`/`createTextNode`/`appendChild`, and a
  core-originated `click` listener. A page cannot select or widen its profile.
- Native form/default actions, File/Blob/FileReader, drag events,
  `EventTarget`/`CustomEvent`/`AbortSignal`, streams (these are Phase 20).
- A bounded browser-task queue (`backend/bluejs/src/vm/browser_tasks.rs`)
  used by abort timeouts, drag strings and file reads.

What does **not** exist (searched the Rust sources; not present):

| Gap | Consequence |
|---|---|
| `setTimeout`/`setInterval`/`requestAnimationFrame`/`queueMicrotask` globals and a page event loop | Nothing can wait, poll or animate; most frameworks fail at load |
| `querySelector(All)`, `innerHTML`/`outerHTML`, attributes, `classList`, `style` | Pages cannot find or build anything but by id |
| `input`/`change`/`submit`/`keydown` events, capture/bubble, `stopPropagation` | Only link-style click works |
| `fetch`, `XMLHttpRequest`, `Headers`/`Request`/`Response`, `FormData` | No dynamic data at all |
| Cookies, CORS/CSP enforcement for script-initiated requests | A script request has no policy to inherit |
| Default-on script execution | Even the narrow slice is not reachable in normal launcher use |

Rendering gaps (images, flex/grid, float) are Phase 21 and are deliberately
**after** this slice: a page with no script is merely ugly, a page whose script
does not run is empty.

## Decisions

1. **One event loop, owned by core's session tick.** Timers and network
   completions are browser tasks delivered by the existing session poll
   (the same mechanism `about:downloads` uses), with a microtask checkpoint
   between tasks. No script thread, no wall-clock sleep in the VM. Timer
   count, delay floor and queue bytes are bounded; a runaway page degrades
   itself, never the session.
2. **A DOM mutation is a render-pass event.** Every script-caused DOM change
   marks the document dirty and goes through the normal style → layout →
   paint → frame publication, with the same `generation` stamped on the
   `Representation`. The AI snapshot and the human frame can therefore never
   disagree about a script-built page. There is no second DOM.
3. **Capability-scoped profiles stay the model.** New bindings arrive as new
   *versioned, owner-selected* profiles with generated typings and an
   inventory test that pins the exact member set — the existing
   `DOM_EVENT_BINDINGS.md` discipline. The page never chooses its profile.
   "Default-on" means the **core** selects the supported profile for ordinary
   documents; it is a recorded, reviewed decision (M4), not a flag flip.
4. **`fetch`/XHR are not a socket.** They are a typed request to
   `blueice-net` carrying document origin, initiator and mode. They pass the
   same two-stage gatekeeper review as navigation, cannot reach loopback or
   private ranges until the (currently open) private-network URL policy
   exists, and their response bodies are page-derived data with the same
   untrusted framing as any other page content on the MCP surface.
5. **Fail closed on unsupported policy.** A script request whose CORS/CSP/
   cookie semantics are not yet implemented is refused with a visible
   console/diagnostic entry, never silently allowed.

## Milestones

Each milestone is test-first, ends with a passing real-interface test
(not only unit tests) and a dated entry in the owning phase's plan.

**M1 progress (2026-10-14):** The integrated BlueJS branch now provides bounded
host-owned microtask checkpoints between script declarations, including throws
and completed debugger turns. Browser-task and native-event checkpoints
continue after job exceptions; page top-level-await drains obey the limit.
M1b adds owner-selected File DOM timers and `queueMicrotask`, generated v11
typings, exact-document relative wake-up propagation, and session tick delivery.
Real JavaScript and BlueTS counter pages each produce three distinct unsolicited
frames with increasing generation and matching Representation generation/text;
clear and navigation stop old timer work. See the
[milestone results](../phase-13-bluejs-engine/BROWSER_INTEGRATION_MILESTONES.md#milestone-record).
M1c adds `requestAnimationFrame`/`cancelAnimationFrame`, the exact v12 artifact,
and private v58 render requests. A Core-owned software cadence runs the callback
snapshot and its microtask cleanup before dirty frame publication. JavaScript
and BlueTS counter fixtures also verify direct rAF self-rearming without further
timers/frontend work. M1d adds shared document admission for queued jobs,
waiting reactions/requests and owned scheduling payloads.
M1e propagates that payload through private v59 acknowledgements to the exact
live Core tab, including post-turn refresh and lifecycle/revocation release.
M1f adds live-owner Promise tracing, explicit async/host roots and awaited
for-await cleanup, with managed-heap/native-payload timer-poll acceptance.
M1g adds a separate cleanup task source and shared document browser-task cap,
including task delivery and FIFO across ShadowRealms.
Task-source ordering and complete host-buffer/aggregate accounting remain
open, so M1 remains in progress.

- **M0 — Integration.** Merge PR #25's BlueJS line; re-verify. (Done for the
  merge; verification is the open part — see below.)
- **M1 — Event loop and timers.** *(Engine side moved: timers, Promise
  collectibility and the other engine gaps are tracked in
  [`phase-13-bluejs-engine/BROWSER_RUNTIME_GAPS.md`](../phase-13-bluejs-engine/BROWSER_RUNTIME_GAPS.md)
  and land on a dedicated BlueJS branch after PR #25 merges to `main`; a
  timer mechanism and parked argument/nesting limits are reconciled by M1b,
  and M1c adds the separate render entry for animation-frame callbacks.
  The core-side frame push below stays in this phase.)* `setTimeout`/`clearTimeout`/
  `setInterval`/`clearInterval`/`queueMicrotask`/`requestAnimationFrame`,
  delivered by the session tick. Acceptance: a counter page updating via
  `setInterval` produces N distinct frames with strictly increasing
  `generation`, and the matching `Representation` generation agrees. Owner:
  Phase 20 (task scheduling) + Phase 13.
- **M2 — DOM read/write surface.** `querySelector(All)`, `getAttribute`/
  `setAttribute`/`removeAttribute`, `classList`, `style` (inline), `innerHTML`
  /`textContent` write via the contextual fragment parser, `removeChild`/
  `insertBefore`/`replaceChild`, `input`/`change`/`submit` events with
  capture/bubble/`stopPropagation`/`preventDefault`. A bounded mutation count
  and node count per document. Owner: Phase 20 (DOM) + `DOM_EVENT_BINDINGS.md`.
- **M3 — `fetch` and `XMLHttpRequest`.** GET and urlencoded/JSON POST,
  `Headers`/`Response.json()/.text()`, `AbortSignal`, same-origin plus a
  fail-closed CORS subset, gatekeeper review, byte/time limits, and a
  request-lifecycle record readable over the same observation path as
  downloads. Owner: Phase 17 (dynamic networking) with Phase 20 (policy).
- **M4 — Cookies and default-on scripts.** Request-service cookie jar with
  `Secure`/`HttpOnly`/`SameSite`, form POST with a `Set-Cookie` round trip,
  and the reviewed decision to execute page scripts by default under the
  M1–M3 profiles. Owner: Phase 20.
- **M5 — Acceptance site.** A first-party demo (alongside
  `phase-6-ai-agent-integration-demo/demo-site`): fetch JSON → render list via
  `innerHTML` → click/typing updates it → form POST. Verified three ways on
  one run: human frame pixels, `get_page_representation`, and an actual MCP
  client; frame and representation `generation` must match at every step.
  Only after this passes are layout (flex/float) and images prioritised.

## Integration record (2026-10-13)

`feature/test262-remaining-failures` was merged into this branch
(11 conflicted files, all in BlueJS plus `README.md`). Resolution policy:

- Where both lines solved the same BlueJS problem differently (Promise/async
  GC rooting, `for await` iterator closing, the constructible-native list,
  `host_object` registration), the Test262 line's version was taken, because
  it is the one measured at 102,921 / 102,926 modes.
- Product-line features were preserved on top: the `web_*` natives (re-added
  to `heap/capabilities.rs`'s constructor set), `browser_tasks`, node/drag/
  file events and host-object families, and the product `README.md`.
- **Deliberately dropped from the product line:** the `AsyncIteratorClose`
  opcode with `AsyncIteratorCloseResult`, and the `owned_edges` Promise-edge
  scoped-roots argument (now always empty). Promises are therefore rooted
  conservatively as the Test262 line does: a Promise lives as long as its
  document's VM.
- **Known difference, tracked separately (2026-10-13):** the product line's
  `promise_gc_lifecycle` tests assert that an unreachable settled Promise is
  collectible; four of them fail on this model. A port of `owned_edges` onto
  the Test262 rooting was tried and reverted: it fixed those four but made
  ten lib allocation-failure tests and several integration targets fail
  (`invalid Promise receiver`, `Heap(InvalidObject)`), because the Test262
  async/generator paths assume every Promise is a root. The fix needs every
  such path to register its in-flight Promise, and a full Test262 inventory
  re-run, so it is its own branch (started from `main` after PR #25 merges),
  not part of this phase. Consequence for this phase: a document that
  creates Promises without bound grows until the managed-heap limit; the
  failure is confined to that document. A long-running-poll memory-growth
  test is the acceptance test for that branch and should be written before
  M5.

**2026-10-15 follow-up:** M1f on `feature/bluejs-browser-integration-gaps`
addresses the Promise lifetime and iterator cleanup differences described
above. The merge record remains historical; current implementation and full
Test262 acceptance are recorded in the
[M1f milestone](../phase-13-bluejs-engine/BROWSER_INTEGRATION_MILESTONES.md#milestone-record).

Verification gate before this branch is treated as integrated:
`cargo test -p blueice-bluejs` (including the Test262-dependent integration
tests, which need the pinned corpus at
`development/browser_core/reference/test262`), the stream/tee/async-iteration
and `AbortSignal` cases, the full `cargo test --workspace`, clippy with
`-D warnings`, and the Test262 inventory run recorded in
`phase-13-bluejs-engine/TEST262_ANALYSIS_REPORT.md`.

## Real-site layout gap (measured 2026-10-28)

Rendering `https://www.google.com` and `https://www.cloudflare.com` (HTML saved
with a desktop user agent, laid out at 1280 px by `render`, pixels by
`blueice_raster::rasterize`) shows the engine is still the Phase 3 block/inline
skeleton, which makes real-page BlueJS acceptance unreliable: scripts mutate
pages whose layout is wrong. Measured, not inferred:

| Page | Observed | Cause |
| --- | --- | --- |
| Google | CSS source printed as text; one stacked column; black rectangles for SVG; no search box layout | `<style>` inside a `<span>` leaked into the line (fixed 2026-10-28, `collect_words` skips `display:none` descendants); no flex, positioning or `var()`/`calc()`; no SVG |
| Cloudflare | Entirely unstyled, 12,272 px tall, empty boxes for images | all site CSS is in 4 external `<link rel=stylesheet>` files, which core never fetches; no images/SVG |

What the two pages' inline CSS uses (counts of declarations): Google `display:flex`
92, `none` 56, `block` 32, `inline-block` 27, `-webkit-box` 11, `inline-flex` 4,
`table-cell` 2; `position` absolute 58 / relative 52 / fixed 12 / sticky 1;
`var(` 324, `calc(` 26, `@media` 39, `@keyframes` 24, `transform` 56, `z-index` 37,
`overflow` 72, `float` 8, `:not(` 37. Cloudflare's inline CSS is small (10 KB); its
64 `<img>`/140 inline `<svg>` and external sheets carry the rest.

Order of work (each step test-first, with a fixture rendered to pixels):

1. **External stylesheets**: fetch `<link rel=stylesheet>` (and `@import`) through
   `blueice-net`, with the same URL review as other subresources, a size/time
   bound and a failure that leaves the document styled by what loaded.
2. **Computed values**: custom properties (`var()` with fallback and inheritance),
   `calc()`/`min()`/`max()`/`clamp()`, viewport units, `inherit`/`initial`.
3. **Box generation and layout**: `inline-block`, `overflow`, `position`
   (relative, absolute, fixed, sticky) with containing blocks, `z-index`
   stacking, `float`, flexbox (`flex`/`inline-flex`, `-webkit-box`), then
   `table`/`table-cell` and grid.
4. **Replaced content**: `<img>` fetch/decode/paint and inline `<svg>` raster
   (Phase 21 owns the general pipeline; this phase needs a minimum).

Progress (2026-10-28):

- Step 1 is done. After both gatekeeper stages clear, core fetches each
  `<link rel=stylesheet>` with `blueice_net::fetch_subresource_hop` (a single GET
  hop that never classifies `text/css` as a download, with a streamed byte limit),
  at most 16 sheets of 2 MiB each and 6 MiB together, 3 redirects, `text/css`
  only, `CheckUrl` plus extension block rules before every hop; a failed sheet is
  left out. The clearance carries them to the page, which merges each at its
  link's position among the `<style>` tags (and `media` is honoured). `@import`
  and sheets referenced from CSS are not fetched yet. Stylesheet text is not
  given to the content stage of the gatekeeper (that stage reviews HTML).
- Cloudflare's four sheets (655 KB, Tailwind v4: `@layer`, 883 `@supports`, 128
  `@property`, `@container`) used to vanish in the parser because every at-rule
  except `@media` was skipped. `@layer` blocks now join the sheet in source order
  (no layer precedence: an unlayered rule should beat a layered one) and
  `@supports` is true only for properties and values the engine implements, so a
  page gets its fallback. Verified in the native window: headings and spacing now
  follow the site's reset instead of UA defaults.
- Known parser limits found on the way, all in the next steps: a rule body ends at
  its first `}` (no CSS nesting), there is no function token (`var()`, `calc()`,
  `oklch()`, `color-mix()` are unparsed), only `px`/`em`/`%` lengths exist, colour
  is hex/rgb/a short name list, and the cascade tests every rule against every
  element (a 650 KB sheet needs a rule index before it is fast).
- Layout still has only block and inline boxes, so Cloudflare is styled but not
  laid out; step 2 (computed values) and step 3 (flex, positioning) are next.

Progress, second slice (2026-10-28), all test-first with the workspace green:

- **Step 2 (computed values) is done.** The CSS crate now parses 148 named
  colours, `rgb()/hsl()/hwb()/oklab()/oklch()/color()/color-mix()/light-dark()`,
  `calc()/min()/max()/clamp()`, `rem`/`vw`/`vh`/`vmin`/`vmax` and absolute units;
  custom properties inherit with cycle and depth guards and `var()` substitutes
  (shorthands expand afterwards); `inherit`/`initial`/`unset` work everywhere; more
  text properties inherit; tokenizer escapes (`.md\:flex`) and exponents work; the
  selector language gained `+`/`~`, every attribute operator, `:not/:is/:where`,
  `:nth-*` and the structural/form/link states; rules are found through
  id/class/type buckets; a nested rule no longer corrupts a sheet; `flex`, `gap`,
  `inset`, `overflow`, `background`, per-side `border`, `text-decoration` and
  logical shorthands expand. The HTML tokenizer decodes all 2,231 named references.
- **Step 3 (layout) is mostly done.** Block layout (auto margins, min/max, margin
  collapsing, relative/absolute/fixed positioning with containing blocks,
  shrink-to-fit), inline layout (line boxes on a shared baseline, atomic inlines,
  `white-space`, `text-align`, `vertical-align`, CJK breaking), flexbox (the
  spec's algorithm), fragment records for z-index/clipping/visibility, layout
  results memoised (a 650 KB Tailwind page: 82 s to 0.55 s in release, 5 s in
  debug). Paint handles inherited opacity, `visibility`, `overflow` clipping,
  z-order, text decoration and letter-spacing. The UA sheet follows the HTML
  rendering section.
- Cloudflare now shows its orange hero, centred white heading, button and the
  following section; Google's home page shows its links, sign-in button, inputs and
  centred footer. Chromium side-by-side is still to do.

Progress, third slice (2026-10-28), test-first:

- **Table layout** (`layout/src/table.rs`): row groups with header/footer order,
  `colspan`/`rowspan`, automatic column widths between min- and max-content,
  percentage columns, captions, `border-spacing`, `vertical-align`, anonymous rows.
  `table-layout: fixed` is treated as automatic and `border-collapse: collapse` as
  zero spacing.
- **Grid layout** (`layout/src/grid.rs`): `px`/`%`/`fr`/`auto`/`minmax()`/`fit-content()`/
  `repeat()` with `auto-fill`/`auto-fit`, named areas, lines and spans, row/column
  auto-placement (dense too), `gap`, item alignment and auto margins. No subgrid,
  masonry or named lines.
- **Floats** (`layout/src/float.rs`): left/right placement beside earlier floats,
  line boxes narrowed (or lowered) around them, `clear`, containment in
  formatting-context roots, floats escaping a plain parent to later siblings.
  Block formatting-context boxes do not yet move beside floats.
- **Inline boxes** now paint their own background and border, one fragment per line.
- **`border-radius`, `box-shadow` (outer), linear/radial gradients** as new display-list
  commands drawn with tiny-skia; inset shadows and `transform` are not painted.
  `overflow` clipping on a box with `border-radius` is a `PushRoundClip` (closed by the same `PopClip`):
  the rasterizer copies the four corner squares when it opens and puts back what is outside the arcs
  (antialiased) when it closes, so no drawing operation needs to know about it.
- **`::before`/`::after`**: pseudo-element selectors and cascade, `content` strings,
  `attr()`, quotes and hex escapes; generated boxes lay out like children. Counters
  and `url()` content generate nothing. List markers (`disc`/`circle`/`square`,
  decimal, alpha, roman, `start`/`reversed`/`value`).
- **Images**: `<img>` (PNG, JPEG, GIF first frame, WebP, SVG) and CSS `url()` backgrounds
  (size, position, repeat, `object-fit`) fetched behind the same per-hop URL review as
  stylesheets, with byte and count limits; `data:` URLs decoded locally; inline `<svg>`
  rendered (the HTML parser now treats SVG as foreign content: self-closing children,
  camel-case names) with the page's colours reaching it; `<use href="file.svg#id">` of an icon
  sprite fetches the file with the images and carries the used `<symbol>`s inside the drawing;
  a block-level `img`/`svg` takes its picture's size (attributes, CSS, `viewBox` ratio), not the container's width.
  AVIF stills decode through `blueice-avif` (`avif-parse`, MPL-2.0, for the container; `rav1d` 1.1.0,
  BSD-2-Clause, with its assembly feature off so there is no C or assembler build step, for AV1) behind a
  safe `decode()`; all `unsafe` is in that one crate's `av1` module. `zenavif`/`rav1d-safe` were rejected
  (AGPL-3.0). Colour only through matrix coefficients 601/709/2020 and identity, 8/10/12-bit, alpha items
  (straight or premultiplied); no HDR tone mapping, grids or animation. `rav1d` logs to stderr on a bad file
  (its logger callback is private). Decoding is the new
  `blueice-image` crate (SVG through `resvg`, with no text support).
- Known limits: images are fetched before the page is shown, so a page with many large
  images appears later; `srcset` picks its first candidate and `<picture>` is ignored;
  animated GIF/APNG show their first frame; SVG `<text>` and external references do not
  render; CSS stylesheets that `@import` others are still not followed.
- `cargo test -p blueice-engine --release --lib live_page_to_png -- --ignored --nocapture`
  with `BI_URL=...` fetches a real page (no gatekeeper) and writes a PNG, for
  eyeballing against a browser. Cloudflare and Google both show their logos, icons,
  rounded buttons and gradients; their remaining differences from a browser are
  listed rather than hidden: the Cloudflare page keeps large empty bands where
  script-driven content is missing, and Google's header links stack instead of
  forming a row.

Still open, in priority order: `position: sticky`/`fixed` scrolling in the frontends,
`text-overflow`, `@import` and `@container`, `:has()`, `@layer` precedence, `rotate`/`scale`/`skew` transforms,
inset shadows, counters, asynchronous image loading after first paint, and the
Chromium side-by-side.

Acceptance for this gap: the two pages above render with their text readable in
the intended regions, the search field and navigation visible and clickable, and
a Chromium side-by-side recorded (Phase 15 differential harness) with the known
remaining differences listed, not hidden. It does not claim site compatibility.

## Page scripts: the web-compat host (2026-10-28)

Ordinary web JavaScript now runs against the page's own DOM, **in-process and
opt-in** (`blueice-core --web-scripts`, off by default). This is a deliberate
departure from decision 3 above (typed, owner-selected profiles executed by the
out-of-process host) and needs the owner's review before it is on by default:
those profiles stay, unchanged, for BlueTS; this path exists because real sites
need hundreds of web members no per-profile typing exercise will produce soon.

- **Shape.** `engine/src/web/`: one native function, `__bi(op, ...)`, with
  primitives over the page's `Document` (`dom_bridge.rs`, pure Rust, tested without
  a VM), and the web platform written in JavaScript on top (`bootstrap.js`: Node,
  Element and about 70 HTML element classes, events with capture/bubble, `classList`,
  `dataset`, `style`, `querySelector`, `innerHTML`/`insertAdjacentHTML`, `DOMParser`,
  templates, custom elements with upgrade, `MutationObserver`, a real
  `IntersectionObserver` driven by layout rects and scroll, `ResizeObserver`,
  `location`, `history` with `pushState`/`popstate`, `URL`/`URLSearchParams`,
  storage, `matchMedia`, `getComputedStyle`, timers/`requestAnimationFrame`/
  `requestIdleCallback`, `fetch`/`Headers`/`Request`/`Response`/`FormData`,
  `XMLHttpRequest`, `TextEncoder`/`TextDecoder`, `atob`/`btoa`, `structuredClone`...).
  The page can shadow or break all of it without affecting the host, which validates
  every primitive.
- **One DOM.** The realm borrows the page's `Document`, styles and layout boxes for
  each turn and gives them back; changes go through the ordinary restyle, layout,
  paint and frame publication (at most one script relayout per 250 ms).
- **Loading.** After both gatekeeper stages clear, the navigation thread fetches the
  document's external scripts, its module graph (module scripts, `modulepreload`,
  `*-url` island attributes, static imports, literal `import()`), stylesheets and
  images, each hop behind the same URL review. Classic scripts run in order, then
  `defer`, then modules; `DOMContentLoaded`/`load` fire; timers run from the session
  tick; a script that fails ends only itself; startup is bounded to 6 s.
- **Network.** `fetch`/XHR are typed jobs on worker threads (`blueice-net`'s
  `fetch_script_request_hop`): every connection (request, preflight, redirect hop) is
  reviewed first, cross-origin responses need `Access-Control-Allow-Origin` (non-simple
  requests get a preflight), forbidden request headers are dropped, no cookies are sent
  and `Set-Cookie` is never exposed, bodies are bounded (16 MiB). Without a review a
  page cannot fetch at all. PJAX (fetch, `DOMParser`, swap, `pushState`) is covered by a
  real-interface test.
- **Measured (Cloudflare, 2026-10-28).** The page's Astro islands now hydrate (React
  components from the fetched module graph, GSAP, the nav scripts) and 124 images paint
  (92 before). The big empty bands that remain are **not** content hidden by `opacity:0`
  (an earlier note here said scrolling would reveal them; a scrolled-through render
  showed it does not). Probed in the page's own realm: the 500 px band under "Region:
  Earth" is a `<canvas>` (the globe, 1278x500; WebGL content), the hero `<video>` has a
  `poster` in AVIF (not decodable here) and zero height, and the other empty boxes are
  scripted animation hosts. So the remaining blanks are missing features, in order of
  size: `<canvas>` (2D and WebGL), `<video>`/poster painting, AVIF, and `position:
  sticky`/`transform`-driven scenes. (`<canvas>` is now done; see "Canvas and software
  WebGL" below.)
- **Known limits, in the order they bite.** (1) Speed: restyle + layout of the 650 KB
  Tailwind page takes ~0.9 s and every script change pays it (there is no incremental
  restyle), module compilation of the 110-module graph takes ~1.5 s, and starting the
  page's scripts takes ~15 s in total on this page, which blocks the session thread
  (bounded by the 6 s budget, which this page nearly spends). (2) No cookie jar: scripts
  and requests carry none; `document.cookie` is per page and not persistent;
  `localStorage` does not persist. (3) `import.meta.url`, import maps, top-level
  `await` and module workers are unsupported; `<script type=module>` entries are
  linked one entry at a time. (4) No shadow DOM rendering (`attachShadow` returns a
  detached root), no `Range`/`Selection`, no canvas paths/text/gradients, no WebSocket/EventSource, no
  service workers, no synchronous XHR. (5) Scripts' own `fetch`es are not shown in the
  request-lifecycle record that downloads have. (6) The core's AI snapshot does not
  list generated or script-hidden content differently from other content.

## Canvas and software WebGL (2026-10-28/29)

Cloudflare's last big blank band was a three.js globe (react-three-fiber, WebGL2), so the
branch grew a software WebGL and the browser pieces three.js needs. It now renders:
the globe's graticule and the land-point dots (North and South America in the measured
render) paint into the page through the same image map as `<img>`.

- **`backend/core/gl` (`blueice-gl`).** Pure computation, no I/O. A GLSL ES 1.00/3.00
  front end (preprocessor, lexer, parser) and a tree-walking interpreter with
  slot-resolved names; a `Context` holding buffers, VAOs, programs and uniforms
  (arrays, matrices, samplers), textures (wrap, filters, mipmaps, cube maps, half-float
  and packed uploads), framebuffers and renderbuffers. A draw call shades vertices on
  several threads, assembles and clips primitives against the near/far planes
  (x/y are handled by the viewport bounding box), then rasterizes perspective-correct
  with depth, blending, culling, scissor, instancing, points and lines. Fragments are
  shaded in thin row bands taken from a shared queue, with primitives pre-binned to
  the bands they touch. A matrix attribute (`mat4` instance transforms) occupies one
  location per column. A fragment varying the vertex shader lacks links only if the
  fragment shader never reads it (three.js declares unused ones).
- **Budget.** One draw call may shade fragments for 1.5 s (`Context::draw_budget`),
  checked per fragment; a context whose draws keep running out stops drawing after
  three. A page can therefore never hold the session for more than that per draw.
- **Not built.** Screen-space derivatives (`dFdx`/`dFdy`/`fwidth` return 0), per-pixel
  mip level selection (level 0 unless the shader gives a LOD), multisampling,
  `blitFramebuffer`, 3D/array textures, uniform blocks as buffers, transform
  feedback, stencil, queries and sync objects (accepted and inert).
- **Page side.** `web/gl_bridge.rs` is one `gl` primitive (`context id`, `operation`,
  arguments; binary data as base64, number lists as JSON); `bootstrap.js` provides
  `WebGLRenderingContext`/`WebGL2RenderingContext` and the object classes over it.
  `getParameter`/`getExtension` report a small, honest capability set; the renderer
  string is `BlueIce WebGL` (Cloudflare turns 3D off for a renderer whose name
  contains "software") and `WEBGL_debug_renderer_info` is not offered.
- **Canvas 2D (`web/canvas2d.rs`).** A straight-alpha bitmap with `fillRect`,
  `clearRect`, `drawImage` (scaling, cropping, affine transforms, bilinear),
  `getImageData`/`putImageData`, `toDataURL`. Paths, text and gradients are accepted
  and draw nothing. Both canvas kinds paint through the image map, without a restyle
  after the first picture.
- **Images from script.** `new Image().src = url` (and `data:` URLs) is fetched as a
  no-cors request (`NetJob::no_cors`; every hop is still reviewed), decoded, sized,
  and reports `load`/`error`; `decode()` works, and the picture is available to
  `drawImage`/`texImage2D` and to `<img src=url>` painting.
- **Things this needed that are not WebGL.** A 48 MiB single-string limit for page
  realms (the default 1 MiB made any response body over about 768 KB fail, because
  bodies cross as base64 text); `ResizeObserver` reporting size changes after each
  layout and delivering its first report a frame late (react-use-measure ignores a
  size reported before it has mounted); and **finished CSS animations**: a rule
  whose `animation` is finite and keeps its last frame (`forwards`/`both`) gets that
  keyframe applied as its final state, because Cloudflare hides every canvas with
  `opacity:0; animation: ... both canvas-fade-in`. Only `@keyframes` in the same
  sheet are found, and nothing is animated.
- **Measured.** Per-run interpreter cost for a dumped three.js `MeshBasicMaterial`
  shader: about 0.7 us per vertex, about 6 us per fragment (`bench_vertex`). The
  globe's instanced dot draw (2.4 M vertex runs) takes about 0.4 s of vertex shading and
  0.2 s of assembly, with the fragment stage in the tens of milliseconds. The page
  itself is the slow part: reaching the first render takes minutes in the developer tool
  (every GSAP-driven DOM change repays a ~1 s restyle and layout, which also starves
  timers), so an interactive session shows the globe much later than a browser would.
- **Developer tools.** `live_page_to_png` takes `BI_SCROLL_TO` (scroll there and keep
  ticking for `BI_SCROLL_SECS`), `BI_DUMP_GLSL=<dir>` (keeps every shader the page
  compiles), `BI_GL_PROFILE` (per-draw stage timings) and `BI_DIAG` (draw durations).
  `blueice-gl`'s `bench_vertex` measures a dumped shader's cost
  (`BI_VERT`/`BI_FRAG`).
- **Next.** Derivatives and mip LOD for
  shaders that use them, `<video>` poster painting and AVIF, a persistent cookie jar,
  unhandled-rejection reporting in the page realm (calling
  `install_host_rejection_tracking` makes the realm's own bootstrap fail with "page
  scheduling budget exhausted", so it needs a budget decision first), and stack traces on BlueJS errors (a thrown error names no function today,
  which made the diagnosis above much slower).

## Making script-driven pages fast enough (2026-10-29)

The Cloudflare globe needed minutes of wall time to appear in the developer tool, so the
branch measured where that time went (a sampling profiler on the live run, not guesses)
and fixed the three things that dominated, in the order they did:

- **Restyle was a full cascade per script change (~730 ms of ~800 ms).** Layout was only
  ~55 ms. Three changes: an element with no custom properties of its own now shares its
  parent's resolved table (`Arc`) instead of deep-copying hundreds of token vectors; the
  structural pseudo-classes (`:first-child`, `:last-child`, `:nth-*`, `:*-of-type`) no
  longer collect every sibling into a `Vec` per check (a full cascade 730 -> 307 ms);
  and the cascade is now **incremental**.
- **Incremental restyle.** `blueice_dom::Document` journals what changes (attribute and
  text touches with the data from before the first touch, attachments, and detachments
  with the neighbours each had). `blueice_css::cascade_incremental` restyles only what a
  change can reach: a `style`-attribute-only change stops at the first element whose
  computed style does not change; a `class`/`id`/other attribute change or an insertion
  redoes its subtree; the siblings that `:first-child`, `:nth-child`, `+`, `~` or
  `:empty` can see are redone only if the rules use such selectors (adjacent ones when
  that is enough). It declines (the caller does a full cascade, and the styles are left
  untouched) when it cannot be sure: a journal overflow, or a change to the root
  element's font size. `Page` also does a full cascade when the media environment
  changed or a stylesheet source (`<style>`, `<base>`, `<link rel=stylesheet>`) did. A
  **differential test** builds random trees, applies random edits (class, id, style,
  insert, remove, move) and requires the incremental result to equal a full cascade
  after every step; two deliberate mutants of the implementation fail it. An incremental
  restyle + relayout of Cloudflare is ~80 ms.
- **The JavaScript engine gathered every GC root for every heap operation.** After the
  restyle work, ~89% of busy time was `Vm::prepare_gc_trace` walking the operand stack
  (3,600 values on average, 2 million calls in a minute) before each allocation or
  property write, though almost none of them collect. The heap can now be told not to
  collect (`Heap::set_collection_deferred`): an operation that would then have to
  collect fails with `HeapError::CollectionDeferred` *before it changes anything*, and
  `Vm::with_roots_lazy` runs the operation without roots and repeats it with them only
  then. It is opt-in per call site, for single-primitive operations that are safe to
  repeat: iterator results, `Array.prototype.push` and array construction, typed-array
  element writes, loop-scope cells, global stores and `[[DefineOwnProperty]]`.
  `backend/bluejs/tests/lazy_roots.rs` runs those paths with a one-object nursery, so
  the retry happens on nearly every allocation, and a mutant that retries without roots
  fails it. The full Test262 inventory is unchanged (102,921 pass, 0 fail,
  1 `stale_corpus`, 4 `excluded`). An earlier attempt, caching the operand stack's object
  ids, did nothing (replaying 3,600 ids is itself the cost) and was removed.
- **GC sizing.** A realm for page scripts gets a 16,384-object nursery and a 16 MiB first
  major threshold, not the test-sized defaults (256 objects, 256 KiB): script start-up on
  Cloudflare 9.6 s -> 7.7 s.
- **JavaScript strings share their buffer.** With the root gathering fixed, sampling showed
  ~99% of busy time in `memcpy` of strings: `JsString` was a `Vec<u16>`, so reading a
  variable, a property, or a string method's receiver deep-copied the whole string (a
  script holding a megabyte of text and calling `charCodeAt` was quadratic). It is now a
  handle on an `Arc<Vec<u16>>`: a clone bumps a count, and a change copies only if another
  handle still holds the buffer. A handle carries the capacity it is *charged* for in the
  memory accounting (an original: the allocation it was built with; a clone: its length, as
  a `Vec` clone was), so no accounting assertion changed (4,145 library tests, 7,603
  integration tests across 368 binaries, and the Test262 inventory are all as before).
  Microbenchmark, `charCodeAt` over a 200 KB string 20,000 times: 814 ms -> 45 ms. The
  type is smaller by 8 bytes, which moves every size-derived byte budget in the heap and so
  the moment a collection is triggered; `arguments_object_elision` counted collections
  under the default byte threshold as a proxy for allocation and was rewritten to count
  them with a threshold that is never reached (a build with the optimization disabled still
  fails it). The script shim had its own quadratic path: base64 one character at a time,
  which took over ten minutes for 1 MiB of buffer data; it uses the native
  `Uint8Array#toBase64`/`fromBase64`.
- **Measured, whole page.** Script start-up 11.5-12 s -> 7.7 s; per-change restyle +
  relayout ~800 ms -> ~80 ms; WebGL draws in the same window 60 -> 3,021; the globe's land
  dots, graticule, connection arc and caption card are all drawn within a 220 s window. After
  these fixes a sample of the live run is dominated by the software GL itself
  (`glsl::interp::Machine::eval` ~17%, `draw::fetch_attrib` ~11%, value coercion,
  allocation), not by the JavaScript engine.
- **Software GL speed.** After the JavaScript fixes, a sample of the live run was dominated by
  the GL itself, and the 96 draws of the globe's instanced dots (2.4 M vertex-shader runs,
  ~400 k triangles each) were 95% of GL time: ~547 ms per draw, of which vertex 332,
  assembly 202 (single-threaded), fragment 13. Changes, each checked against the previous
  implementation by a pixel fingerprint of a synthetic reproduction
  (`blueice-gl/tests/bench_draw.rs`): vertex output in flat arrays instead of a `Vec<u32>` per
  vertex; each attribute's bytes, stride and type resolved once per draw instead of a hash
  lookup and an allocation per attribute per vertex; a per-thread memory of recent
  `(index, instance)` vertices, because an indexed mesh names most vertices several times
  (about 3x fewer shader runs on a disc); triangles keep vertex ids into the store instead of
  cloning their varyings (only clipped polygons own copies), triangles wholly inside the
  clip volume skip clipping and ones wholly beyond the near or far plane are dropped, and
  assembly runs on all cores (215 ms -> 13 ms); the time budget reads the clock every 16
  fragments rather than every fragment. On the reproduction a draw is ~680 ms -> ~120 ms with
  an identical picture; on the live page ~547 ms -> ~103 ms (vertex 84, assembly 8, fragment
  11), and the whole run's GL time fell from 55 s for 3,021 draws to 19 s for 4,596, about
  8% of the run. What is left of the vertex stage is the GLSL interpreter itself (`eval`,
  `binary`, `coerce`, a few allocations): a tree walk that builds a ~70-byte value per node.
  Tests written against the old code first cover attribute decoding (normalized and
  unnormalized bytes and shorts, stride and offset, integer attributes, constants, divisors,
  half floats, matrix columns, repeated indices) and near-plane clipping.
- **GLSL interpreter, and its own crate.** The front end and interpreter moved to
  `backend/core/glsl` (`blueice-glsl`, no dependencies, meant to become its own repository;
  `blueice-gl` re-exports it as `blueice_gl::glsl`). `tests/corpus.rs` holds eleven shaders
  run on 64 pseudo-random input sets each, their outputs fixed as 64-bit fingerprints taken
  before any optimization, so an optimization may not change a result by a bit;
  `tests/bench.rs` prints nanoseconds per run. Swizzles without a search or an allocation,
  pooled argument lists for built-in calls and constructors, a fixed lane buffer in
  constructors, a float fast path in `binary()` and built-ins resolved to an enum when a
  shader is lowered took the corpus from 31,010 to 22,122 ns (-29%), but the heavy draw of
  the live page only from ~103 to ~95 ms: it is dominated by real matrix work, so GL is
  about 6% of a run and no longer worth more effort until a page draws far more.
- **BlueJS calls were the next thing in the profile** (a sample of the live run, GL aside):
  each call of a closure was O(everything visible where the closure was made).
  `tests/closure_call_bench.rs` reproduces it (a small function called 20,000 times by a
  caller that holds N objects), ns per call, before -> after the three changes below:
  10 held 2,777 -> 2,194; 400 held 6,418 -> 3,736; 4,000 held 47,085 -> 20,991.
  (1) The slot-to-cell tables use a multiplicative hash instead of SipHash
  (`slot_map::CellMap`; keys are compiler-assigned integers). (2) A frame shares its
  function's binding table (`Bytecode.bindings` is an `Arc<Vec<Binding>>`) instead of
  cloning every binding and its name per call: 200 captures 8,262 -> 4,557 ns; a frame is
  still charged what a copy of exact length would cost, so the budget does not depend on
  spare capacity. (3) A closure captures the names its source mentions
  (`ast::function_mentions`: every identifier in any position, nested functions and classes
  entered, `eval` anywhere meaning everything), not every name in scope. The analysis is a
  hint: `Compiler::resolve` notices a left-out name being looked up and the function is
  compiled again with all of them, and a function with `with_depth > 0` (inside a `with`, or
  in a sloppy function containing a direct eval) is never pruned, because Test262's
  `staging/sm/Function/function-name-assignment.js` showed that such code looks names up at
  run time through the captures. Test262 stayed at 102,921 pass / 0 fail.
  Still per call, regardless of what the callee uses: the caller's bindings and cells are
  pushed on the VM stack as GC roots (`call_closure_inner`), and `prepare_gc_trace` walks
  the whole stack on every eager `with_roots`; saving the caller frame in a structure the
  collector walks only when it collects would make a call O(1) in the caller's size, but it
  touches the execution-control accounting and every restore path.
- **CSS `transform: translate`.** `transform` and `translate` are kept as tokens by the
  cascade; layout records the pending translation on the fragment when it marks the box and
  applies every one in a single pass after the whole tree is placed
  (`layout/src/transform.rs`; a parent assigns its children's positions after they are laid
  out, so it cannot be applied earlier). Fragment `x`/`y` are relative to the parent, so
  adding to them moves the subtree and paint, hit-testing and the AI bounds follow with no
  further change. Percentages are of the box's own border box (resolved against bases 0 and
  100, which also covers `calc(100% - 4px)`); `translate()`, `translate3d()`,
  `translateX/Y()` and the individual `translate` property work for in-flow, absolutely
  positioned and flex boxes. `rotate`, `scale`, `skew`, `matrix` and `perspective` are the
  identity, and a list that mixes them still applies its translations. On the Cloudflare
  page the two globe caption cards now sit at their pins instead of the page's top-left.
- **A BlueJS bug found along the way, not fixed:** a named function expression written in
  code that a *sloppy function's direct eval* runs cannot read its own name
  (`function t(){ return eval("(function f(){ return f.name; })()"); } t()` throws
  `ReferenceError: f`), and assigning to it stores instead of being ignored. It behaves
  the same before and after the capture pruning and Test262 does not cover it; the cause is
  that code's run-time by-name lookup (`with_get`/`active_binding_slot`), which does not
  find the frame's self binding.
- **Incremental layout.** A block-level layout is a pure function of its node's subtree and the
  constraint it is laid out against, and a pass already memoised on that. `LayoutCache`
  (`layout/src/cache.rs`) keeps the memo between passes (`layout_with_cache`) and
  `LayoutCache::invalidate` drops what a change can have affected: every node whose style
  came to differ or whose data changed, all of their ancestors, and every child of a parent
  anything changed under (a list item numbers itself from its siblings and its parent's
  `start`/`reversed`, the only two reads layout makes outside a node's own subtree besides
  generated `::before`/`::after` boxes). The viewport and root font size are the cache's
  epoch. `cascade_incremental_report` is `cascade_incremental` that also reports the nodes
  whose style actually came to differ; a randomized test checks that report equals the real
  difference. In `Page`, only an incremental restyle keeps the cache (and invalidates exactly
  its changes); a full cascade, and every `relayout()` that did not come through one, clear
  it, because native editing, selection, images and dragging change the document and styles
  in ways the cache is not told about. Verification: a randomized differential test in the
  layout crate (60 seeds x 40 steps of attribute, text, insert, remove and move edits over
  floats, flex, inline-block, tables, positioning, transforms and lists) and a list-numbering
  one require the cached layout to equal a fresh one after every edit; an engine test does
  the same through scripts and `restyle_and_relayout`. Dropping the ancestors, the children
  of a touched node, or a detached parent's children each fail them, and dropping the
  engine's `invalidate` call fails the engine test on its second step. On the live page:
  223 relayouts at a mean 59.7 ms (13.3 s in a 120 s window) became 248 at a mean 3.4 ms
  (median 2.4 ms; 0.85 s), the one expensive pass being the first, cold one. A cache hit
  still clones the cached fragment subtree (`Placed` owns its `Fragment`), so a pass is
  O(page) in copying but not in layout; sharing subtrees (`Arc`) is the next step if that
  shows up.
- **Where the time is now** (a run of the live page, 138 s): start-up ("styled, scripted
  and laid out") went from 7.4-7.9 s to 3.4 s with the BlueJS call-path work; relayout is
  0.85 s, find/selection 0.9 s, accessibility 0.4 s; the rest is the page's own script and
  the software GL.
- **Hashing.** A second profile showed SipHash (the keyed default) as the largest single cost:
  every property read looks the object up in the heap's `ObjectId` table and then hashes the
  key in the object's property table. Both now use a non-keyed multiply-rotate hash
  (`prop_map.rs`: `PropMap`, `ObjectMap`). Changing only the property tables moved nothing
  (3.67 s vs 3.72 s); the object table is what paid: start-up 3.70 s -> 3.18 s on the live
  page, Test262 unchanged at 102,921 pass / 0 fail, BlueJS suite 7,622 pass. The keys are
  per-object and bounded by the heap budget, so flood resistance buys nothing here.
  The collector's mark/remembered sets and the global-name tables (`NameMap`) use the same
  hash: start-up 3.18 s -> 3.03 s more. Total this round 3.70 s -> 3.03 s (-18%); the
  largest remaining entry in a profile is `prepare_gc_trace` gathering roots.
- **Caller roots parked, not copied.** A closure call used to copy the caller's object ids
  onto the operand stack so the collector could see them (O(caller) per call). The caller's
  bindings and cells now move into `Vm::saved_caller_frames` (restored on return, one
  restore point) and `visit_execution_roots` reads them in place. Micro-benchmark: a caller
  holding 4,000 objects 21.3 -> 11.1 us per call, 400 held 4.6 -> 3.5 us; the live Cloudflare
  page is unchanged (3.03 s) because its callers are small. Covered by
  `tests/caller_frames_survive_collection.rs` (fails if the collector stops reading them).
  What remains O(caller) per call is the payload *accounting*
  (`caller_execution_payload_bytes`), not rooting.
- **Allocation and accounting, measured.** A sampled page showed ~30% of the allocation samples
  were `JsString::from(&str)` re-encoding the same short names (`"value"` on every captured-variable
  read, property names): short names (<= 32 bytes, 2,048 entries, per thread) now share one buffer,
  with the same units and the same charged size as a fresh conversion. Allocation samples -40%,
  active samples -11%, a closure call 2.76 -> 1.91 us. The summed name length of a large binding
  table (charged on every call) is remembered by table identity: a caller holding 4,000 objects
  10.5 -> 8.3 us per call. What is left there is `caller_execution_payload_bytes` scanning every
  binding (4,000 x 32 bytes per call, memory-bandwidth bound); removing it needs per-frame payload
  tracking through every binding write, which touches the exact-accounting tests and buys nothing
  on the live page (small callers), so it is left.
- **Real-site correctness and start-up, measured (tw.yahoo.com, Google, Cloudflare).** Tools:
  `BI_NET_LOG=1` (every script request and how it ended, each script's result and console
  output, text an `eval`/`Function` could not parse), `BI_SAVE=<dir>` (the page, its sheets and
  scripts, parse failures), `BI_PRELUDE=<js>` (run before the page's scripts, e.g. to wrap timers
  and print what they throw), `BI_EVAL`, and `RUST_MIN_STACK` (a `cargo test` thread has 2 MiB,
  so a deep React render reports `maximum call depth exceeded` there; `blueice-core` runs on an
  8 MiB main thread and does not). What a profile of Yahoo found, in order:
  - *Correctness first.* `Date.parse` read only ISO and RFC 1123, so dayjs's time-zone code
    (`new Date("11/2/2026, 5:06:22 PM")`) gave NaN and the horoscope module threw; `innerHTML` on a
    `<script>`/`<style>`/`<textarea>`/`<title>` parsed its text as markup and ate the middle of
    a bundle; `removeAttributeNode` and a live `attributes` list were missing (React clears an
    element with `for (l = el.attributes; l.length;) el.removeAttributeNode(l[0])`); `NodeList`
    had no `item()`; more than 64 requests in a turn threw (now a queue, 16 at a time); a `Blob`
    request body was sent as the text `[object Blob]`; `fetch(..., {mode: 'no-cors'})` and
    `sendBeacon` were CORS-checked; a `position: fixed` box inside an absolutely positioned
    box was dropped by layout. With these the app hydrates and the feed and right rail load.
  - *Legacy HTML.* Google's basic page is HTML 3.2: presentational attributes
    (`blueice-css`'s `presentational.rs`: `align`, `valign`, `bgcolor`, `cellpadding`,
    `cellspacing`, `nowrap`, a cell's `width`, `<font>`), `<center>` (`-webkit-center` centers
    tables too), a button input as wide as its caption, percentage columns widening an automatic
    table, and a preferred width no longer counting the room a centered line was pushed across.
  - *Start-up.* Yahoo 15.3 s -> 8.0 s, Cloudflare 3.7 s -> 2.1 s, from: the compiler walking every
    visible name per function (now only the names a function mentions; the "pruned name was
    looked up" guard asks the creator after the build), and `with_roots` gathering ~1,100
    roots on 500,000 calls (now `with_roots_lazy` at the hottest sites: captured-variable cells,
    closures, object/array literals, `for-in`, legacy function properties; 100,000 calls left,
    spread flat over many sites). SipHash on the heap's object and property tables, the
    collector's sets and the global-name tables was replaced by a non-keyed hash, short
    `&str` -> `JsString` conversions share a buffer, and a caller's frame is parked in
    `saved_caller_frames` instead of being copied onto the stack per call.
  - *Not a defect.* The blank band under Yahoo's header is the billboard ad slot (`#fullbleed`,
    258 px reserved by the page's own CSS); with no ad filled in it is empty in any browser.
  - *Still open for these sites.* `NodeFilter`/`TreeWalker` are missing (an ad script); one ad script (305 KB,
    obfuscated) reaches the 384 MB managed-heap limit; `window` `error` events are not delivered
    to listeners added with `addEventListener` for errors thrown from timers; the uncaught-error
    report for a `DOMException` prints `[Object]` without its message.
- **Still slow, in the order it bites.** The caller-payload scan above; most of the ~536
  `with_roots` call sites are not converted (convert one only after checking it fails before
  changing anything and is safe to repeat); a `class`/`id` change on a high element still
  restyles its whole subtree; the GLSL interpreter (a bytecode or register form with unboxed
  vectors would be the next step); `find`/selection rebuild after every relayout.
- **Developer tools added.** `BI_PROFILE_LAYOUT` (stage timings of a restyle), `BI_CASCADE_LOOP=N`
  (only the cascade, repeated, for a sampling profiler), `BI_SCROLL_TO`/`BI_SCROLL_SECS`.
  Profile with macOS `sample <pid> 10 -file out.txt` on the test binary (not `cargo`'s pid).

### A changed stylesheet restyles only what its changed rules match (2026-11-08)

A script that inserts, removes or edits a `<style>` used to cost a full cascade (about 0.35 s on
Cloudflare's page; its customer-logo carousel did it eleven times). `Page::restyle_for_appended_rules`
now compares the old and new author rule lists, drops what they share at the start and the end, and
restyles only the elements the remaining rules match (with their subtrees, against the complete new list
in its proper order, so the result is exact wherever the rules sit); more than 64 changed rules, or
matches over half the page's elements, still take a full cascade. A `<style>` inside an inline `<svg>`
feeds the page's cascade no rules (the SVG renderer reads it), so it changes nothing there. Measured on
that page after scrolling to the logos: restyle passes 104 -> 59, their total 11.4 s -> 4.5 s, passes over
200 ms 13 -> 4. `BI_PROFILE_LAYOUT` says which style element forced a full cascade.

### Page scripts can scroll the window (2026-11-08)

`window.scrollTo`/`scroll`/`scrollBy` (numbers or `{ top, behavior }`; smooth is instant, the final position
is what matters), `element.scrollIntoView` (`true`/`false`, `block: start|center|end|nearest`, computed from
the element's box and the window) and `documentElement`/`body`/`scrollingElement` `scrollTop` now ask the
page to scroll. `scrollY` reads the new position at once; the request travels back as `scroll_to` in the
turn's result (`Returned` for a thread, `ChildDone` over the wire for the process), and `Page` clamps it to
the scrollable range, publishes a frame (`script_change_unpublished`) and, as for a wheel scroll, tells the
scripts with a scroll event and a fresh look at what is visible on the next tick. Inner scrolling
containers keep a plain `scrollTop` that moves nothing (not built). Tested through a thread page, through the
real script process, and through a session where the representation and the frame it follows share the
`generation` and the `scroll_y`.

### Web fonts (2026-11-08)

`@font-face` rules (`blueice_css::font_faces`, read from the text because `unicode-range: U+0131` is hex;
rules inside `@layer` and a supported `@supports` are found, `@media` ones are not) in a page's `<style>`
elements and fetched sheets name the fonts to load. `engine/src/fonts.rs` fetches them with the page's other
subresources (same per-hop review, 24 faces and 8 MiB each at most, `data:` URLs decoded locally), tries
each face's sources in order (skipping `embedded-opentype`/`svg` hints), and registers what decodes in
`blueice_font::web` -- WOFF2 and WOFF through `wuff` (MIT, pure Rust), plain TrueType and CFF/OpenType
directly -- as a small `WebFontId`, deduplicated by content, bounded to 256 faces / 96 MiB for the life of
the process (past that a file is simply not registered). A `font-family` list is kept whole in the computed
style; after each cascade `fonts::assign_faces` gives every element the first family the page has a face for
(unless a system or generic family such as `sans-serif`/`system-ui` comes first), matched on style, then
nearest weight (the heavier for a bold request), then, among faces split by `unicode-range`, the one that
covers Latin, and records it as `-blueice-web-font` on the style. Layout measures and aligns lines with that
face (`measure_text_width_in`, `ascent_descent_in`), `PaintCommand::Text` carries it as `face`, and the
rasterizer draws with it, taking the baseline from the face's own ascent and a character the face lacks
from the bundled fonts. Fonts load before the first paint (`font-display: swap` has nothing to swap to).
`unicode-range` is honoured per character: what an element's `-blueice-web-font` names is a *set* of
faces (`blueice_font::web::register_set`; one face is the set of itself), each with the ranges it covers --
for each family in the list that the page has faces for, the faces of its best style and weight, the one
declared last first, then the next web family, up to a system or generic family -- and every character is
measured and drawn by the first member whose range covers it and that has a glyph for it, else the bundled
fonts; line metrics come from the member covering Latin. Not built: variable-font axes (a variable
face draws at its default instance), synthetic bold/italic for a missing weight, `local()` sources,
`@font-face` inside `@media`, canvas `ctx.font` (since built, below). Native form controls' text (input value, select label and options) is drawn in the element's page face (`face_of(style)`).

`FontFace` and `document.fonts` really load (2026-11-09): `new FontFace(family, "url(..) [format(..)], url(..)" |
ArrayBuffer | view, descriptors)` has `status`/`loaded`/`load()`; a URL is fetched as a CORS font request
(`netSend` kind `font`), the bytes are checked by the page's decoder (`fontCheck`; failure rejects with
`SyntaxError` or `NetworkError`), and a loaded face that is in `document.fonts` is handed to the page
(`fontAdd` -> `State.loaded_fonts` -> `ChildDone.loaded_fonts` over the script-process wire -> `Page`). The page
decodes it into its own registry (a `WebFontId` is per process, so bytes cross, not ids), adds it to
`linked_fonts` (at most 64 per page) and takes a full recascade, so every element chooses its face again.
`document.fonts.add` of an unloaded face loads it; `load(font)`/`check(font)` work on the faces added to the
set (family taken from the `font` shorthand). Faces the stylesheets declare are listed in `document.fonts` (status `loaded`, family as the page keeps it, lowercased; read through the `fontList` bridge op the first time the set is touched), `status` is `loading` while a face of the set loads, `ready` is a new pending promise per batch, and `loading`/`loadingdone`/`loadingerror` fire (with `fontfaces`) on the set and its `on*` handlers. Not built: `local()` sources.

Variable fonts (2026-11-09): a face with an `fvar` `wght` axis is drawn at the element's weight (clamped to the `@font-face` weight range, then to the axis): `blueice_font::web::register_set_weighted` gives each set member a weight, `Glyphs` is a static font or a `VarInstance` (outlines moved by `ttf-parser`, drawn by `ab_glyph_rasterizer`; one instance per face and weight, made on first use). Test font: Inter (OFL) in `backend/core/font/tests/data`.

Other variation axes (2026-11-10): `register_set_varied` takes a `blueice_font::Variation` per member (`wght`, `wdth`, `slnt`, `opsz`, `ital`; widths/angles/sizes in tenths), resolved against the file's `fvar` (an axis the face lacks is dropped, values clamp to the axis, an `ital` axis replaces a slant) and drawn by one `VarInstance` per (face, resolved variation), at most 512. The engine's `FaceRequest` is built from the computed style: `font-weight`, `font-stretch` (keywords or %; clamped to the `@font-face` `font-stretch` range, which defaults to 100% so an undeclared face never condenses), `font-style: oblique <angle>` (new in the cascade: kept as `-blueice-oblique-angle`, `oblique` now counts as italic) → `slnt`, `italic` → `ital` and a 14° slant, `font-size` → `opsz` unless `font-optical-sizing: none`, and `font-variation-settings` (not held to the declared ranges, up to 16 entries). A face that slants by an axis is not also sheared by the rasterizer. Canvas text follows the optical size of its font size; a canvas's `font` shorthand has no stretch, and script-made `FontFace`s have no stretch descriptor. Script-made `FontFace`s take a `stretch` descriptor (carried to the scripts' process with the rest of `ScriptFont`), a canvas `font` shorthand takes a stretch keyword (held to the declared range), and `document.fonts` lists a stylesheet face with its `stretch`. `font-synthesis` (`none`, `weight`, `style`, `font-synthesis-weight`, `font-synthesis-style`, inherited) masks the synthetic bold and italic. The `@font-face` `font-style: oblique <angle> <angle>` range is read (`FontFaceRule.slant`, tenths of a degree; a bare `oblique` is 14deg; none for `normal`/`italic`), travels with script faces (wire format has a flag and two angles) and shows in `document.fonts` as the style text; a text's oblique angle (and the italic's 14deg) is held to it before the axis clamp. No slant-axis fixture exists, so the clamp is checked on the request-to-axes step, not on drawn glyphs. Not built: `font-variation-settings` inside `@font-face`, `font-synthesis: small-caps` as anything but off. Custom axes (`GRAD`, `XTRA`, ...): `Variation.custom` holds up to four other tags in thousandths (sorted, a later setting of a tag replaces the earlier), `font-variation-settings` fills it for any four-letter tag, `resolve` drops axes the face lacks and clamps the rest, and `axes()` lists every axis of the file, not only the five registered ones. Test fonts: Inter with `opsz`, Open Sans with `wdth` and Roboto Flex with `wght`+`GRAD` (all OFL; the licence texts sit beside them), same directory.

`local()` sources (2026-11-10): `@font-face { src: local(name) }` is parsed (`FontSource.local`) and tried in order with the `url()`s; the only installed fonts BlueIce has are the ones it carries, so `blueice_font::bundled_font_bytes` answers DejaVu Sans (regular, bold, oblique, bold oblique by full or PostScript name) and Noto Sans TC, and any other name falls through to the next source. A script-made `new FontFace(family, "local(..), url(..)")` takes the same sources in order (bridge op `fontLocal`); a source string with neither is a `SyntaxError`, one whose sources all fail is a `NetworkError`.

Synthetic bold/italic (2026-11-09): when the primary face of a list has no weight >= 600 for a bold request, or no italic for an italic one, `assign_faces` records `-blueice-web-synth` (1 bold, 2 italic); a page-face run is then emitted `bold`/`italic` only for what the face lacks, and the rasterizer smears the glyph sideways (size/20 px, at least 1) and shears it 0.2 about the baseline. Advances are not widened. Characters that fall back to the bundled fonts inside such a run are not synthesized.

Canvas 2D text (2026-11-09): `fillText` (with `textAlign`, `textBaseline`, `maxWidth`, the transform and `globalAlpha`) and `measureText` use the real glyphs and advances. `font` is parsed (`style weight size[/lh] family-list`); its families are looked up in the faces scripts added through `document.fonts` (a script-side catalog in the script process, since face ids are per process), then the bundled fonts. The page's own faces (stylesheet `@font-face` too) reach the scripts: a `Handoff.fonts` (thread) or a `ToChild::Fonts` frame (process) carries every face's file and descriptors whenever the page's catalog changed, and the script side decodes its own copy (face ids are per process), so a canvas draws in the page's fonts. `strokeText` draws the outline `lineWidth` wide (the glyph coverage grown and shrunk by half a line, at most 16 px, joins and caps are those of the grown shape), and `createLinearGradient`/`createRadialGradient` are real (`CanvasGradient`, two-circle radial, stops interpolated in straight RGBA, clamped at the ends) for `fillStyle`/`strokeStyle` of `fillRect`, `fillText` and `strokeText`; the canvas takes a gradient as `grad:` + JSON in the same string slot as a colour. `strokeRect` is four bars; `measureText` reports the real ink extents (`actualBoundingBox*` from the placed glyphs for the current `textAlign`/`textBaseline`, font ascent/descent from the face). Paths are real (2026-11-10, `web/canvas_path.rs`): `beginPath`/`moveTo`/`lineTo`/`closePath`/`rect`/`roundRect`/`arc`/`ellipse`/`arcTo`/`quadraticCurveTo`/`bezierCurveTo` keep user-space points (curves flattened as added), `fill(nonzero|evenodd)` and `stroke()` draw them with the transform in force then (4 samples per pixel row, exact horizontal overlap) in colours or gradients; `stroke` honours `lineWidth`, `lineCap`, `lineJoin`, `miterLimit` (strokes are polygons per segment plus join and cap shapes, wound alike so their union is non-zero); `isPointInPath` tests the user-space path. Dashes, clips and `Path2D` (2026-11-10): `setLineDash`/`getLineDash`/`lineDashOffset` cut each stroked path into dashes before it is stroked (`canvas_path::dash_paths`: odd lists repeat, a bad or zero-length list leaves the line solid, at most 100,000 dashes a stroke; `strokeRect` and `strokeText` are not dashed). `clip()` keeps a full-bitmap coverage mask in the canvas (anti-aliased, intersected with the earlier clip, an `Arc` so `save` is cheap) that `fillRect`, `clearRect`, paths, text and `drawImage` multiply into their coverage; `save`/`restore` are forwarded to it, a resize drops it, `putImageData` ignores it as the spec says. `Path2D` shares the context's path methods (`PathBuilder`), copies another `Path2D`, takes SVG path data (M L H V C S Q T A Z, relative forms, arc flags run together) and `addPath(path, matrix)`; `fill`, `stroke`, `clip` and `isPointInPath` accept one. `roundRect` takes one to four radii, each a number or `{x, y}`, shrunk together when two on a side overlap (a negative radius is a `RangeError`). `createConicGradient` (colours swept clockwise from the start angle) and `createPattern` (an image, canvas or ImageData tiled in user space by `repeat`/`repeat-x`/`repeat-y`/`no-repeat`, nearest-pixel, `setTransform` accepted and ignored) are real, as `fillStyle`/`strokeStyle` for every draw; `direction` (`ltr`/`rtl`/`inherit`, saved with the state) turns `textAlign` `start`/`end` into the left or right side (`inherit` counts as `ltr`), and a line of text is shaped and put in visual order like page text (below).

Right-to-left text and bidirectional layout (2026-11-10): page text follows the Unicode Bidirectional Algorithm (UAX #9, the `unicode-bidi` crate for levels) and right-to-left layout.
- **Inline layout** (`layout/src/bidi.rs`, `inline.rs`): the pieces of an inline run become one paragraph string (a word its text, a space ` `, a box edge or atomic box U+FFFC, a `<br>` U+2028, an inline box with `unicode-bidi: embed/isolate/bidi-override/isolate-override/plaintext` its formatting characters). The paragraph's base direction is the container's `direction` (or the first strong letter for `dir=auto`/`plaintext`); a word whose characters fall on different levels is cut into one word per level; each line's items are put in visual order (rule L2, trailing spaces at the paragraph level, L1) and each text fragment carries `rtl` for an odd level. `text-align` defaults to `start`, and `start`/`end` follow the paragraph's direction while `left`/`right` do not; `text-indent` is taken from the start side; the last line of a `justify` paragraph sits at the start side; an inline box's start edge (margin, border, padding) is on the side of its own direction and its painted edges swap sides in right-to-left order.
- **UA sheet**: `dir=ltr|rtl` set `direction` and isolate, `dir=auto`, `<bdi>` and `<output>` isolate, `<bdo>` overrides, `textarea`/`pre` `dir=auto` are plaintext.
- **Painting**: `PaintCommand::Text.rtl` marks a run whose text is in reading order; the rasterizer draws it from its last character to its first with brackets mirrored (`blueice_font::visual_order`, `mirrored`). A letter-spaced run is emitted a character at a time in drawn order.
- **Arabic joining** (`blueice-font/src/shape.rs`): letters take their isolated, final, initial or medial form from the Arabic Presentation Forms (Arabic, Persian and Urdu letters; lam-alef ligatures), a form the face lacks leaves the plain letter, and measuring and drawing both go through `shape_in` so widths and glyphs agree. There is no OpenType layout engine: other ligatures, mark positioning and contextual forms of other scripts are not formed.
- **Block level**: an over-constrained block (fixed width, no auto margins) in a right-to-left container sits at the right (its left margin grows); a flex row starts at the right of a right-to-left container (`row-reverse` reads from the left there); list markers hang off the right edge and `1.` reads `.1`; `margin-inline*`, `padding-inline*` and `inset-inline*` resolve against the element's own direction in the cascade (UA `ul`/`ol`/`dd` indents use them).
- **Canvas**: `fillText`/`strokeText`/`measureText` shape the string, then put it in visual order for the context's `direction` (`blueice_layout::visual_text`); the formatting characters draw nothing.
- **Tables and selection**: a right-to-left table lays its columns out from the right. A line's fragments are in screen order and carry `Fragment.logical` (their reading-order piece), so the document-selection index sorts a line by it: copied text reads in logical order, a right-to-left run's clusters run leftward, and caret, hit-testing and highlight rectangles use the right edge as the start of such a run. Checked by eye on a Hebrew/Arabic page rendered with `examples/render_html` (right-aligned lines, joined letters, mirrored brackets, bullets and flex row on the right, table columns reversed).
- **`float` and `text-align-last`**: `float` and `clear` take `inline-start`/`inline-end` relative to the containing block's direction; `text-align-last` (inherited) places the last line of a run and every line a `<br>` ends, with `justify` stretching them too.
- **Vertical writing** (`layout/src/vertical.rs`): `writing-mode: vertical-rl | vertical-lr` (and `sideways-rl|lr` as those) and `text-orientation: mixed | upright | sideways`, both inherited. A vertical box is laid out in a turned frame and rotated back: inside it `Ctx::writing` makes every style read name the sides the turned frame sees (its `width` is the page's `height`, its `left`/`right` the page's top/bottom, its `top` the page's right in `rl` and left in `lr`), so block, inline, line-breaking and list code run unchanged with an inline size equal to the box's height (its own, or the viewport's when `height` is auto, then shrunk to the longest line). The box's own margin, border, padding and background stay in the page's frame. Blocks stack from the right (`rl`) or the left (`lr`); inside a line the letters' tops face right in both. Text runs are cut where orientation changes: ideographs, kana, hangul, fullwidth forms and emoji are `Upright`, the rest `Sideways` (a quarter turn clockwise); `upright`/`sideways` force one. `Fragment.orient` and `PaintCommand::Text.{orient, breadth}` carry it; the rasterizer draws a sideways run as the horizontal text turned clockwise about a baseline `ascent` inside the box's right edge, and an upright run one character below the other, centred, in the vertical presentation form (`blueice_font::vertical_form`, checked against Unicode's compatibility decompositions) where the face has one. The document-selection index, caret, hit-testing and highlight rectangles follow a vertical run down its column. Checked by eye on a page with Chinese `vertical-rl`, Japanese `vertical-lr` with Latin and digits, and `text-orientation: upright`.
- **More vertical writing**: `sideways-lr` writes text turned counter-clockwise, running up the page with lines stacking from the left (`Writing::SidewaysLr`, `TextOrient::SidewaysCcw`; `sideways-rl` is `vertical-rl` with every run sideways); the turned frame's mapping is a `Turn { block_reverse, line_reverse, inline_reverse }` used by `rotate` and its inverse `unrotate`. A horizontal box inside a vertical one (a `writing-mode: horizontal-tb` block or inline-block, and always `input`/`button`/`select`/`textarea`, set so by the UA sheet) is an orthogonal flow: `layout_orthogonal` lays it out whole in the page's frame at its own width or the room across the page (`Ctx::orth_room`), then turns it into the vertical frame (its text carries `Fragment.turned_back`), so turning that frame back leaves it as written; on a vertical line it takes room along the line by its page height and across the column by its page width. Pictures and other replaced elements keep their page size (`replaced_size` swaps the sides the turned frame sees). Absolutely positioned boxes in a vertical box are placed afterwards in the page's frame (their static positions are turned), and floats (`left`/`right` are the line-left/right sides, which are the top/bottom in a vertical box), tables (columns run down the page), flex rows and grids already ran correctly in the turned frame. `text-combine-upright: all | digits 2..4` sets the chosen characters side by side in one em (`TextOrient::Combined`; layout measures such a run as one em, the rasterizer shrinks it to fit and centres it). Line breaking gained the kinsoku rule that an opening bracket or quote is never left at the end of a line, and `hanging-punctuation: allow-end | force-end` lets a stop or comma at the end of a chunk hang past the line's end (both horizontal and vertical text). The selection index follows text running up too. Checked by eye on a page with each of these.
- **Hanging punctuation, whole-element combining, mixed block directions, flex items** (2026-11-11): `hanging-punctuation` takes `first`, `last`, `allow-end` and `force-end`: a stop or comma at the end of a line hangs past it only when it does not fit (`allow-end`) or always (`force-end`, so a right-aligned or justified line is laid out without it); a closing bracket or quote at the end of the last line hangs when it does not fit (`last`); an opening bracket or quote at the start of the first line hangs before it (`first`, left-to-right paragraphs). `text-combine-upright: all` takes the whole text of the element, across words and inline boxes, as one cell (the layout makes one piece of it), and the rasterizer squeezes a combined run sideways only, its glyphs keeping their height. A vertical box inside a vertical box of another mode (`vertical-rl` in `vertical-lr`, or `sideways-lr`) is an orthogonal flow too: it is laid out in the page's frame, its own mode turning its content, and turned into the outer frame. A vertical `display: flex | grid | table` container now runs its own algorithm in the turned frame (`layout_vertical_flow` dispatches on the display type; before, only block flow did), and a horizontal flex item in a vertical container is sized by its page height (`intrinsic::preferred_widths` and `content_widths` measure an orthogonal box that way).
- **OpenType layout** (`blueice-font/src/opentype.rs`, 2026-11-11): Arabic and Hebrew text is shaped with the font's own `GSUB`/`GPOS` tables through `rustybuzz` (a port of HarfBuzz): joining forms from the font's `init`/`medi`/`fina` lookups, ligatures (lam-alef and the font's others), kerning, and marks placed on their letters (a mark has no advance and an offset). `shape_for_drawing` returns glyphs in screen order for the direction asked (a script is shaped in its own direction and turned around if the other is asked); measuring (`measure_text_width_in`), the rasterizer, canvas text (`visual_runs` cuts a line into bidirectional runs, each shaped) and the selection index (`char_advances`: a ligature's width is its first character's) all use it, so a run is as wide as it is drawn. Only text in those scripts is shaped this way, so Latin text keeps its per-character advances and does not change by a pixel; a face a page brings as a variable font keeps the joining-form table of `shape.rs`. Upright characters of a vertical line are drawn with the font's own `vert`/`vrt2` alternate (`vertical_glyph`) where it has one, before the presentation-form table. Registered faces keep their file for this (`web::bytes_of`).
- **Shaping for every script, features, vertical metrics** (2026-11-11): all text drawn with a static or variable face (a variable one at its axis values, `VarInstance::shaper`) is shaped with the font's own tables, not only Arabic and Hebrew: kerning and the common ligatures are on, as in any browser, and contextual forms of the Indic, Southeast Asian and other scripts come out as the font makes them (Latin text got narrower by the kerning, 0.2px on the demo page, so `demo.dat` changed). A box's `font-kerning`, `font-variant-ligatures | caps | numeric | east-asian | position` and `font-feature-settings` (the last wins) become an OpenType feature list (`blueice_css::font_features`), registered as a small number (`blueice_font::FeaturesId`) that `PaintCommand::Text.features` carries to the rasterizer and that layout's measuring and the selection index use, so what is measured is what is drawn; letters spaced out with `letter-spacing` are not ligated. Widths are cached (32,768 entries). In a vertical line an upright character is set from the font's own vertical layout (`blueice_font::vertical_cell`: `vmtx` advance, `VORG`/default origin, `vert`/`vrt2` alternates): layout measures it by that advance (`vertical::upright_length`) and the rasterizer hangs the glyph from the pen where the font says. `hanging-punctuation` now works in right-to-left paragraphs too: a hung character is outside the line edge it is at on screen (the logical end is the left edge there).
- **Feature properties, synthesized small caps, canvas text, bidi override on blocks** (2026-11-12): `text-rendering: optimizeSpeed` turns kerning and the ligatures off (an explicit `font-kerning: normal` or `font-feature-settings` still wins); the `font-variant` shorthand takes the keywords of all its longhands and `font-variant-alternates` takes `historical-forms` and the functions that pick a feature by number (`stylistic(2)`, `styleset(1, 3)`, `character-variant(5)`, `swash`, `ornaments`, `annotation`). Small capitals that the face has no `smcp` for are synthesized as capitals at 70% of the size on the same baseline (`all-small-caps` shrinks the capitals too; `font-synthesis: none`, a list without `small-caps`, or `font-synthesis-small-caps: none` refuses): layout cuts a word into runs with a size share, `Fragment.size_scale` carries it, paint draws it smaller and moves it by the difference of the two baselines (`blueice_font::baseline_offset`, the figure the rasterizer draws by), and selection measures at the drawn size. Canvas text takes `fontKerning`, `fontVariantCaps`, `textRendering`, `letterSpacing` and `wordSpacing` (saved and restored with the state, validated like the rest, sent as one array with each draw): features reach the shaper, letter spacing is added after every letter without ligatures and word spacing after each space. A face with no `arab` layout table is given the presentation-form joins before shaping (`shape_run`, with each glyph's source character kept so selection widths stay right). `unicode-bidi: bidi-override | isolate-override | embed` on a block reads all of its text in the block's direction.
- **Script faces, vertical proportional metrics, canvas small caps and stretch** (2026-11-12): the engine now carries Noto Sans (Regular, SIL Open Font License, `assets/NotoSansScripts-LICENSE.txt`, credited on `about:credits`) for Devanagari, Bengali, Gurmukhi, Gujarati, Tamil, Telugu, Kannada, Malayalam, Sinhala, Thai, Lao, Myanmar and Khmer, about 1.8 MB in all. `font_for_char` tries DejaVu, then the script's own face (found by code point range, parsed on first use, so Latin text still parses only DejaVu), then the CJK face; the faces answer to their names in `local()`. Their text is shaped by the font's tables like any other (conjuncts, vowel signs, Thai tone marks). Upright text in a vertical line is set as a whole run from the font's vertical layout (`blueice_font::vertical_glyphs`: `vert`/`vrt2`, `vkrn` pair kerning, `vmtx`/`VORG`, per-glyph offsets), layout measures it the same way, and `font-variant-east-asian: proportional-width` or `font-feature-settings: "vpal"` gives the proportional alternates that tuck brackets and stops in (`pwid` is `vpal` in a vertical line). Canvas text synthesizes small capitals where the face has no `smcp` (each piece carries its own size; `fontVariantCaps` set by a `font` shorthand naming `small-caps`, and reset by any other `font`), and takes `fontStretch` (reset by the `font` setter, winning over a stretch keyword in the shorthand it follows) for faces with a width axis.
- **Done in this batch**: `@font-feature-values` is parsed (merged per family, last definition wins, names case-sensitive) and `font-variant-alternates` names resolve per CSS Fonts 4 (`stylistic`→`salt`, `styleset`→`ssNN`, `character-variant`→`cvNN`, `swash`→`swsh`+`cswh`, `ornaments`→`ornm`, `annotation`→`nalt`, `historical-forms`→`hist`; the earlier numeric `stylistic(2)`→`ss02` form was non-standard and is gone). `petite-caps` falls back to `smcp` (or synthesized small caps), `all-petite-caps` adds `c2sc`, `unicase` synthesizes small capitals for the capitals when the face has no `unic`, `titling-caps` has no fallback, and `font-feature-settings: "smcp" 0` / `font-synthesis` refuse synthesis. `text-spacing-trim` (space-all, normal, space-first, trim-start, trim-both, trim-all) draws trimmed fullwidth marks with `halt` (`vhal` vertically), only where the face makes the mark narrower; trim-start/trim-both hang the blank half of an edge mark. Regular-only fallback faces get synthesized bold (smear) and italic (shear) in raster and canvas. Twelve more Noto faces are bundled (Ethiopic, Tibetan as Noto Serif, Cherokee, Mongolian, Thaana, Syriac, Javanese, Balinese, Yi, Runic, Coptic, Glagolitic); Georgian and Armenian were already covered by DejaVu.
- **Not done**: `text-spacing-trim`'s `space-first` behaves as `normal` (line-start opening marks are never trimmed by either; only `trim-start`/`trim-both` do), which is believed but not verified against the spec's exact wording; marks in adjacent inline elements are trimmed (covered by a test); Noto faces are Regular only (bold/italic are synthesized).

## Page scripts off the session thread (2026-11-03)

**Problem, measured.** In the macOS app on tw.yahoo.com, a wheel scroll's frame took a
median 221 ms (p95 831 ms, max 7.7 s) because the core ran page scripts on the thread that
answers input: one React render is a single timer callback of about 7 s here, and a steady
stream of 200–300 ms callbacks followed it.

**What was found on the way (all fixed, with tests).**
- A scroll rasterized the whole page and cropped one screenful (10–15 s per scroll on a
  1,500-item page in a debug build). Paint and raster now cover only the visible band; the
  render-pipeline crates are optimised in dev/test profiles.
- `TextEncoder`, `TextDecoder`, `btoa` and `atob` were per-character script loops (a 6 MB
  string exhausted the 384 MB heap; `btoa` cost about 7 µs a character). They are native
  bridge operations.
- `JSON.parse`, iterators, `for-in`, `RegExp` results and `String.split` gathered every GC
  root at each allocation, which a deep call stack makes expensive. They use
  `with_roots_lazy`. The longest Yahoo turn went from 35 s to about 7 s.
- A timer callback now has a wall-clock limit (20 s, a guard against a loop that never ends,
  not a responsiveness target; Yahoo's longest real callback is about 7 s), and a pass over
  the due timers stops starting callbacks after 30 ms. A stopped callback is reported with
  the functions it was in. `BI_DIAG` reports every callback over 80 ms; `BI_SCRIPT_LIMIT_MS`
  overrides the limit while measuring.

**The change.** With `blueice-core --web-scripts --async-scripts` a document's `WebHost` lives
on a thread of its own (`web/worker.rs`). A turn is a hand-off: the page lends a copy of its
document, styles and layout boxes, says what to run, and keeps painting and answering input
from what it has; the result (the document back, navigations, requests, canvases) is taken at
the next tick. One turn is in flight at a time. The launcher passes both flags to every core it
starts (`--no-page-scripts` turns them off). Page startup and the blocking callers still wait
for their turn.

**Result** (same app, same page, 95 wheel notches, frame latency):

| | scripts on the session thread | scripts in the background |
|---|---|---|
| median | 221 ms | 13.8 ms |
| p95 | 831 ms | 17.1 ms |
| max | 7.7 s | 146 ms |

Page position and the document position of every tracked node were identical in both runs.

**Limits of the thread version, stated plainly.**
- A thread is not a process: a script that crashes the realm or exhausts memory still takes the
  core with it (the process version below removes this).
- A change the core makes to the document while a turn runs (typing into a field, say) is
  overwritten when the turn's document comes back.
- A callback that runs past the wall-clock limit is stopped and cancelled, so a legitimately
  longer one would lose its work.

**Also found: the launcher drops a client that stops reading.** Its per-client writer gives up
after 5 s on a full socket and the client's end stays open and silent, so an MCP session idle
between tool calls on a page that keeps repainting never got another reply. The MCP connection
now reads on a thread of its own and keeps only the latest unsolicited frame notice per tab
(`backend/mcp-server/src/unix/drained.rs`). The launcher's behaviour is unchanged.

### A process of their own (2026-11-03)

`blueice-core --script-process` (with `--web-scripts --async-scripts`) runs each page's
scripts in a child process: the core starts itself as `blueice-core --page-scripts-child
<socket>` (no new binary to package). The launcher passes it by default (`--no-script-process`
keeps the thread). A script that crashes, hangs or eats memory costs the page its scripts, not
the core; tested with `kill -9`, after which the page keeps what it last had and a new document
gets scripts again.

*What crosses the boundary.* A turn is plain data (`web::turn::Turn`: startup, a loaded script,
after-layout, scroll, network calls, tick) in a hand-written length-prefixed binary format
(`web::wire`; every message is round-trip tested and refused when truncated or corrupt).
- **The document** lives in the child. The core sends it once (`Document::encode`/`decode`,
  which keep node IDs, tree links, gaps and the next ID) and fetches it back, with the DOM's
  change journal (`Changes::encode`/`decode`, `absorb_changes`), when a turn changed it, so
  incremental restyle and layout reuse still work across the swap. A change the core makes to
  its own copy is detected by a revision counter and sent before the next turn.
- **Layout boxes** go to the child once per layout, with the next turn, so
  `getBoundingClientRect` never leaves the process. An earlier version asked for each box over
  the socket; an `IntersectionObserver` pass asks for thousands, and the core was held for about
  110 ms per layout.
- **Computed styles and pictures** are asked of the core mid-turn, one question at a time, and
  cached in the child until the next layout.
- **Everything the scripts want to do outside** (network requests, navigations, canvas pictures,
  scripts they insert) comes back as data and is reviewed by the core exactly as before. The
  child has no network or file code path.
- Reports on layout (`AfterLayout`) run as background turns instead of blocking the session.

*Measured* (macOS app, tw.yahoo.com, 95 wheel notches, frame latency, same page and steps):

| | scripts on the session thread | background thread | own process |
|---|---|---|---|
| median | 221 ms | 15.3 ms | **13.4 ms** |
| p95 | 831 ms | 25.7 ms | **20.2 ms** |
| max | 7.7 s | 115 ms | **39.5 ms** |

The loaded page is the same: both modes reach 507/508 nodes with the same roles at the same
rate, and the page position and every tracked node's position were identical in all runs.

*Not done, stated plainly.*
- **No operating-system sandbox.** The child is a separate process, not a restricted one: no
  `sandbox_init`, no resource limits. It has no network or file code path of its own, but nothing
  stops a compromised realm from using the OS. Memory is bounded by the realm's own 384 MB heap
  limit, not by the OS.
- A turn that runs past 90 s is ended by killing the process (the realm's own 20 s per-callback
  limit comes first).
- Page startup and a script the page inserts later are fetched and run with the session waiting
  (the fetch is network I/O on the core's thread).
- A change the core makes to the document while a *background* turn is running is lost when that
  turn's document comes back.

## Non-goals

- Raw HTTP/DOM handles for AI clients; the MCP surface stays typed and
  untrusted-framed.
- A second JavaScript realm or DOM for automation; DevTools/automation stay
  Phase 17 clients of the same core.
- Declaring site compatibility. Passing M5 means one fixture works, not that
  arbitrary sites do.

## Render gaps found against Safari (2026-11-12)

Safari could not be driven in this session (screen recording, `safaridriver` remote automation and
"JavaScript from Apple Events" are all off), so these were found by reading each page's source and
comparing BlueIce's render with what the standards and Safari do, not by a side-by-side. Pages:
example.com, Hacker News, and small probe pages.

Fixed, each with a test:
- `insertBefore(node, node)` (what `prepend` does to a first child) moved the node to the end
  instead of leaving it; example.com's language picker came out reversed.
- The root (or, failing that, body) background painted only the content height; it now covers the
  whole canvas (`blueice_paint::canvas_background`, drawn first in `Page::render_band`).
- A block-level picture with `margin: auto` (`svg`/`img { display: block; margin: 0 auto }`) was not
  centred: the forced width skipped the auto margins.
- An inline element's bounds (AI representation, focus ring, scroll-into-view) covered only its first
  word; `find_fragment_bounds` now returns the union of all its fragments, like `getBoundingClientRect`.
- A multi-layer background (`background: url(x), linear-gradient(...)`, Hacker News's vote arrows)
  drew nothing: `url_of` wanted the whole value to be one url and the shorthand kept only its first
  layer. Layers are now split at top-level commas (`blueice_css::background_layers`).
- `mask-image` (and `-webkit-mask-*`, the `mask` shorthand) was ignored, so every icon drawn as a
  coloured mask (Wikipedia's menu, search, language icons) was a solid square. The mask picture's
  alpha now cuts the `background-color` into its shape (`mask-size/position/repeat` apply).
- A `background` shorthand with no position put its picture vertically centred (a lone `0%` means
  "x = 0, y = centre"); the default is now `0% 0%`.
- Only 48 pictures were fetched per page, taken in file order from every stylesheet, so a page with
  an icon set (Wikipedia: 273 `url()`s) lost the ones it used. The limit is 160 and the pictures of
  rules whose selector key (id, class, tag) occurs in the page come first.
- Underline/line-through stopped at every space; the gap between two words of one element is now
  covered (`Fragment.deco_after`).
- Quirks mode (no doctype) was parsed but never reached CSS. `Document::quirks_mode` now carries it
  and the cascade adds the "tables inherit" quirk (a table does not inherit `text-align`, font
  weight/style/variant, `line-height`, `white-space`), which is why every cell of Hacker News was
  centred under its `<center>`. Fixing it exposed that `initial` on a keyword property such as
  `text-align` fell back to the parent's value; `initial` now resets it. A snapshot decoded for the
  script process drops the flag (the script side does not style).

Side-by-side with Safari (2026-11-15). Safari became scriptable once "Allow remote automation"-style
settings were on (AppleScript `do JavaScript` returns every element's `getBoundingClientRect`); a
scratch tool collects Safari's boxes and BlueIce's (`BI_DUMP=y0,y1` of the ignored dev test
`live_page_to_png` prints every box with absolute coordinates, `BI_CLASS=name` prints the computed
display of elements with that class) and lists the first differing boxes. Found and fixed, each with
a test written first (the tests for the quirks line, the table margin and the flex `min-height` line
were red before their fix):
- `grid-template` (the shorthand) was not expanded at all; Wikipedia's page, header and body grids
  lost their columns. `rows / columns` and the `"area" size` forms are now split into the longhands.
- A lone-keyword `grid-area: pageContent` is lower-cased by the cascade while `grid-template-areas`
  strings were not, so camel-case area names never matched; area names now compare
  case-insensitively (a deviation from the spec, which is case-sensitive).
- `clear` on a float was ignored (Wikipedia stacks its infobox and sidebar with `float: right;
  clear: right`).
- Measuring a flex container for max-content gave `flex-grow` items the "unlimited" room, so a
  growing container measured a million pixels wide and its wrapping parent pushed it to a second
  line (Wikipedia's header search); a block-level picture with auto margins measured the same way.
- A single-line flex container is as tall as its `min-height` (held by `max-height`), so a
  `min-height` button centres its label.
- Text was painted at the top of its line box: half-leading (a line taller than the glyphs) was
  ignored, so every `line-height: 1.6` page had its text a few pixels high and underlines (which
  did allow for it) were off the text. Paint now centres the glyphs in the line box.
- `placeholder` text of empty `input`/`textarea` was never drawn (`FragmentKind::Placeholder`, muted
  `#757575`, not selectable or findable).
- `@supports` knew only a handful of properties and `display: block | inline | none`, so
  `@supports (display: grid)` (Wikipedia's TOC, many sites' layout) was false; it now reports what
  layout and paint actually honour (grid, flex, sticky, gap, aspect-ratio, transform, ...).
- A table with a `width` and `margin: 0 auto` (or inside `<center>`) was not centred: the table
  branch reset margins the general branch had just shared out. Hacker News is centred now.
- A table with extra room gave it to every column in proportion; a column with a `width` of its own
  now keeps it while an automatic column can take the room (HN's 18px logo cell).
- Quirks mode's line-height rule: a line holding only pictures has no strut, so HN's 20px logo cell
  is 20px, not 23.

Result: Hacker News boxes now agree with Safari to the pixel in x/y (the remaining width differences
are text metrics); Wikipedia's header, title, toolbar, infobox stacking, TOC and body column agree
with Safari's measured positions (x=264 content column, title y=90, header 66px).

Open, not fixed:
- Fonts: `system-ui`, `-apple-system`, Helvetica, Verdana and similar fall back to DejaVu Sans, so
  text is wider than Safari's and line breaks differ (example.com's paragraph is 3 lines, Safari's 2;
  lobste.rs nav items are 9-11px wider; HN's inner table 8px narrower). Not a layout bug.
- Differences that come from running scripts (Safari ran the page's JavaScript before measuring):
  Wikipedia's TOC sub-items are collapsed by script; python.org hides its `#nojs` notice by script.
  Compare with `BI_SCRIPTS=1 BI_ASYNC=1` for those.
- python.org: the header's `float: right` options bar was laid out full width because a right float
  inside a content-width measure sat a million pixels out (fixed). Modernizr reported `touch` (the
  engine defined `ontouchstart` and the other touch handler properties, which a desktop Safari does
  not) and `no-svg` (no `createSVGRect`), so the page hid its main navigation; both are fixed, and
  a freshly made element's computed `display` is its tag's default instead of an empty string
  (jQuery 1.8 `.show()` needs it). Still differing: the header is 262px shorter than Safari's (300 vs
  562) because the flexslider slideshow's active slide stays `display: none` (jQuery's `css()` reads
  a computed style that is only refreshed at the next layout, so scripts that read after writing in
  one turn see stale values), the search form's Font Awesome icon has width 0, and Modernizr's
  `fontface` / `generatedcontent` tests report false (they measure an element styled by a `<style>`
  they just inserted: the JS realm cannot lay out synchronously, so `offsetTop`/`offsetHeight` of
  new nodes are 0). A synchronous layout read from script is the underlying gap.
- rust-lang.org: a `<select>` was always 20em wide, which pushed the header's language picker to a
  second line; a drop-down with no width is now as wide as its longest option plus the arrow
  (fixed, tested). The header is now one line like Safari's; the logo link box is 11px wider than
  Safari's (91 vs 80) and the nav 16px taller. Analysed 2026-11-16: the UA gave `select` `height: 2em` and an
  arrow gutter even with `appearance: none`; now one line tall with no gutter when the page draws its own
  look (tested), so the nav matches Safari and the select/logo are 11px off, which is DejaVu's glyph
  widths against Fira Sans/Helvetica (font availability). A closed `<details>` showed
  its content (no UA rule); `details:not([open]) > :not(summary) { display: none }` fixes it
  (tested), cutting lobste.rs's body overshoot from ~700px to 108px. `vertical-align: middle` was a fixed
  0.25em baseline shift; it now centres the box on baseline + half the x-height, so a 16px avatar
  no longer makes the byline line 28px instead of 23px (tested); story rows now match Safari. Still
  open there: the vote column is 5px taller (inline-flex `upvoter`), the body is 75px short of
  Safari's, and nav items are 9-11px wider (text metrics first).
  Not a browser-interpretation difference but a font-availability gap (recorded here as such, not
  as accepted): Safari draws `system-ui`/Helvetica with macOS system fonts, BlueIce bundles only
  DejaVu/Noto, so glyph advances and line metrics differ. This accounts for lobste.rs' nav widths
  (9-11px), the 51 vs 46px vote column (a 1.2rem `system-ui` triangle) and the tag pill rows
  (23 vs 25px). Closing it needs system-font loading or metric-compatible faces, not layout work.
- python.org header (root cause found 2026-11-16; FIXED the same day, see "Fresh styles in a turn" below; the text that follows is the analysis): `#dive-into-python` has no
  `flexslider` class when `.flexslider()` runs, so `.flexslider .slides > li { display: none }` does
  not match yet; the constructor adds the class, then calls `slides.eq(0).fadeIn()`. A browser
  recalculates style synchronously, sees the slide hidden and `fadeIn` shows it. The realm reads the
  styles and boxes snapshotted at the start of the turn (display `block`, 980 wide), so jQuery's
  `:hidden` is false, `fadeIn` does nothing, and the stylesheet then hides the slide for good (the
  header ends 262px short). Calling `fadeIn` again later works (verified). The fix is the same
  mechanism Modernizr's `fontface`/`generatedcontent` tests need: a script that reads computed
  style, `offsetWidth` or a rect after changing the DOM in the same turn must see a fresh cascade
  and layout. Needs an in-turn flush: the realm sends its pending DOM changes to the page, the page
  restyles and lays out (the incremental cascade and layout cache exist), and the realm continues
  with the new styles and boxes; in process mode that is a new round trip over the worker channel.
  Not a browser-interpretation difference.
- Wikipedia: a block that clips overflow or is `flow-root` (the headings) now sits beside a float
  instead of under it, as Safari does (tested; heading widths match, 428). Auto table columns between
  their min and max content widths now share the room in proportion to their max widths (WebKit's
  auto layout, not linear interpolation; tested), cutting the infobox height error from 153px to 90px.
  A `line-height` in em/rem/% is now fixed at the declaring element and inherited as pixels
  (`.infobox { line-height: 1.5em }` made its larger headings 26px lines instead of 21px; tested), so
  `infobox-above` is 23px like Safari's. The page still differs: rows
  run taller than Safari's so y drifts down (first heading +84px, infobox 973 vs 820), not yet analysed;
  a black square next to "View history" when scripts run; dropdown-arrow icons still solid squares.
- Multi-layer backgrounds are only partly supported: the first loaded picture and the first gradient
  of a layer list are drawn, not the full stack with per-layer size/position/repeat.
- `get_console_messages` answered "Page console is unavailable" on a local test page.
- Quirks mode is only "no doctype"; the legacy-doctype table, the body-height rule and the
  image-baseline quirks other than the picture-only line are not implemented.
- `grid` shorthand (not `grid-template`) and subgrid are still not expanded/supported.

### System fonts and the Wikipedia article page (2026-11-16)

The font-availability gap above is closed where the OS has the fonts: `blueice_font::system`
(opt-in, `set_enabled(true)`; the live-page dev test turns it on, `BI_SYSFONTS=0` off) reads
Helvetica/Times/Courier/Menlo/Arial/Georgia/Verdana/Times New Roman and the variable SF face
(`system-ui`, `-apple-system`) from the macOS font folders at use, splits `.ttc` files into faces
(weight/slant from `OS/2`/`head`), and registers them as page faces, so widths match Safari
(Wikipedia's "Contents" heading 61px = 61px). `line-height: normal` for such a face is
round(ascent)+round(descent)+round(gap) (WebKit; Apple's own Helvetica/Times/Courier add 0.15em,
measured sizes 9-30), and ascent/descent of a face are whole pixels. Form controls take
`system-ui` 13.33px with `line-height: normal` (WebKit's `font: -webkit-small-control`).
Also fixed (each tested): an inline-flex container sits on its first item's baseline even when it
clips overflow; flex and grid items are formatting roots (an empty child's margin stays inside:
Wikipedia's site notice); an item spanning a `fr` row asks only that row for height (the article
grid's header was 26px too tall).
Wikipedia "Rust (programming language)": total height difference 2747px -> 531px; header, TOC rows
and the infobox top now match. Still open there: ~531px accumulated lower in the article, expand
icons 20px vs 12px (mask/background-size icons), the hidden `vector-dropdown-label-text` abs
position, infobox label column 110 vs 106. Not done: Windows/Linux system fonts (the bundled fonts
still apply there; `blueice-core` does not yet enable system fonts, only the dev test).

### Fresh styles in a turn, and the `font` shorthand (2026-11-16)

A realm (thread or process) now restyles its own document when a script reads a computed style or
a box after changing the DOM in the same turn: the page sends its linked stylesheets once
(`ToChild::Sheets` / `Handoff.sheets`), `DomState::fresh_styles` cascades the realm's document
(full once per turn, then incrementally from the document's pending change journal,
`Document::pending_changes`), and a box that is `display: none` now (itself or an ancestor) reads as
`[0,0,0,0]`. A per-turn time limit (1.5 s release, 8 s debug) stops a script that changes and asks
in a loop. This is what jQuery's `fadeIn` after `addClass` needs, and it fixed python.org's slider
(header 0 -> 280px, page height gap 687 -> 175px). Test: `a_script_that_changes_a_class_then_asks_sees_the_stylesheets_effect_at_once`.
The `font` shorthand was not expanded at all (python.org's body font fell back to the default);
`font: [style weight stretch] size[/line-height] family` now sets the longhands (tested).
Recorded as a browser *interpretation* difference, not fixed: a `<pre>` (`white-space: pre-wrap`)
whose text ends in a newline is one empty line taller in Safari/WebKit (Wikipedia code blocks:
8 lines vs 7); the CSS text model gives 7 and Blink/Gecko differ from WebKit here.
Still open and not interpretation: python.org's header is 15px too tall and its search form wrong
(input 187 vs 224 wide: `font-size` on `.search-field`); Wikipedia's `mw-collapsible` navboxes are
expanded because the ResourceLoader modules that collapse them do not run (about 475px of the
remaining height); solid-square icons; multi-layer backgrounds; lobste.rs tag pills 2px narrow.

### Form controls, CSSOM, floats (2026-11-16, later)

Controls match Safari's measured defaults (macOS): 11px `system-ui`, content-box, 2px border and
`2px 5px` padding on a text field (155.9 x 21 at 20 characters; `size`, `cols`, `rows` set the
content box at 0.6357em per character; tested against Safari). `style.sheet.cssRules`,
`insertRule`, `deleteRule` and `document.styleSheets` now exist (Modernizr's `fontface` test), and
a realm lays out its own document for a box the page never laid out (an element a script just
made: Modernizr's `generatedcontent`), so python.org gets Safari's `fontface generatedcontent`
classes and its search icon. A right float after inline content starts at that line's top, and a
shrink-to-fit box counts a line's text together with the floats beside it. python.org header: 557px
vs Safari 562px; page 2523 vs 2701px.

### Inline boxes, controls and nowrap spaces (2026-11-16, last batch)

An inline box whose font or line-height differs from its parent's now counts toward the line
(`Piece::Strut`): python.org's widget titles are 32px like Safari's. A `display: inline` form control
computes to `inline-block` (WebKit), `font: inherit` sets every font longhand, a control's text is
measured in the page's own face, and collapsible spaces at the ends of a `white-space: nowrap` run
vanish (python.org's search button 46px). python.org header 562px = Safari's; the remaining 168px
of page height is the random "success story" block (a different story, 362px vs 173px, is served on
each load) plus a few pixels. Wikipedia: navbox collapse needs the site's ResourceLoader JS (about
475px, open); `<pre>` trailing-newline line is a WebKit-vs-others interpretation (recorded above).
Open and not interpretation: solid-square icons, multi-layer backgrounds.

### Wikipedia navbox, :scope, empty-box margins (2026-11-16, evening)

The navbox "gap" was time, not a missing feature: the ResourceLoader chain (`mediawiki.page.ready`
hook -> `jquery.makeCollapsible` -> site JS `autocollapse`) runs one script turn after another, and
in a debug build each turn is followed by a 0.3-2 s restyle+relayout of a 3,000-node page, so a 10 s
dev wait stops before the navboxes collapse. With enough time (`BI_WAIT=45`) `#mwGIs` is 36px,
Safari's value, and the whole page is 34356px against Safari's 34338px (18px). `:scope` now exists
in selectors (`element.querySelectorAll(':scope > tbody > tr')`, which makeCollapsible-era code
uses), checkboxes and radios are 12px boxes without padding or border (Safari: 12x12), an empty
box inside an empty box collapses its margins through (Wikipedia's site notice is 24px, not 48),
and the dev test has `BI_WAIT_AFTER`. What remains on Wikipedia: the two-code-block `<pre>`
trailing-newline lines (recorded above as WebKit's reading) and small per-figure offsets.

### Google (2026-11-17)

The search results page cannot be compared: Google answers BlueIce's honest user agent with a
JavaScript verification page, where Safari gets the results (a bot check; BlueIce does not get
around it, and nothing was spoofed). The home page was compared, and on the same saved HTML
loaded in both browsers 10 elements differ (Apps button 44 vs 48px, 1px text widths, 10px of
page height; the Apps padding is a class that Safari's script toggles). Fixed on the way: the
generic `sans-serif` of a `zh-*` page is PingFang (Latin letters too), CJK text falls back to the
system's PingFang, custom property names are case-sensitive (`--Mhs7de`; Google's whole type scale
was lost), `CSSStyleRule`/`CSSRule`/`CSSStyleSheet` exist (Google's script threw a ReferenceError
and never finished), and push buttons are `border-box` as in Safari. Google serves different HTML
and CSS to different clients, so Safari's Google and BlueIce's Google are never the same page.

### Icons from late styles, and system-ui (2026-11-17)

The solid squares were masks whose picture nobody had decoded: Wikipedia's icon styles arrive
after the page loaded (ResourceLoader inserts them) with `mask-image: url("data:image/svg+xml;...")`,
and the page only decodes the pictures its load fetched. `data:` URLs are now decoded the first
time a style wants them (test: a mask given as an inline data URL), and the TOC chevrons are
drawn. A regression of mine is fixed too: `system-ui` text drew nothing, because this macOS's
San Francisco keeps its outlines in a table no font library here reads (ttf-parser and fontdue
both return empty glyphs), so every control's text vanished. Helvetica Neue stands in for it now.
Because San Francisco cannot be drawn, `system-ui` text is a little narrower or wider than
Safari's: a font-technology limit, recorded, not an interpretation difference.
Still open on Wikipedia: the blue square beside "60 languages", the blue dot under the bookmark,
and the default push button (Safari draws a native rounded control; BlueIce a flat box).

Pictures on generated boxes (2026-11-17): a `::before`/`::after` box keeps its own style under a
pseudo node id, and the picture maps were looked up by the fragment's real node, so a dropdown
arrow (`label::after { mask-image: url(...) }`) or any generated background picture was never
drawn and left a solid colour square. Both maps are keyed by the style node now (tested for a mask
and a plain background picture). Wikipedia's blue dot under the bookmark is not a defect: Safari
has the same `mw-pulsating-dot` element at the same place.

Default push button (2026-11-17): `button` had no padding, border or background, so it was a bare
text run. It now has Safari's measured padding (`0 6px 1px`), a 2px pale frame, white fill and a
5px radius: 31.3 x 18.2px for "Go" at 11px against Safari's 30.84 x 18. Safari draws the real
control natively (gradient, shadow); this machine has no screen-capture permission, so the exact
native look could not be compared by eye and the frame is an approximation. Recorded as such.

Multi-layer backgrounds (2026-11-17): `background: a, b, c` keeps each layer's picture, repeat,
position and size (`-blueice-background-layers`), the engine keeps each layer's picture by
`(node, layer)`, and paint draws them last to first so the first ends on top. A layer's own
`no-repeat` now applies to that layer alone (`url(x), linear-gradient(..) no-repeat` tiles the
picture, as Safari does). Still single-valued: longhand lists such as
`background-size: 10px, auto` apply their first value to every layer.

## Shadow DOM (composed tree)

`blueice_dom::Document` keeps a host -> shadow-root map (in the snapshot too). Drawing uses the *composed* tree: `composed_children`/`composed_parent` show a host's shadow tree, put the host's children into the `<slot>` that names them (an unnamed slot takes children naming none; a child naming no slot is drawn nowhere; an empty slot shows its fallback). The cascade and layout (`Ctx::children`/`parent`) walk it; `slot` is `display: contents`; `:host`/`:host(sel)` match a shadow host; a `<style>` inside a shadow root is a `Rule { scope: Some(root) }` that reaches only that tree and its host. With any shadow root, incremental cascade/layout caches fall back to a full pass (the change journal does not describe the composed tree). JS: `attachShadow` makes a real root (`ShadowRoot`), `shadowRoot`, `host`, `assignedNodes/assignedElements/assignedSlot`, `slot.name`.

Not done: event retargeting, `::slotted`, `::part`, `adoptedStyleSheets` painting (stored only), declarative shadow DOM (`<template shadowrootmode>`), `slotchange`.

Open, separate gap found on MDN: Lit custom elements never upgrade because dynamic `import()` of the site's chunks reports "module ... was not supplied by the host" (no module fetching for dynamic import), so MDN's menu still differs from Safari.

### Shadow DOM follow-up: declarative roots, Lit hydration, chunk prefetch

- `<template shadowrootmode>` / `shadowroot` is parsed into a real shadow root (`blueice-html`); `host.shadowRoot` shows it to scripts.
- Lit's SSR marker comments (`<!--lit-part-->`, `<?lit$..$>`) are kept as `#comment` elements (`data` attribute); every other comment is still dropped. `#comment` is `display: none` and is not an element sibling or content for `:empty`.
- `NodeFilter`, `TreeWalker`, `NodeIterator` exist (they were stubs; Lit's first update threw `ReferenceError: NodeFilter`), and comments have `nextElementSibling`/`previousElementSibling`.
- Webpack's computed `import("./" + u(id))` chunks are found from the runtime's filename table plus the `"./x/element.js":["id",[chunks]]` context map, for the custom elements the page's HTML uses (`webpack_chunk_urls`). A general lazy module loader in the VM is still open.
- A `<dialog>` without `open` is `display: none`.
- MDN `/docs/Web/CSS` now matches Safari's header (no open mega menu). Still differing: the h1 in `.reference-layout__header` is 16px high of Safari's (its `margin: 1rem 0` is lost), page height 4591 vs 4270, the navigation search box 28 vs 34px, the logo svg size; the diff script also pairs the off-screen skip links wrongly.

### MDN layout fixes (second round)

- A grid/flex item under a `display: contents` child of the container is still an item (its own formatting root), so MDN's `h1 { margin: 1rem 0 }` stays inside `.layout__header`.
- A media range bound may be `calc()`/`min()`/`max()`/`clamp()` (`(width >= calc(1rem * 2 + 31rem))`); it was "unknown", which hid MDN's sidebar margins.
- An absolutely positioned replaced box with a width and `height: auto` takes the height its aspect ratio gives.
- After a script adds a stylesheet to a document with shadow roots, the restyle is a full cascade (the incremental by-rule search does not walk shadow trees).
- A shadow tree's rules reach its own host only through `:host`; a plain `.button` rule no longer styles `<mdn-button class=button>`.
- Linked stylesheets: 64 per page (was 16; MDN links 17 and its footer sheet was dropped).
- Compare-script caveat: Safari reports geometry for the contents of a closed `<details>` (content-visibility), BlueIce does not lay them out, so the sidebar list pairs up wrongly in a naive diff; and the viewport height must match (sticky sidebars are `100vh` tall).

### MDN layout fixes (third round)

- **Comment nodes never match selectors.** Lit's `<!--lit-part-->` markers are stored as `#comment` elements; `matches()` now returns false for them, `previous_element`/`element_sibling` skip them and `:empty` ignores them. Root cause of "custom elements never defined": `querySelectorAll('*')` returned comment nodes and broke the upgrade loop. Regression: `selectors_and_element_lists_never_include_a_comment_node`.
- **Grid longhands.** `grid-row-end: span N` / `grid-column-start` are honoured (`placement_of` longhand override, `Value::List` span in `parse_single_line`); fixes the MDN footer row heights. Test: `the_longhands_grid_row_end_and_grid_column_start_place_and_span_an_item`.
- Dynamic imports started while a module waits on top-level await all settle (regression test in `page/web_scripts.rs`).
- MDN `/docs/Web/CSS`: body height 4270 = Safari; footer within 1px. Open: 1px accumulated offset after the second-level h2 (2838 vs 2837).
- **Correction: the MDN 1px was not a font-metrics difference, it was missing `size-adjust`.** MDN's `JetBrains Mono` `@font-face` has `size-adjust: 95%`; Safari draws and measures that face at 95% and takes a page face's ascent and descent unrounded (Inter's content area is 19.36px, `code`'s 20.064px). The engine ignored `size-adjust` and rounded every face's ascent/descent, so lines holding `<code>` were 28.5px instead of 28.35px and the error accumulated. Now: `@font-face size-adjust` is parsed (`FontFaceRule::size_adjust`), kept per face (`blueice_font::web::set_size_adjust`), applied to measuring, line metrics and glyph drawing (`adjusted_size`), and a page-supplied face's ascent/descent are unrounded (the operating system's own faces stay whole pixels). `BI_FRAC=1` prints fragment boxes with two decimals.
- **Flow-relative border shorthands** (`border-block`, `border-block-start/end`, `border-inline`, `border-inline-start/end`) were dropped, so MDN's footer lost its 1px top border. The inline ones follow `direction`.
- **Grid: `align-content: normal` stretches `auto` rows** to a definite container height, so `align-items: center` items centre in the whole row (MDN's header nav, 1-2px).
- **`conic-gradient()`** (backgrounds) and **gradient `mask-image`** with `mask-composite: intersect` are painted (`PushMask`/`PopMask`; picture masks are still the engine's tinting path).
- **Correction: Google's AI-mode glow is not visible at rest.** Its container `.fZhNMe` is `opacity: 0` until focus/animation, so Safari paints nothing there either. The remaining geometry differences on `.Tdahud`/`.tgPjse`/`.eruMcc` are Safari reporting transformed bounding boxes (`scale: 7 1.5`, rotations) against our untransformed layout boxes, a measurement difference rather than a rendering one.

### Google home vs Safari (fourth round)

Compared at Safari's own viewport (`BI_WIDTH=1280 BI_HEIGHT=848`; the harness used to hard-code 900 tall, which moved every flexible-height box). Fixed:

- **A float gives its inline-block parent no baseline.** `.gb_D{display:inline-block}` holding only a floated link rests on its bottom edge, so the line keeps the strut's descent (header 48 → 53px). Float fragments are now `out_of_flow`.
- **A `<textarea>` whose height is only its `rows` size stretches in a flex line.** The UA/presentational height is the control's intrinsic size, not an author height (search field 41 → 50px).
- **A fixed-height `<button>` centres its block content** vertically (WebKit), e.g. the "AI Mode" button's 20px row in 36px.

Still different, with the reason:

- Safari is signed in (avatar in the header) and is served a different variant of the buttons row; that is page state, not rendering.
- The voice-search icon is absent here because the page feature-detects `webkitSpeechRecognition`, which BlueJS does not provide (a missing Web API, tracked in `BROWSER_INTEGRATION_TODO.md`).
- **2D transforms and `filter: blur()` are now painted** (`PushTransform`/`PopTransform`, `PushBlur`/`PopBlur` paint commands). Layout computes `Fragment::matrix` from `transform` (rotate/scale/skew/matrix/translate lists), the individual `rotate`/`scale`/`translate` properties and `transform-origin`; the layout box itself stays untransformed, as in CSS. Raster draws the group twice (over black and over white) to recover premultiplied colour and coverage, then samples it bilinearly through the matrix, or blurs it with a Gaussian. Limits: the group is a full-frame layer (cost grows with the number of transformed groups); hit-testing and the AI representation still use untransformed boxes; content a transform brings from outside the raster is not drawn; the viewport cull judges a transformed subtree by its untransformed bounds; 3D transforms/`perspective` are the identity; `filter` functions other than `blur` and `backdrop-filter` are not applied.
- Not done: `mask-size`/`mask-position`/`mask-repeat` on gradient masks (they cover the border box), `mask-mode: luminance`, `repeating-conic-gradient` repeats, `backdrop-filter`.

### Sub-pixel parity (fifth round)

- **LayoutUnit.** WebKit keeps lengths as 1/64 px: a computed length is truncated (`11.2px` is `11.1875`), and measured text widths feeding a box's size are rounded up. `Style::px` now truncates to 1/64 (`layout_unit`) and `intrinsic::preferred_widths` rounds a content width up to 1/64. MDN's menu tab (74.484 in Safari) and TOC link (92.5) now match to the 1/64; this was the "1px label width" I had wrongly filed as a text-shaping difference.
- **Variable-font advances are not rounded.** rustybuzz rounds each glyph's `hmtx + HVAR` advance to whole font units; CoreText does not. `shape_run` now adds back the fraction for variable faces (`unrounded_advance_offset`), so Inter at an optical size matches Safari to the 1/64 (`Reference` is 76.5px in both).
- **`webkitSpeechRecognition`/`SpeechRecognition` and `navigator.mediaDevices`** exist, as in Safari. With no audio input, `start()` fires `start`, `error` (`not-allowed`) and `end`; `getUserMedia` rejects with `NotAllowedError`; `enumerateDevices` resolves `[]`. Google's voice-search button is therefore shown, at Safari's geometry (798,388,40,24).
- **Google home, what still differs and why.** Safari is signed in and is served different server HTML: its page carries an extra `.KEY6ib{padding:20px 96px}` rule the HTML BlueIce is served does not (form 96..1184 vs 20..1260), and shows an avatar instead of "登入". The animated glow boxes report Safari's transformed bounds. Neither is a rendering difference.
- **MDN, what still differs.** Only the harness: Safari reports an SVG's `className` as an object (printed empty), which mis-pairs the logo `<svg>` (class `logo__image`), and it reports geometry for the contents of closed `<details>`, which mis-pairs the left sidebar.

### Sixth round: more pages against Safari (2026-11)

Compared with Safari box by box at Safari's own client width (the harness reads `documentElement.clientWidth`; Safari flips between 1263 and 1280 with its scroll bar setting): **example.com 0 differences; Hacker News structurally identical** (its remaining rows are the front page re-ranked between the two fetches); MDN main content, footer and total height identical; Google differs only in signed-in server HTML.

Fixed this round (each with a test, root cause in the commit messages): system `navigator.language(s)` and `Accept-Language`; WebKit's text-field width/padding model and `monospace` = Menlo; LayoutUnit line heights and single-precision `vh`; quirks-mode line-height quirk and `form { margin-bottom: 1em }`; line-end spaces inside inline boxes; a stretched flex item takes the line's cross size even when its content is taller (bbc.com's 32px header logo).

Open, with the specific cause found (not interpretation differences, all missing or wrong features):
- **github.com** (body 8504 vs 9310): the marketing page is built on CSS container queries. `container-type: size`, `cqw`/`cqh` units inside `min(calc(100cqw - ...), calc((100cqh - ...) * 984 / 840))`, and `@container` are not implemented, so `FeatureGridVisual__image` is its natural 1476px wide instead of 374px, and `<video>` sizes (`aspect-ratio: 1600/1078; width: 100%`) are not resolved.
- **bbc.com** (body 12582 vs 12309): card images are 16:9 here and square in Safari: `<img src=grey-placeholder.png class="hide-when-no-script">` plus a lazy `srcset` image, both `width: 100%`. The ratio of the placeholder (and of images still to load) is not taken the way WebKit does.
- **en.wikipedia.org**: the closed main-menu dropdown (`vector-dropdown-content`, `vector-main-menu`) takes 71px here and 192px in Safari: a shrink-to-fit width of hidden content. Not visible, but the hidden geometry differs. The article body has not been analysed yet.
- **rust-lang.org**: the nav is 1px off to the right of the brand because `div.brand`'s flex share is 0.84px wider here (165.84 vs 165); every `li`/`ul` width matches to 1/64.
- Not implemented: `mask-size`/`mask-position`/`mask-repeat`, `mask-mode: luminance`, `backdrop-filter`, 3D transforms, `repeating-conic-gradient` repeats.

### Seventh round: images, selects, scrolling grid items (2026-11-26)

- `srcset`/`sizes` now picks a candidate by device pixel ratio (`choose_img_source`, `ImgEnv`); the natural size is scaled by the chosen density. `w` and `x` descriptors do not mix: with widths, `src` is only a fallback.
- `<select>` width is `ceil` of the widest option plus the arrow, as WebKit computes it. This (not shaping) is the 1px in rust-lang.org's language selector; re-verify live.
- A grid item that is a scroll container has an automatic minimum size of 0 (BBC's carousel row no longer widens its grid track).
- Still open, causes known: BBC carousel card images are 180x101 where Safari shows 180x180 (flex-column `height:100%` with lazy images); Wikipedia closed-dropdown widths; GitHub container queries; `mask-size/position/repeat`, `mask-mode`, `backdrop-filter`, 3D transforms.

### Eighth round: rust-lang.org matches Safari box by box (2026-11-26)

rust-lang.org now has 0 differences from Safari (175 matched elements at 1280 wide). Three causes, each found by measuring Safari on a lab page first:

- **Fonts the page declares are fetched only when the text needs them.** The page declares Fira Sans as 7 styles x 7 unicode-range subsets (49 `@font-face`s) and `FontLimits.faces` is 24, so the last-declared ExtraBold faces were dropped and `font-weight: 800` fell back to SemiBold (headings 1.4 px narrow). A face whose `unicode-range` covers no character of the document is no longer fetched (`covers_document`), as a browser would not fetch it.
- **Synthetic bold widens each glyph.** A page face without the weight asked for is drawn heavier by the engine, and Safari also advances every glyph by 1/36 em (measured 12 to 96 px: 0.0278 em, exactly proportional to size). Layout now decides `bold` for a page face the way paint does (`Style::text_bold`, from `-blueice-web-synth`), so a real bold face is not widened.
- **`<select>` width** is `ceil` of the widest option (see the seventh round), which was the rust-lang nav's 1 px.

Also fixed: a latent test race (the vertical-text test drew CJK through whichever face the process-wide system-font switch selected; it now holds the same lock as the tests that flip it).

### Ninth round: bbc.com against Safari on a saved copy (2026-11-26)

bbc.com is live news, so two loads never agree; the comparison now serves one saved copy of the HTML to both browsers (a lab page with a `<base>`), and pairs elements by tag, class and ordinal (`pair.py`). Differences against Safari went from 453 to 155. Causes found by bisecting the real markup, each with a test:

- **A grid item's `width: 100%` was measured against the whole grid** instead of its own area, so its text wrapped less than when placed and the row came out a line short (`grid::a_percentage_width_item_is_measured_against_its_own_grid_area`).
- **`align-content` and `justify-content` on a grid** (`center`, `end`, `space-between/around/evenly`) were not implemented; bbc's lead story centres its track group.
- **A page that declares more `@font-face` than the limit** (bbc: 35, rust-lang: 49) lost its last-declared faces. Faces are now fetched only for the families the page uses and the scripts its text needs, used families first, limit 48.
- Still open on bbc.com: a 3 px upward drift from y=5028 on, the logo box (40 high in Safari, 43 here) and the `h1` width (100 vs 104).

## Tenth round: aspect-ratio, block-level pictures, button width (bbc.com)

Found by comparing the saved bbc.com snapshot with Safari box by box.

- `aspect-ratio` (`<ratio>`, `auto`, `auto <ratio>`) is parsed and applied: a replaced element's CSS ratio overrides its own, and a non-replaced box gets a minimum height from its width. This was the 168.73px BBC card image height.
- A block-level picture inside an inline link no longer leaves a line gap under it (block-in-inline).
- A `button` with `display: block/flex/grid` and `width: auto` is shrink-to-fit, as in WebKit.
- A replaced element's percentage `height` resolves against its containing block's (or grid area's) definite height; intrinsic sizing uses the parent's definite height as the basis.
- Closes the Ninth round's open items: the 3px drift, the logo box and the h1 width.

`mask-size/position/repeat` were already implemented (picture masks are sized, placed and repeated by their own properties; `a_mask_image_shapes_the_background_colour` covers them), so the earlier open lists were stale on that point.

Still open: Wikipedia closed-dropdown widths (hidden geometry only, nothing visible differs), GitHub live check after container queries, `mask-mode`, `backdrop-filter`, 3D transforms.

## Eleventh round: container queries

`container-type`/`container-name`/`container`, `@container` (name, range syntax, and/or/not, nested) and `cqw/cqh/cqi/cqb/cqmin/cqmax` (also inside `calc/min/max/clamp`) are implemented. `Rule.containers` carries the conditions; `cascade_with_containers` matches against container content-box sizes that `blueice_layout::container_content_sizes` reads from the laid-out tree; the page loop recascades and relays out when they change (at most 4 extra passes). A page with any container restyles in full, never incrementally.

Not done: size containment layout effects (`container-type: size` does not yet ignore the intrinsic size or make a containing block for positioned descendants), container sizes on the script and print paths, vertical writing modes for `cqi/cqb`, cq units inside unparsed values (grid templates, gradients, transforms). github.com has not yet been compared live against Safari.

## Twelfth round: github.com sign-up row

- `width`/`inline-size: max-content | min-content | fit-content` (and `-webkit-`/`-moz-` forms) size a block by its content; they were ignored (the box filled its container).
- A text field with a percentage `width` still contributes its default width to a max-content measurement (the percentage is cyclic, so it is `auto`).
- A percentage `flex-basis` (`flex: 1` is `1 1 0%`) is `content` while the container is measured for max-content, so a `min-width: 0` item no longer collapses to nothing.
- Lab reproduction `/tmp/lab/ctas.html`: sign-up row 215px against Safari's 214px.

- `ch` is the advance of a zero in the element's own font (`Length::Ch`, `LengthContext::zero_advance`, measured by layout); it was half an em. github.com's hero `h1` (`inline-size: 16ch`) now wraps to two lines, 123px tall, as in Safari. Its width is 530px against Safari's 526px (0.28px per `ch`: not yet explained).

github.com is still not equal: the page is 8801px tall against Safari's 8473px. The eyebrow banner arrow icon is 16px against 24px, and the sign-up row is 680px wide against 737px. `ex` is still half an em.

## Thirteenth round: github.com landing page

Landed (commits eb9f0ff5e, 641f97541, 153d49164): CSS cascade layers, logical border-width/style/color longhands, `:has()`, import maps and `import.meta.url` for fetched modules, incremental restyle across shadow roots and container queries (measured `ContainerSizes`), appended-stylesheet restyle limited to the changed rules, size containment (`container-type: size` gives no intrinsic height, so container relayout converges), deterministic anonymous layer names, `BI_STARTUP_BUDGET`.

Measured on the saved github.com landing page (Safari body height 8504): restyle+relayout 23 s -> 4.4 s, script phase 90 s -> ~28 s, height 8813 -> 8371.

Update (commit c602ff03c): the `textContent` TypeError was BlueIce's own `new CSSStyleSheet().insertRule` (no owner node), found with `BLUEJS_TRACE_NULLISH=1`, which prints the function that raised a nullish-property TypeError. Also fixed: `<meta>` `name`/`content`, `flex-flow` resetting the omitted longhand, and a box's own `max-width` clamping its max-content measurement (GitHub's marquee track 2512 -> 757 px, Safari 770). Test honesty: only the grid max-width test was seen red before its fix; the stylesheet, meta and flex-flow tests were written with or after their fixes (the commit message overstates this).

With `BI_STARTUP_BUDGET=120` the scripts finish and the three hero/feature `Product__media` boxes match Safari exactly; body height is 8292 vs Safari 8504. With the default 6 s budget the page is not hydrated, so the practical blocker is script speed (landing-pages module ~16 s, restyle+relayout still seconds per pass).

Open:
- Script/hydration time: needs to be far below the 6 s budget before the default run matches Safari.
- Remaining ~212 px height gap: the Testimonials carousel (Safari group heights 497/453/410/324, ours 410/453/324; section 978 vs 946 tall) accounts for 32 px; the rest builds up below it (ColorDivider at 6171 vs 6140). Hidden nav dropdown heights also differ (hidden only).
- First DataMarquee item is 379 px wide vs Safari 391 (font width).
- First full cascade ~4 s (26,981 rules).
- Not started: `mask-mode`, `backdrop-filter`, 3D transforms, Wikipedia hidden dropdown widths (71 vs 192, hidden only), inline-size containment for intrinsic widths, BBC footer 9 px offset at equal width.
- None of these is yet recorded as a genuine browser-interpretation difference; they are unfixed gaps.

Update (commit af1d6a59e): an absolutely positioned box with `width: max-content`/`min-content` now takes its content size (capped by `max-width`), not the room its containing block leaves, as WebKit does. Found via Wikipedia's hidden main-menu dropdown (71 -> 220 px, Safari 224). The new test was written together with the fix and was not seen red.

Re-verification against Safari (viewport 1280x848, block-level elements only):
- Hacker News: 0 differences. example.com: only the `vh` difference when the viewport height does not match. rust-lang.org: one missing element (a flex `div` at (1132,6,136,77)) plus a `strong`.
- MDN: body 4276 vs 4270; sidebar heights differ (not investigated).
- Wikipedia: paragraphs match within 1 px to y~3737; `main` is 7201 vs 7557. Most of the gap is the footer navboxes: Safari shows them expanded (160 tall), we show them collapsed (36), which depends on the `mw-collapsible` script; plus a ~27 px TOC offset. Both still to investigate; neither is yet shown to be a genuine browser difference.

Wikipedia navbox detail: the footer navboxes are `table.mw-collapsible.autocollapse` (plus `mw-collapsed` subgroups). Autocollapse is applied by MediaWiki's `mediawiki.collapsible` module when a page has two or more such navboxes. Ours collapsed them; Safari's dump shows them expanded, so Safari had probably not run (or not finished) that module when it was measured. This is a script-timing difference between the two runs, not a layout one, and is unconfirmed. To settle it: re-measure Safari with a longer wait and compare the `mw-collapsed` classes.

Correction to the navbox note above: Safari re-measured with a 20 s wait still shows the navboxes expanded (152/209/119 tall, no `mw-collapsed` class), so it is not a timing difference. Our run collapses them, meaning our script execution takes a path Safari's does not (likely a feature check in `mediawiki.collapsible`/`startup` that behaves differently). Open; next step is to trace which check differs.

Navbox resolved (not a BlueIce layout bug): in the Safari harness window, `mw.loader.getState('jquery.makeCollapsible')` and `'mediawiki.page.ready'` are both still `executing` long after load (0 `.mw-made-collapsible`, 13 `.mw-collapsible`), so Safari's measurement is of a page whose collapsible module never finished; BlueIce's run finishes it and collapses the navboxes (`mw-made-collapsible mw-collapsed`), which is what a normal Wikipedia reader sees. Treat the navbox part of the Wikipedia height gap (about 330 px) as a Safari-harness artefact, not something to match. Remaining Wikipedia gap: the ~27 px TOC offset.

Wikipedia, second look (Safari 20 s vs ours): the TOC matches to 1 px (`mw-panel-toc` 361 tall in both). The Appearance panel is 31 tall in Safari and 428 in ours because Safari never built the client-preferences portlet (`.vector-appearance .vector-menu` absent, ResourceLoader modules stuck at `executing`, probably timer throttling of a background Safari window), while ours runs the module. The `main` height gap (7557 vs 7201) is therefore the navboxes (~330 px, see above) plus ~26 px unexplained. The main-menu dropdown is 188 vs 192 wide (text width, 4 px). So the earlier "~27 px TOC offset" was really this residue, not the TOC.

Recorded differences that are not yet fixed (kept as open gaps, not claimed to be browser-interpretation differences): `mask-mode`, `backdrop-filter`, 3D transforms (`perspective`, `rotateX/Y`), the BBC footer 9 px offset at equal width, MDN sidebar heights, rust-lang.org's one missing flex `div`, inline-size containment for intrinsic widths.

Adopted style sheets (this round): `adoptedStyleSheets` on a shadow root and on the document was stored but never reached the cascade, so every Lit component that ships its CSS as a constructed sheet rendered unstyled. Each adopted sheet now gets one hidden `<style data-adopted>` in its root, kept in step with `replaceSync`/`insertRule`, and `adoptedStyleSheets.push(...)` is observed. MDN's `mdn-placement-bottom` banner was 96 px tall instead of Safari's 90 (its sheet makes the container a grid and the image a block), which made the whole MDN page 6 px too tall; MDN `/docs/Web/CSS` now matches Safari's footer box for box (container 514, footer at 3846). Test honesty: `an_adopted_stylesheet_styles_the_shadow_root_and_follows_later_changes` was never seen red against the old code (a first version failed only because of a mistake in the test itself), and `getComputedStyle` in the test host does not see shadow-scoped sheets, so the test checks the generated `<style>` elements and the MDN page measurement is the end-to-end evidence. Known approximation: the generated `<style>` elements are visible in the root's `childNodes`.

Re-measured with the rebuilt harness (block-level elements only, viewport 1280x848): rust-lang.org has 0 differences (the earlier "missing element" was pairing noise). MDN's remaining sidebar-list differences are ordinal-pairing noise on classless `li`/`ol`; the real differences were only the footer offset fixed above.

Tokenizer fix (this round): `+` or `-` followed by `.` was read as the start of a number even when no digit followed, so `.a+.b` and `:not(.x+.x)` (no spaces) failed to parse and the whole rule was dropped. GitHub's `.LogoSuite--default:not(.LogoSuite+.LogoSuite) .logobar { padding-block-start: 32px }` was one such rule. The test `a_sibling_combinator_may_touch_a_class_selector_on_its_right` was seen red first (no selector was produced), then green. Effect on the saved github.com landing page (viewed through the lab copy `ghl.html`, since the live page now redirects a signed-in Safari to the dashboard): with a 90 s wait the Testimonials section matches Safari and body height is 8324 vs 8504.

GitHub hydration, measured: React hydrates in time slices through the scheduler, and every slice is followed by about 1 s of restyle+relayout, so a 4 s wait leaves 6 of 473 `div`s hydrated (Safari: 403 of 474) and `useWindowSize`-driven layout (hero media position, feature grid) stays at its server-rendered state. With a 90 s wait the hero and marquee match Safari. So the remaining default-budget gap is speed, not layout.

What still differs there: CustomerStories cards are 389 vs Safari's 420 because the second card's heading wraps to 4 lines in BlueIce and 5 in Safari ("code and" 96 px + "automates" 112 px + a space is 214 px, over the 212 px column); this is a 1-2 px font-advance difference in Mona Sans, the same family as the DataMarquee 379 vs 391. Safari's Testimonial rows are reported after their CSS transforms, ours before, so those row positions differ by measurement, not by layout.

### Custom-property resolution speed-up (2026-11-30)

`blueice_css::vars::resolve`/`resolve_one` cloned the whole custom-property table (hundreds of entries on github.com/Primer) per property. They now use an overlay and clone only when an overlay entry differs from the inherited one. Full cascade on the saved github.com landing page: ~3.9–4.1 s → 0.64–0.91 s. Behaviour is unchanged (css tests 274 pass; the 120 s-budget layout is still body 8324). This is a performance refactor, so no test was seen red. At the default 6 s budget the saved page now reaches body 8403 (Safari 8504, before this it stayed unhydrated). Still open: the remaining 100 px, the CustomerStories wrap, `mask-mode`, `backdrop-filter`, 3D transforms, the BBC footer 9 px, Wikipedia `main` ~26 px.

### Google homepage pointer activation and first frame (2026-12-31)

The default page-script worker now receives browser click events with viewport coordinates and returns whether the page canceled the native default action. Hit testing respects `pointer-events: none` and hidden boxes while visiting their children for explicit overrides. On Google's Traditional Chinese homepage, a non-interactive decorative layer had been receiving clicks over “建立圖像”.

Reviewed HTTP(S) documents publish their initial frame before page-script startup. The session still waits for startup before handling the next request. Raster transforms, blurs and masks limit their pixel loops to the effect's coverage and retain the sampling margins for bilinear filtering and blur. The Core subprocess regression checks the initial pixels and confirms that the correct link receives the trusted click through two decorative overlays, changes its text and prevents navigation.

In separate launcher runs on macOS at a 1120 × 680 CSS viewport and 2× backing density, Google's first frame took 3.7–4.3 seconds before the raster change and 1.6–2.3 seconds afterwards. A real click reached Google's action and switched the search bar to image creation mode. The test stopped at mode selection.

### Vertical page scrolling on macOS (2026-12-31)

Google's image creation examples extend beyond the viewport-height root boxes. The Core page now measures the vertical extent of overflowing layout descendants when computing the window scroll range. Clipped descendants and fixed-position boxes do not extend that range. Pointer hit testing also visits visible descendants outside their parent's bounds.

Viewport state reports the current and maximum scroll offsets for its frame. The macOS viewport uses these offsets to show and position an AppKit scroller when there is content below the fold. Thumb actions send a tab-scoped absolute scroll and wheel actions send relative offsets. The shell combines pending input while the current scroll frame is painting.

The Core fixture reproduced the zero scroll range before the change and now paints and hit-tests content below the root. The macOS tests verify that the scroller moves the painted page, follows wheel offsets and hides on a short page. In live Google runs with the image examples visible at 1120 × 534 and 1120 × 680 CSS pixels, BlueIce reached the footer at offsets of 588 and 442 CSS pixels respectively and scrolled back up. A separate regression checks that clicking an accessibility-hidden decoration still activates its scripted parent.

The AppKit scroller is explicitly enabled so its track and thumb accept mouse events. The macOS UI test drags the thumb and clicks the track, verifying that both gestures move the rendered document.

### Background loading of inserted scripts (2026-12-31)

With asynchronous page scripts enabled, the Core fetches scripts inserted by JavaScript on a background thread and dispatches each completed download to the page's script worker. The queue preserves request order, URL review on every fetch hop and the existing limit on nested insertion rounds. A replacement document discards its predecessor's queued scripts and pending download response.

A regression holds a script response while the original page stays available, then releases the response and checks the script's rendered output. In separate 1120 × 680 CSS pixel launcher runs on the Traditional Chinese About Google site, the “產品” page answered a representation request about 3.6–4.0 seconds after the click, compared with 10.3–16.3 seconds in the baseline run. “公司資訊” answered in about 2.7 seconds in the updated run.

A separate macOS mouse test completed the three header navigations. The first “產品” navigation took 12.1 seconds in that run. The following “公司資訊” and “產品” navigations each took 4.9 seconds.

### Google Store and Google Blog rendering (2026-12-31)

The browser decodes gzip responses before handing HTML, scripts and other browser resources to their consumers and applies size limits to the decoded body. The download path keeps the encoded response stream. Script requests can overlap stylesheet, image and font requests after the document clears review.

The HTML parser keeps list items inside their special-element boundaries on start tags. Image discovery gives element images and video posters precedence over stylesheet fallbacks. Together these changes keep the Google Store menus out of the main document flow and display the video cover image.

Grid tracks resolve CSS math against their available axis size. The Blog's carousel uses these calculated widths. Paint preserves tree order among same-level positioned descendants through ordinary wrappers, so the background generated by the fixed Blog header paints behind its navigation links.

The script worker requests reviewed downloads for stylesheets inserted into the document. BlueIce applies the stylesheet with the document's existing cascade order before firing its `load` event. Inserted resources can download concurrently and their completion turns retain request order. The Blog's component loader waits for both its JavaScript and CSS chunks. In separate live runs the featured “Read more” link appeared after 14.5 seconds with sequential downloads and 7.3 seconds with concurrent downloads. A click after scrolling opened the linked article in both runs.

In separate 1120 × 680 CSS pixel launcher runs at 2× backing density, the first frames arrived 1.5 seconds after clicking “關於 Google”, 3.1 seconds after clicking “Google 商店”, and 3.9 seconds after opening the Blog directly. The Store still took 6.4 seconds to serve its first representation after the click. Its hero displays a static poster. Some header icons and text wrapping still differ from Chromium.

### Native input on the Google homepage (2026-12-31)

Reviewed navigation can start page scripts in the background after publishing its first frame. The Core can answer Tab and paint the focused control during startup. Document edits and script click listeners still observe the startup result in order. When a pointer activation waits for a busy script worker, the viewport can draw its focus indicator before the listener runs. The indicator leaves the committed focus and the click's default action under their existing rules.

The rasterizer keeps one document bitmap per rendering thread and redraws transient overlays on a copy when the document paint commands and viewport transform match. Effect layers skip untouched blocks when reconstructing alpha. Local regressions verify that the indicator appears during startup, a canceled click still preserves its original focus, and an updated overlay clears its previous pixels after scrolling or document changes.

At 1120 × 680 CSS pixels with 2× backing density, Google homepage Tab replies fell from roughly 700 ms per key to 9–14 ms once the document pixels could be reused. The first input state was available about 80 ms after the initial frame in the updated run, compared with 2.6 seconds in the baseline. The “建立圖像” click published its focus preview within 10 ms. Its script-driven mode change took about 1.5 seconds on a settled page and 5.6 seconds after a click just after navigation.

### Script collection during browser interaction (2026-12-31)

The browser's long-lived standalone JavaScript realms use the existing heap thresholds to trigger collection. The VM clears each root frame and runs job checkpoints as before. Realms with shared scheduling or cross-realm references continue to collect at root boundaries. Common allocations and `Map` and `Set` insertions prepare the VM's root trace when the heap requests collection.

The click regression checks that a page handler can cancel the default action and update the document from a microtask without triggering a full collection. Heap tests verify collection under allocation pressure and check that the live objects written to a `Map` and a `Set` survive.

In live launcher runs at the same viewport, the Google search bar showed its selected image creation control 4.0 seconds after clicking immediately after the first frame and 0.86 seconds after clicking on a page that had settled for eight seconds. Tab advanced focus in 10–13 ms per key. The cold run still spent about 1.5 seconds completing the activation and another 2.5 seconds reaching the selected mode.

### Native link navigation feedback and first paint (2026-12-31)

macOS shows activity while the Core dispatches a native link click. The Core announces navigation after the page's handlers allow the default action. For these navigations with asynchronous page scripts, the reviewed HTML and styles can paint while the image, font, and script downloads finish. The destination owns those downloads and applies their results before its script startup.

A local slow-image test verifies that the destination paints before the server releases its image and that a later frame paints the image. The corresponding macOS test holds the page response and checks that clicking its source link shows loading activity first.

In live runs at 1120 × 680 CSS pixels with 2× backing density, clicking just after the Google homepage became visible brought up the first “關於 Google” frame in 2.0 seconds, compared with 2.6 seconds before the change. The “Google 商店” first frame took 2.5 seconds, compared with 3.5 seconds. The homepage's initial script work still delayed these link activations by about 1.4 seconds. The Store's main image arrived after its first frame.

### Input during initial resource loading (2026-12-31)

Asynchronous navigation paints reviewed HTML and styles, publishes decoded images in document order as they become available, and starts scripts once their source is ready. The document fires `DOMContentLoaded` after startup and fires `load` once the initial assets have finished. A local HTTP regression holds one image while checking that another image paints, a button handles a click at `interactive`, and the document later reaches `load`.

The macOS viewport keeps a press and release on a painted document while waiting for its geometry, representation, and input state. A tab switch, replacement document, or change to the AppKit view bounds invalidates the gesture. A plain link click can activate on release without sending a text-selection edit first. If the core's viewport size changes while the AppKit view stays the same, the click uses the latest geometry after verifying that the same link is still under the pointer. Native regressions use a real core connection to check that one click reaches the destination during the first-frame gap or a core viewport adjustment.

Repeated script layout reads consume the changes since the preceding query and retain a separate journal for the page's next update. They reuse their stylesheet signature and layout when the changes permit it. A regression changes a class, reads the layout, removes the class, and verifies both the restored measurements and the original mutation journal. On the public Chunghwa Telecom homepage, the measured inline script fell from about 9.5 seconds to 2.1 seconds in separate launcher runs.

In two macOS runs with physical mouse events, the Google homepage links reached About and Store within 2.7 seconds of release. The About page's Products and Company links reached their destination content within 2.6 seconds. Rust, HiNet WebMail, and the Chunghwa Telecom company page also exposed their destination content in both runs.

Google Blog still has a startup delay. The main article card painted in about 1.5 seconds, when its `uni-cta` was exposed as a generic element and the core's pointer hit could not resolve a link. The first-frame click failed in two macOS runs. The link became available between 6.1 and 6.9 seconds after navigation and then opened the article in about 3 seconds from mouse release.

### Resource startup and disclosure menus (2026-12-31)

Module discovery uses module scripts, module preload links, and Astro island component and renderer URLs. Google Blog's video, poster, and article URL attributes previously added unrelated downloads to script startup. Dynamically inserted scripts run as their responses arrive and keep insertion order when their `.async` property is set to `false`. When a finished script and downloaded stylesheet are ready together, the Core applies their changes in one layout before dispatching the stylesheet's `load` event.

Closed `<details>` elements lay out only their first direct `<summary>`. That summary can be focused and activated with a pointer, Enter, or Space. The `open` property reflects the HTML attribute, and changes report their old and new states through a `toggle` event. Cloudflare's language panel previously appeared while closed because its author CSS gave the panel a flex layout. The site also chooses a header layout by reading CSS calculations and remeasuring after changing its attributes. The CSS selector parser now keeps the descendant combinator before an attribute selector. Script measurements use the updated spacing and geometry, including inline SVG dimensions inferred from the `viewBox`.

Large Gaussian filters limit their work to the source and destination regions that affect the clipped output. An expensive unchanged blur layer can be reused when a menu changes and is composited over the current backdrop. Tests check the pixels inside the clip and reuse across different backdrop colors.

Three macOS mouse runs at 1120 × 680 CSS pixels verified that the Cloudflare language panel starts closed and responds on the first click. The control appeared in 5.2–8.1 seconds, the panel opened in 2.7–3.2 seconds, and selecting Traditional Chinese reached `/zh-tw/` in 2.2–5.1 seconds. The clean desktop run also exercised closing and reopening the panel each time.
