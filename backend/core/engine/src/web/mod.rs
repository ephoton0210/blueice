// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Page scripts: ordinary web JavaScript run against the page's own DOM.
//!
//! One [`WebHost`] owns one BlueJS realm for one document. The realm gets a
//! single native function (`__bi`, see [`dom_bridge`]) and the JavaScript
//! layer in `bootstrap.js`, which builds the DOM, events, `window`, `location`,
//! `history`, storage and the rest of the platform on top of it. Nothing runs
//! unless the embedder constructs a host and hands it scripts: the default
//! session does not.
//!
//! The VM is memory-, fuel- and string-bounded by BlueJS itself and runs on the
//! thread that calls it, so a script that loops or allocates degrades its own
//! document and nothing else. Network access is not part of this module: a
//! request a script makes is recorded for the embedder, which reviews it.

pub(crate) mod canvas2d;
pub(crate) mod canvas_path;
pub(crate) mod dom_bridge;
pub(crate) mod gl_bridge;
pub(crate) mod net;
#[cfg(unix)]
pub mod process_child;
pub(crate) mod turn;
#[cfg(unix)]
pub(crate) mod wire;
pub(crate) mod worker;

use blueice_bluejs::{
    compile, compile_module, parse, parse_module, Bytecode, HostFunctionError, HostValue, Value,
    Vm, VmConfig,
};
use blueice_dom::NodeId;
use dom_bridge::{DomState, Reply};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DocumentResourceRequest<Id = NodeId> {
    pub node: Id,
    pub url: String,
    pub ordered: bool,
}

#[cfg(unix)]
impl<Id> DocumentResourceRequest<Id> {
    fn map_node<T>(self, f: impl FnOnce(Id) -> T) -> DocumentResourceRequest<T> {
        DocumentResourceRequest {
            node: f(self.node),
            url: self.url,
            ordered: self.ordered,
        }
    }
}

/// Per-execution fuel for page code: a bundle's top level can run for a while.
/// The longest single string a page script may build (a base64 file body).
const MAX_STRING_BYTES: usize = 48 * 1024 * 1024;

const INSTRUCTION_BUDGET: u64 = 400_000_000;
/// How long one timer callback may run before it is stopped and cancelled. The
/// instruction budget above is no bound on time: it is minutes of work in a
/// slow build, and the core answers a person and an AI on the same thread. A
/// real page's longest callback (Yahoo's React render) measures about 7 s here,
/// so this is a guard against a loop that never ends, not a responsiveness
/// target; it comes down as the engine gets faster. Until page scripts run in a
/// separate process, the core is unresponsive for as long as a callback runs.
const CALLBACK_WALL_LIMIT: std::time::Duration = std::time::Duration::from_secs(20);
/// How long one pass over the due timers may keep starting callbacks; what is
/// still due waits for the next pass so input is answered in between.
const TICK_SLICE: std::time::Duration = std::time::Duration::from_millis(30);
/// Heap a document's script may hold.
const MAX_HEAP_BYTES: usize = 384 * 1024 * 1024;

/// Young objects before a minor collection, and the managed bytes at which the first major
/// one runs. The engine's own defaults (256 objects, 256 KiB) suit tests that want to
/// collect constantly; a page that builds React and three.js spends a fifth of its start-up
/// in collections at those sizes, and nothing is gained by collecting that often (measured
/// on a large page: 9.6 s to start scripts at the defaults, 7.7 s from 4096 objects up).
const NURSERY_OBJECTS: usize = 16_384;
const MAJOR_THRESHOLD_BYTES: usize = 16 * 1024 * 1024;
/// Console lines kept for diagnostics.
const MAX_CONSOLE_LINES: usize = 500;

const BOOTSTRAP: &str = include_str!("bootstrap.js");

pub(crate) struct WebHost {
    vm: Vm,
    state: Rc<RefCell<DomState>>,
    started: Instant,
    console: Vec<String>,
    /// Every line ever noted, including those the record has since dropped.
    console_total: usize,
    /// Every module of the page, compiled; passed whole to each module run so
    /// that all of them share one registry and one set of instances.
    modules: HashMap<String, Bytecode>,
}

// SAFETY: a `WebHost` owns its whole realm. Every `Rc` in it -- the VM's own
// bookkeeping and the DOM state shared with the VM's host function -- is reachable
// only through the `WebHost` (the host function is stored inside the VM, and
// nothing else holds a clone), so moving the host to another thread moves all
// of those references together; it is never used from two threads at once.
unsafe impl Send for WebHost {}

fn reply_to_host(reply: Reply) -> HostValue {
    match reply {
        Reply::Undefined => HostValue::Undefined,
        Reply::Null => HostValue::Null,
        Reply::Bool(b) => HostValue::Bool(b),
        Reply::Number(n) => HostValue::Number(n),
        Reply::Text(s) => HostValue::String(s.into()),
    }
}

fn host_to_reply(value: &HostValue) -> Reply {
    match value {
        HostValue::Undefined => Reply::Undefined,
        HostValue::Null => Reply::Null,
        HostValue::Bool(b) => Reply::Bool(*b),
        HostValue::Number(n) => Reply::Number(*n),
        HostValue::String(s) => Reply::Text(String::from_utf16_lossy(s.as_code_units())),
    }
}

impl WebHost {
    /// A realm for the document in `state`, with the platform installed.
    pub fn new(state: DomState) -> Result<Self, String> {
        Self::new_with_timer_clock(state, |started| {
            move || started.elapsed().as_millis() as u64
        })
    }

    fn new_with_timer_clock<C: Fn() -> u64 + 'static>(
        state: DomState,
        timer_clock: impl FnOnce(Instant) -> C,
    ) -> Result<Self, String> {
        let defaults = VmConfig::default();
        let config = VmConfig {
            instruction_budget: INSTRUCTION_BUDGET,
            // Response bodies and picture data cross into the realm as base64 text, so a
            // script's one string may be a large file; the heap budget still bounds the total.
            max_string_bytes: MAX_STRING_BYTES,
            heap: blueice_bluejs::HeapConfig {
                max_heap_bytes: MAX_HEAP_BYTES,
                nursery_capacity: NURSERY_OBJECTS,
                major_threshold_bytes: MAJOR_THRESHOLD_BYTES,
            },
            ..defaults
        };
        let mut vm = Vm::new(config).map_err(|e| format!("{e:?}"))?;
        vm.use_pressure_based_root_collection();
        // `BI_SCRIPT_LIMIT_MS` overrides the callback limit while measuring how
        // long a real page's callbacks need.
        let callback_limit = std::env::var("BI_SCRIPT_LIMIT_MS")
            .ok()
            .and_then(|ms| ms.parse().ok())
            .map_or(CALLBACK_WALL_LIMIT, std::time::Duration::from_millis);
        vm.set_script_time_limits(Some(callback_limit), Some(TICK_SLICE));
        if std::env::var("BI_DIAG").is_ok() {
            vm.set_slow_callback_report(Some(std::time::Duration::from_millis(80)));
        }
        let started = Instant::now();
        let state = Rc::new(RefCell::new(state));
        vm.install_web_file_api().map_err(|e| e.to_string())?;
        vm.install_host_timer_functions_with_clock(timer_clock(started))
            .map_err(|e| e.to_string())?;
        vm.install_host_console().map_err(|e| e.to_string())?;
        let _ = vm.install_host_error_reporting();
        let bridge_state = Rc::clone(&state);
        vm.install_host_function("__bi", 1, move |args: &[HostValue]| {
            let Some(HostValue::String(op)) = args.first() else {
                return Err(HostFunctionError::new("a DOM primitive needs a name"));
            };
            let op = String::from_utf16_lossy(op.as_code_units());
            let replies: Vec<Reply> = args[1..].iter().map(host_to_reply).collect();
            bridge_state
                .borrow_mut()
                .call(&op, &replies)
                .map(reply_to_host)
                .map_err(HostFunctionError::new)
        })
        .map_err(|e| e.to_string())?;
        let mut host = WebHost {
            vm,
            state,
            started,
            console: Vec::new(),
            console_total: 0,
            modules: HashMap::new(),
        };
        host.run("blueice:bootstrap", BOOTSTRAP)
            .map_err(|e| format!("bootstrap failed: {e}"))?;
        Ok(host)
    }

    /// Milliseconds on the realm's clock.
    pub fn now_ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }

    /// Runs `source` as a classic script. A script that fails to parse or
    /// throws ends only itself; the reason is returned (and kept in the
    /// console).
    pub fn run(&mut self, name: &str, source: &str) -> Result<(), String> {
        self.run_value(name, source).map(|_| ())
    }

    fn run_value(&mut self, name: &str, source: &str) -> Result<Value, String> {
        let program = parse(source).map_err(|e| format!("{name}: {e:?}"))?;
        let code = compile(&program).map_err(|e| format!("{name}: {e:?}"))?;
        let result = self.vm.execute_script(&code);
        let _ = self.vm.run_host_microtask_checkpoint();
        self.collect_console();
        result.map_err(|e| {
            let message = format!("{name}: {e}");
            self.note(&message);
            message
        })
    }

    /// Makes `sources` (module key -> text) available to `import()`, with
    /// relative specifiers of classic scripts resolved against `referrer`.
    ///
    /// Every module is compiled up front: a dynamic import links the module
    /// it names against the registry the realm holds, so what that module
    /// itself imports has to be there already. A module that does not parse or
    /// compile is left out (importing it then fails, like an unfetched one).
    pub fn set_module_sources(&mut self, referrer: &str, sources: HashMap<String, String>) {
        let compiled: HashMap<String, Bytecode> = sources
            .iter()
            .filter_map(|(key, text)| {
                let module = parse_module(text).ok()?;
                Some((key.clone(), compile_module(&module).ok()?))
            })
            .collect();
        self.vm
            .set_module_loader_context(referrer, compiled.clone());
        self.vm.set_dynamic_module_sources(sources);
        self.modules = compiled;
    }

    /// Runs `source` as the module `key`, linking its static imports from
    /// `sources`. A module that cannot be parsed or linked ends only itself.
    pub fn run_module(
        &mut self,
        key: &str,
        source: &str,
        sources: &HashMap<String, String>,
    ) -> Result<(), String> {
        // The entry (an inline module, say) joins the page's modules, and so
        // does anything it imports that was not compiled with them.
        let mut added: Vec<String> = Vec::new();
        let mut stack = vec![(key.to_string(), source.to_string())];
        while let Some((name, text)) = stack.pop() {
            if self.modules.contains_key(&name) && name != key {
                continue;
            }
            let module = parse_module(&text).map_err(|e| format!("{name}: {e:?}"))?;
            for request in &module.requests {
                let target = crate::scripts_fetch::resolve_key(&name, &request.specifier);
                if !self.modules.contains_key(&target) {
                    if let Some(dependency) = sources.get(&target) {
                        stack.push((target, dependency.clone()));
                    }
                }
            }
            let code = compile_module(&module).map_err(|e| format!("{name}: {e:?}"))?;
            added.push(name.clone());
            self.modules.insert(name, code);
        }
        let result = self.vm.execute_module_graph(key, &self.modules);
        if result.is_err() {
            // One module that cannot link must not keep the next from running.
            for name in &added {
                self.modules.remove(name);
            }
        }
        let _ = self.vm.run_host_microtask_checkpoint();
        self.collect_console();
        result.map(|_| ()).map_err(|e| {
            let message = format!("{key}: {e}");
            self.note(&message);
            message
        })
    }

    /// Runs every timer that is due and the microtasks they queue.
    pub fn tick(&mut self) -> usize {
        self.tick_at(self.now_ms())
    }

    fn tick_at(&mut self, now: u64) -> usize {
        let turn_started = Instant::now();
        let ran = self
            .vm
            .run_due_host_timers(now)
            .map_or(0, |run| run.tasks_run as usize);
        if turn_started.elapsed() > std::time::Duration::from_millis(100)
            && std::env::var("BI_DIAG").is_ok()
        {
            eprintln!(
                "DIAG timer turn: {ran} callbacks took {:?}",
                turn_started.elapsed()
            );
        }
        for report in self.vm.take_script_time_reports() {
            // One console line is cut short, so each part gets its own.
            let label = if report.starts_with("slow timer callback") {
                ""
            } else {
                "page script stopped: "
            };
            for part in report.split("; it was in: ") {
                self.note(&format!("{label}{part}"));
            }
        }
        self.collect_console();
        ran
    }

    /// Replaces the wall-clock limits on timer callbacks (see the constants
    /// above for the defaults); a test wants far shorter ones.
    #[cfg(test)]
    fn set_time_limits(&mut self, callback_ms: u64, slice_ms: u64) {
        self.vm.set_script_time_limits(
            Some(std::time::Duration::from_millis(callback_ms)),
            Some(std::time::Duration::from_millis(slice_ms)),
        );
    }

    /// When the next timer is due, on the realm's clock.
    pub fn next_timer_due(&self) -> Option<u64> {
        self.vm.next_host_timer_due()
    }

    /// Adds a diagnostic line to the realm's console record.
    pub fn note_line(&mut self, line: &str) {
        self.note(line);
    }

    pub fn console(&self) -> &[String] {
        &self.console
    }

    pub fn with_state<R>(&self, f: impl FnOnce(&mut DomState) -> R) -> R {
        f(&mut self.state.borrow_mut())
    }

    fn collect_console(&mut self) {
        if let Ok(batch) = self.vm.drain_host_console() {
            for record in batch.records {
                // Where the script said it, when BlueJS knows: a page's errors are only
                // actionable with a file and line.
                let at = record
                    .source
                    .as_ref()
                    .filter(|source| !source.filename.is_empty())
                    .map_or(String::new(), |source| {
                        format!(" ({}:{}:{})", source.filename, source.line, source.column)
                    });
                self.note(&format!("[{}] {}{at}", record.method, record.message));
            }
        }
    }

    fn note(&mut self, line: &str) {
        if self.console.len() >= MAX_CONSOLE_LINES {
            self.console.remove(0);
        }
        self.console.push(line.to_string());
        self.console_total += 1;
    }

    /// The lines the console has gained since `already` lines had been taken (a count
    /// that only grows, so it stays right after the record has dropped its oldest
    /// lines), and the new count. When more arrived than the record keeps, the oldest
    /// of them are gone and the rest are returned.
    pub fn console_since(&self, already: usize) -> (Vec<String>, usize) {
        let new = self
            .console_total
            .saturating_sub(already)
            .min(self.console.len());
        (
            self.console[self.console.len() - new..].to_vec(),
            self.console_total,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    };

    fn state(html: &str) -> DomState {
        DomState::new(
            blueice_html::parse(html),
            "https://example.com/dir/page?q=1#top",
            (1280.0, 720.0),
        )
    }

    fn host(html: &str) -> WebHost {
        WebHost::new(state(html)).unwrap()
    }

    fn animation_host() -> (WebHost, Arc<AtomicU64>) {
        let clock = Arc::new(AtomicU64::new(0));
        let timer_clock = Arc::clone(&clock);
        let mut host = WebHost::new_with_timer_clock(state("<div id=d></div>"), |_| {
            move || timer_clock.load(Ordering::Relaxed)
        })
        .unwrap();
        // The animation timeline reads Date.now(), while host timer deadlines
        // use the injected timer clock. Advance both by the same milliseconds.
        host.run(
            "test clock",
            "const testEpoch = Date.now(); globalThis.testTimeMs = 0;
             Date.now = () => testEpoch + globalThis.testTimeMs;",
        )
        .unwrap();
        (host, clock)
    }

    fn advance_animation_clock(host: &mut WebHost, clock: &AtomicU64, now: u64) {
        clock.store(now, Ordering::Relaxed);
        host.run(
            "advance test clock",
            &format!("globalThis.testTimeMs = {now};"),
        )
        .unwrap();
        host.tick_at(now);
    }

    /// Runs `script` and returns what `console.log` printed last.
    fn log(host: &mut WebHost, script: &str) -> String {
        host.console.clear();
        host.run("test", script).unwrap_or_else(|e| panic!("{e}"));
        host.console().last().cloned().unwrap_or_default()
    }

    #[test]
    fn the_platform_installs_and_a_script_reads_the_document() {
        let mut h = host("<title>Hi</title><p id=a class='x y'>text</p>");
        assert_eq!(
            log(&mut h, "console.log(document.getElementById('a').className, document.title, typeof window.location)"),
            "[log] x y Hi object"
        );
    }

    #[test]
    fn a_click_and_its_microtasks_do_not_force_full_heap_collections() {
        let mut h = host("<button id=action>Run</button>");
        h.run(
            "page",
            "const button = document.getElementById('action');
             button.onclick = event => {
                 event.preventDefault();
                 Promise.resolve().then(() => button.textContent = 'Done');
             };",
        )
        .unwrap();
        let node = h.with_state(|state| state.call("byId", &[Reply::Text("action".into())]));
        let Ok(Reply::Number(node)) = node else {
            panic!("expected the button ID, got {node:?}");
        };
        let before = h.vm.heap().stats().major_collections;
        assert!(super::turn::run_turn(
            &mut h,
            super::turn::Turn::Click {
                node: node as u64,
                x: 20.0,
                y: 10.0,
                detail: 1,
            },
        ));
        h.with_state(|state| {
            assert_eq!(
                state.call("innerHTML", &[Reply::Number(node)]).unwrap(),
                Reply::Text("Done".into()),
            );
        });
        assert_eq!(h.vm.heap().stats().major_collections, before);
    }

    #[test]
    fn consecutive_layout_reads_observe_a_style_change_and_its_reversal() {
        let mut h =
            host("<style>#box{width:24px} #box.wide{width:73px}</style><div id=box>box</div>");
        h.with_state(|state| {
            state.doc.take_changes();
            state.set_linked_sheets(&[]);
            state.begin_turn();
        });
        assert_eq!(
            log(
                &mut h,
                "const box = document.getElementById('box'); box.className = 'wide';
                const first = getComputedStyle(box).width; box.removeAttribute('class');
                console.log(first, getComputedStyle(box).width, box.offsetWidth);"
            ),
            "[log] 73px 24px 24"
        );
        h.with_state(|state| {
            state.restore_document_changes();
            let changes = state.doc.take_changes();
            let before = changes.touched.values().find(|before| {
                matches!(before,
                    blueice_dom::Before::Element { attributes, .. }
                        if attributes.iter().any(|(name, value)| name == "id" && value == "box")
                )
            });
            assert!(
                matches!(before, Some(blueice_dom::Before::Element { attributes, .. })
                if attributes.iter().all(|(name, _)| name != "class"))
            );
        });
    }

    #[test]
    fn scripts_build_the_dom_and_the_host_sees_it() {
        let mut h = host("<div id=root></div>");
        h.run(
            "build",
            "const r = document.getElementById('root');
             const ul = document.createElement('ul');
             for (const t of ['a','b']) { const li = document.createElement('li'); li.textContent = t; li.classList.add('item'); ul.appendChild(li); }
             r.appendChild(ul);
             r.setAttribute('data-n', '2');",
        )
        .unwrap();
        h.with_state(|s| {
            assert!(s.dirty);
            let root = s.call("byId", &[Reply::Text("root".into())]).unwrap();
            assert_eq!(
                s.call("innerHTML", &[root]).unwrap(),
                Reply::Text("<ul><li class=\"item\">a</li><li class=\"item\">b</li></ul>".into())
            );
        });
    }

    #[test]
    fn a_style_elements_sheet_lists_its_rules_and_takes_new_ones() {
        // Modernizr's `fontface` test reads `sheet.cssRules[0].cssText` of a style it just made.
        let mut h = host("<style id=s>@font-face {font-family:\"f\";src:url(\"https://\")} p { color: red }</style><p>x</p>");
        assert_eq!(
            log(&mut h, "const s = document.getElementById('s').sheet; console.log(s.cssRules.length, s.cssRules[0].cssText.indexOf('@font-face'), /src/i.test(s.cssRules[0].cssText), s.cssRules[1].selectorText, document.styleSheets.length)"),
            "[log] 2 0 true p 1"
        );
        assert_eq!(
            log(&mut h, "const t = document.getElementById('s').sheet; t.insertRule('b { margin: 0 }', 0); t.deleteRule(1); console.log(t.cssRules.length, t.cssRules[0].selectorText, t.cssRules[1].selectorText)"),
            "[log] 2 b p"
        );
    }

    #[test]
    fn a_meta_element_reflects_its_name_and_content() {
        // GitHub destructures `{ name, content }` from every `meta[name^="ha-"]`.
        let mut h = host("<head><meta name=ha-a content=1 http-equiv=refresh></head><p>x</p>");
        assert_eq!(
            log(&mut h, "const { name, content, httpEquiv } = document.querySelector('meta'); console.log(name, content, httpEquiv)"),
            "[log] ha-a 1 refresh"
        );
    }

    #[test]
    fn a_constructed_stylesheet_keeps_its_own_rules() {
        // GitHub probes selector support with `new CSSStyleSheet().insertRule(sel + "{}")`.
        let mut h = host("<p>x</p>");
        assert_eq!(
            log(&mut h, "const s = new CSSStyleSheet(); s.insertRule('a{}', 0); s.insertRule('b{}', 1); s.deleteRule(0); s.replaceSync('i{} u{}'); console.log(s.cssRules.length, s.cssRules[0].selectorText, s.ownerNode)"),
            "[log] 2 i null"
        );
    }

    #[test]
    fn google_sanitizes_a_style_string_through_a_scratch_documents_stylesheet() {
        // Closure's SafeStyle: insert the rule into a style in a new document and use the
        // sheet's own `cssText` if the rule is a CSSStyleRule.
        let mut h = host("<p>x</p>");
        assert_eq!(
            log(&mut h, "const d = document.implementation.createHTMLDocument(''); const st = d.createElement('style'); d.head.appendChild(st); const sh = st.sheet; sh.insertRule('a{color:red;margin:0}', 0); const r = sh.cssRules[0]; console.log(sh.cssRules.length, r instanceof CSSStyleRule, r.cssText, r.selectorText, r.style.getPropertyValue('color'), CSSRule.STYLE_RULE === r.type)"),
            "[log] 1 true a { color: red; margin: 0; } a red true"
        );
    }

    #[test]
    fn an_element_a_script_just_made_has_a_box_for_modernizrs_generated_content_test() {
        // Modernizr 2.6.2 adds `#m { font: 0/0 a } #m:after { content: ":)"; font: 3px/1 a }` and
        // an element, and takes `offsetHeight >= 3` to mean generated content works.
        let mut h = host("<p>x</p>");
        h.with_state(|s| s.set_linked_sheets(&[]));
        assert_eq!(
            log(&mut h, "const m = document.createElement('div'); m.id = 'm'; m.innerHTML += '&shy;<style>#m{font:0/0 a}#m:after{content:\":)\";visibility:hidden;font:3px/1 a}</style>'; document.body.appendChild(m); console.log(m.offsetHeight)"),
            "[log] 3"
        );
    }

    #[test]
    fn a_script_attaches_a_shadow_tree_and_the_host_draws_it_with_its_children_slotted() {
        // Lit's `mdn-dropdown`: `<slot name=button></slot><slot name=dropdown hidden></slot>`.
        let mut h = host(
            "<my-dd id=h><button slot=button>b</button><div slot=dropdown id=d>menu</div></my-dd>",
        );
        assert_eq!(
            log(&mut h, "const host = document.getElementById('h'); const root = host.attachShadow({mode: 'open'}); root.innerHTML = '<slot name=button></slot><slot name=dropdown hidden></slot>'; const slots = root.querySelectorAll('slot'); console.log(root instanceof ShadowRoot, root.host === host, host.shadowRoot === root, slots.length, slots[0].assignedElements().length, slots[1].assignedNodes()[0].id, document.getElementById('d').assignedSlot === slots[1], document.querySelectorAll('slot').length)"),
            "[log] true true true 2 1 d true 0"
        );
        h.with_state(|s| {
            let host = s.call("byId", &[Reply::Text("h".into())]).unwrap();
            let Reply::Number(host) = host else { panic!() };
            let host = blueice_dom::NodeId::from_u64(host as u64);
            let root = s.doc.shadow_root(host).expect("a shadow root");
            assert_eq!(
                s.doc.composed_children(host),
                s.doc.children(root).collect::<Vec<_>>()
            );
        });
    }

    #[test]
    fn an_adopted_stylesheet_styles_the_shadow_root_and_follows_later_changes() {
        // Lit components (MDN's ad placements, GitHub's) ship their CSS as constructed sheets.
        // `getComputedStyle` here does not see shadow-scoped sheets, so look at what the
        // cascade is given: one `<style>` per adopted sheet, kept in step with its sheet.
        let mut h = host("<div id=h></div>");
        assert_eq!(
            log(&mut h, "const root = document.getElementById('h').attachShadow({mode: 'open'}); root.innerHTML = '<p id=in>x</p>'; const sheet = new CSSStyleSheet(); sheet.replaceSync('p { display: flex }'); root.adoptedStyleSheets = [sheet]; const texts = () => Array.from(root.querySelectorAll('style')).map((e) => e.textContent).join('|'); const first = texts(); sheet.replaceSync('p { display: grid }'); const second = texts(); const other = new CSSStyleSheet(); other.replaceSync('p { color: red }'); root.adoptedStyleSheets.push(other); const third = texts(); const count = root.adoptedStyleSheets.length; root.adoptedStyleSheets = []; console.log([first, second, third, count, texts() === ''].join(' ; '))"),
            "[log] p { display: flex } ; p { display: grid } ; p { display: grid }|p { color: red } ; 2 ; true"
        );
    }

    #[test]
    fn a_declarative_shadow_root_is_the_hosts_shadow_root_to_scripts() {
        let mut h = host("<my-el id=h><template shadowrootmode=open><p id=in>x</p><slot></slot></template><b>l</b></my-el>");
        assert_eq!(
            log(&mut h, "const host = document.getElementById('h'); const r = host.shadowRoot; let threw = false; try { host.attachShadow({mode: 'open'}) } catch (e) { threw = e.name } console.log(r instanceof ShadowRoot, r.host === host, r.querySelector('#in').tagName, r.querySelectorAll('slot').length, host.shadowRoot === r, threw, document.querySelectorAll('template').length)"),
            "[log] true true P 1 true NotSupportedError 0"
        );
    }

    #[test]
    fn a_tree_walker_visits_what_it_is_asked_to_show_in_document_order() {
        let mut h = host("<div id=r><p>a<!--c--><b>b</b></p><i>i</i></div>");
        assert_eq!(
            log(&mut h, "const r = document.getElementById('r'); const names = (mask, filter) => { const w = document.createTreeWalker(r, mask, filter); const out = []; let n; while ((n = w.nextNode())) out.push(n.nodeName); return out.join(','); }; const w = document.createTreeWalker(r, 1); const it = document.createNodeIterator(r, NodeFilter.SHOW_TEXT); const t = []; let x; while ((x = it.nextNode())) t.push(x.data); console.log([NodeFilter.SHOW_ELEMENT, NodeFilter.SHOW_TEXT, names(NodeFilter.SHOW_ELEMENT), names(NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_COMMENT | NodeFilter.SHOW_TEXT), names(NodeFilter.SHOW_ELEMENT, { acceptNode: (n) => n.nodeName === 'P' ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT }), names(NodeFilter.SHOW_ELEMENT, (n) => n.nodeName === 'P' ? NodeFilter.FILTER_SKIP : NodeFilter.FILTER_ACCEPT), w.root === r, w.currentNode === r, w.firstChild().nodeName, w.nextSibling().nodeName, w.previousSibling().nodeName, w.parentNode() === r, t.join('|')].join(' ; '))"),
            "[log] 1 ; 4 ; P,B,I ; P,#text,B,#text,I,#text ; I ; B,I ; true ; true ; P ; I ; P ; true ; a|b|i"
        );
    }

    #[test]
    fn selectors_and_element_lists_never_include_a_comment_node() {
        // The `*` walk that loads a page's custom elements calls `tagName.toLowerCase()` on
        // every hit; a comment (no tag name) in the list stops it for the rest of the page.
        let mut h =
            host("<div id=d><!--lit-part--><b>x</b><!--/lit-part--><mdn-late></mdn-late></div>");
        assert_eq!(
            log(&mut h, "const all = [...document.querySelectorAll('*')]; console.log(all.every((e) => e.nodeType === 1 && typeof e.tagName === 'string'), all.map((e) => e.tagName).join(','), document.getElementById('d').children.length, document.getElementById('d').getElementsByTagName('*').length, document.querySelector('b').previousElementSibling, document.querySelectorAll('#d > *').length)"),
            "[log] true HTML,HEAD,BODY,DIV,B,MDN-LATE 2 2 null 2"
        );
    }

    #[test]
    fn a_lit_marker_comment_is_a_comment_node_with_element_siblings() {
        let mut h = host("<div id=d><!--lit-node 0--><b id=n>x</b><!--/lit-part--></div>");
        assert_eq!(
            log(&mut h, "const d = document.getElementById('d'); const c = d.firstChild; console.log(c.nodeType, c.data, c.nextElementSibling.id, d.lastChild.previousElementSibling.id, d.childNodes.length, d.children.length, c instanceof Comment)"),
            "[log] 8 lit-node 0 n n 3 1 true"
        );
    }

    #[test]
    fn query_selectors_wrap_the_same_node_every_time() {
        let mut h = host("<ul><li class=a>1</li><li class=a>2</li></ul>");
        assert_eq!(
            log(&mut h, "const a = document.querySelectorAll('li.a'); console.log(a.length, a[0] === document.querySelector('.a'), a[1].textContent, a[0].nextElementSibling === a[1])"),
            "[log] 2 true 2 true"
        );
    }

    #[test]
    fn events_capture_target_and_bubble_in_order_and_can_be_stopped() {
        let mut h = host("<div id=o><button id=b>go</button></div>");
        let out = log(
            &mut h,
            "const order = [];
             const o = document.getElementById('o'), b = document.getElementById('b');
             document.addEventListener('click', () => order.push('doc'));
             o.addEventListener('click', () => order.push('o-capture'), true);
             o.addEventListener('click', () => order.push('o'));
             b.addEventListener('click', (e) => { order.push('b'); });
             b.click();
             o.addEventListener('click', (e) => e.stopPropagation());
             order.push('|');
             b.click();
             console.log(order.join(','));",
        );
        assert_eq!(out, "[log] o-capture,b,o,doc,|,o-capture,b,o");
    }

    #[test]
    fn once_listeners_and_default_prevention() {
        let mut h = host("<a id=a href='#'>x</a>");
        assert_eq!(
            log(
                &mut h,
                "let n = 0; const a = document.getElementById('a');
             a.addEventListener('x', () => n++, { once: true });
             const e = new Event('x', { cancelable: true });
             a.addEventListener('x', (ev) => ev.preventDefault());
             const r1 = a.dispatchEvent(e); a.dispatchEvent(new Event('x'));
             console.log(n, r1, e.defaultPrevented)"
            ),
            "[log] 1 false true"
        );
    }

    #[test]
    fn an_elements_style_has_every_standard_property_not_only_the_ones_set() {
        // Animation libraries ask `property in element.style` to learn whether a property
        // exists before they set it; a style object that only "has" what is already written
        // inline makes them give up ("Invalid property width set to 0").
        let mut h = host("<div id=d style='opacity:0.5'></div>");
        assert_eq!(
            log(
                &mut h,
                "const s = document.getElementById('d').style;\
                 const yes = ['opacity','width','height','display','transform','translate','scale','rotate',\
                   'backgroundColor','background-color','zIndex','flexBasis','borderTopLeftRadius','pointerEvents',\
                   'transformOrigin','willChange','cssFloat','float','clipPath','backdropFilter','inset','gap'];\
                 const no = ['then','toJSON','bogus','notAProperty','constructor2'];\
                 console.log(yes.filter((p) => !(p in s)).join(',') || 'all', no.filter((p) => p in s).join(',') || 'none')"
            ),
            "[log] all none"
        );
        // Setting through one of them still works and is then also readable.
        assert_eq!(
            log(
                &mut h,
                "const st = document.getElementById('d').style; st.width = '10px'; st.translate = '3px 4px';\
                 console.log(st.width, st.getPropertyValue('translate'), st.opacity)"
            ),
            "[log] 10px 3px 4px 0.5"
        );
    }

    /// Runs the host's timers for `ms` of real time.
    fn run_for(h: &mut WebHost, ms: u64) {
        let until = Instant::now() + std::time::Duration::from_millis(ms);
        while Instant::now() < until {
            h.tick();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        h.tick();
    }

    #[test]
    fn an_element_animation_runs_for_its_time_and_then_finishes() {
        // A library that animates with `element.animate` writes the final value when
        // `onfinish` is called; an animation that never finishes leaves it where it started.
        let (mut h, clock) = animation_host();
        h.run(
            "p",
            "const el = document.getElementById('d');\
             globalThis.events = [];\
             const a = el.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 60, easing: 'ease-out' });\
             globalThis.anim = a;\
             events.push('start:' + a.playState + ':' + el.getAnimations().length);\
             a.onfinish = (e) => events.push('onfinish:' + a.playState + ':' + (e && e.type));\
             a.addEventListener('finish', () => events.push('finish-event'));\
             a.finished.then((x) => events.push('finished-promise:' + (x === a)));",
        )
        .unwrap();
        advance_animation_clock(&mut h, &clock, 59);
        assert_eq!(
            log(&mut h, "console.log(events.join(' '))"),
            "[log] start:running:1",
            "not finished before its 60 ms"
        );
        advance_animation_clock(&mut h, &clock, 60);
        assert_eq!(
            log(
                &mut h,
                "console.log(events.join(' '), document.getElementById('d').getAnimations().length)"
            ),
            "[log] start:running:1 finished-promise:true onfinish:finished:finish finish-event 0"
        );
    }

    #[test]
    fn an_animation_honours_its_delay_iterations_and_end_delay() {
        let (mut h, clock) = animation_host();
        h.run(
            "p",
            "const a = document.getElementById('d').animate([{ opacity: 0 }, { opacity: 1 }],\
               { duration: 20, delay: 30, iterations: 2, endDelay: 10 });\
             globalThis.done = false; a.onfinish = () => { globalThis.done = true; };\
             globalThis.infinite = document.getElementById('d').animate({ opacity: [0, 1] }, { duration: 10, iterations: Infinity });\
             globalThis.fin = false; infinite.onfinish = () => { globalThis.fin = true; };",
        )
        .unwrap();
        advance_animation_clock(&mut h, &clock, 79);
        assert_eq!(log(&mut h, "console.log(done)"), "[log] false");
        advance_animation_clock(&mut h, &clock, 80);
        assert_eq!(
            log(&mut h, "console.log(done)"),
            "[log] true",
            "30 + 40 + 10 is 80 ms"
        );
        advance_animation_clock(&mut h, &clock, 180);
        assert_eq!(
            log(&mut h, "console.log(done, fin, infinite.playState)"),
            "[log] true false running"
        );
    }

    #[test]
    fn an_animation_can_be_paused_resumed_finished_and_cancelled() {
        let mut h = host("<div id=d></div>");
        h.run(
            "p",
            "const el = document.getElementById('d'); globalThis.log2 = [];\
             const a = el.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 40 });\
             a.onfinish = () => log2.push('a-finished');\
             a.pause(); log2.push('paused:' + a.playState);\
             const b = el.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 10000 });\
             b.onfinish = () => log2.push('b-finished'); b.oncancel = () => log2.push('b-cancelled');\
             b.finished.catch((e) => log2.push('b-rejected:' + e.name));\
             b.finish(); log2.push('b-after-finish:' + b.playState);\
             const c = el.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 10000 });\
             c.oncancel = () => log2.push('c-cancelled'); c.finished.catch((e) => log2.push('c-rejected:' + e.name));\
             c.cancel(); log2.push('c-after-cancel:' + c.playState);\
             globalThis.a = a;",
        )
        .unwrap();
        run_for(&mut h, 120);
        assert_eq!(
            log(&mut h, "console.log(log2.join(' '))"),
            "[log] paused:paused b-after-finish:finished c-after-cancel:idle b-finished \
             c-rejected:AbortError c-cancelled",
            "a paused animation does not finish on its own"
        );
        h.run("p", "a.play();").unwrap();
        run_for(&mut h, 120);
        assert!(log(&mut h, "console.log(log2.join(' '))").ends_with("a-finished"));
    }

    #[test]
    fn the_document_timeline_tells_time_and_lists_the_running_animations() {
        let mut h = host("<div id=d></div>");
        assert_eq!(
            log(
                &mut h,
                "const t0 = document.timeline.currentTime;\
                 const a = document.getElementById('d').animate({ opacity: [0, 1] }, 10000);\
                 console.log(typeof t0, document.getAnimations().length, a.timeline === document.timeline, \
                   a.effect.getTiming().duration, a.effect.target === document.getElementById('d'), \
                   typeof a.currentTime, a instanceof Animation)"
            ),
            "[log] number 1 true 10000 true number true"
        );
        run_for(&mut h, 30);
        assert_eq!(
            log(&mut h, "console.log(document.timeline.currentTime > 0)"),
            "[log] true"
        );
    }

    #[test]
    fn document_fonts_is_one_loaded_font_face_set() {
        let mut h = host("<p></p>");
        h.run(
            "p",
            "globalThis.same = document.fonts === document.fonts;\
             document.fonts.ready.then((f) => { globalThis.readyIsTheSet = f === document.fonts; });",
        )
        .unwrap();
        h.tick();
        assert_eq!(
            log(
                &mut h,
                "const f = document.fonts;\
                 console.log(same, readyIsTheSet, f.status, typeof f.size, f.check('12px sans-serif'), \
                   typeof f.add, typeof f.has, typeof f.delete, typeof f.forEach, f.onloadingdone === null)"
            ),
            "[log] true true loaded number true function function function function true"
        );
    }

    #[test]
    fn console_lines_are_reported_once_even_after_the_record_drops_its_oldest() {
        let mut h = host("<p></p>");
        let (first, mut seen) = h.console_since(0);
        assert!(first.is_empty());
        for i in 0..(MAX_CONSOLE_LINES + 300) {
            h.note(&format!("line {i}"));
        }
        // More arrived than the record keeps: the newest are returned, and counted all.
        let (batch, total) = h.console_since(seen);
        assert_eq!(batch.len(), MAX_CONSOLE_LINES);
        assert_eq!(
            batch.last().unwrap(),
            &format!("line {}", MAX_CONSOLE_LINES + 299)
        );
        assert_eq!(total, MAX_CONSOLE_LINES + 300);
        seen = total;
        // Later lines still arrive, one batch each, with the record full and wrapping.
        h.note("after one");
        h.note("after two");
        let (batch, total) = h.console_since(seen);
        assert_eq!(
            batch,
            vec!["after one".to_string(), "after two".to_string()]
        );
        seen = total;
        let (batch, _) = h.console_since(seen);
        assert!(batch.is_empty(), "nothing is reported twice");
    }

    #[test]
    fn the_user_agent_scripts_read_is_the_one_requests_send() {
        // `bootstrap.js` is plain text the realm runs; the string in it and the one
        // `blueice_net` puts in every request must not drift apart.
        let script = include_str!("bootstrap.js");
        assert!(
            script.contains(&format!("userAgent: '{}'", blueice_net::USER_AGENT)),
            "bootstrap.js's navigator.userAgent differs from blueice_net::USER_AGENT"
        );
        let mut h = host("<p></p>");
        assert_eq!(
            log(&mut h, "console.log(navigator.userAgent)"),
            format!("[log] {}", blueice_net::USER_AGENT)
        );
    }

    #[test]
    fn timers_run_through_the_host_tick() {
        let mut h = host("<p id=p>0</p>");
        h.run("t", "let n = 0; setTimeout(() => { document.getElementById('p').textContent = 'done'; }, 0); requestAnimationFrame(() => console.log('frame'));").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(40));
        assert!(h.tick() >= 1);
        h.with_state(|s| {
            let p = s.call("byId", &[Reply::Text("p".into())]).unwrap();
            assert_eq!(
                s.call("textContent", &[p]).unwrap(),
                Reply::Text("done".into())
            );
        });
        assert!(h.console().iter().any(|l| l.contains("frame")));
    }

    #[test]
    fn a_timer_callback_that_never_returns_is_stopped_and_the_page_goes_on() {
        let mut h = host("<p id=p>0</p>");
        h.set_time_limits(60, 1000);
        h.run(
            "t",
            "setTimeout(() => { for (;;) {} }, 0);\
             setTimeout(() => console.log('second ran'), 0);",
        )
        .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        let started = Instant::now();
        assert_eq!(h.tick(), 2, "both callbacks were started");
        assert!(
            started.elapsed() < std::time::Duration::from_secs(5),
            "the tick returned instead of spinning: {:?}",
            started.elapsed()
        );
        assert!(h.console().iter().any(|l| l.contains("second ran")));
        let stopped: Vec<_> = h
            .console()
            .iter()
            .filter(|l| l.contains("stopped after running longer than the wall-clock limit"))
            .collect();
        assert_eq!(stopped.len(), 1, "{:?}", h.console());
        // The report names where it was, on a line of its own.
        assert!(
            h.console()
                .iter()
                .any(|l| l.contains("page script stopped:") && l.contains("for (;;)")),
            "names the callback: {:?}",
            h.console()
        );
    }

    #[test]
    fn an_interval_that_always_overruns_is_cancelled_not_retried() {
        let mut h = host("<p></p>");
        h.set_time_limits(40, 1000);
        h.run("t", "setInterval(() => { for (;;) {} }, 5);")
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert_eq!(h.tick(), 1);
        assert_eq!(
            h.next_timer_due(),
            None,
            "it was cancelled, not rescheduled"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert_eq!(h.tick(), 0);
    }

    #[test]
    fn a_tick_that_used_its_slice_leaves_the_rest_of_the_due_timers_for_the_next() {
        let mut h = host("<p></p>");
        h.set_time_limits(5000, 25);
        h.run(
            "t",
            "let done = 0;\
             for (let i = 0; i < 12; i++) setTimeout(() => {\
               const end = Date.now() + 10; while (Date.now() < end) {} done++;\
             }, 0);",
        )
        .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        let first = h.tick();
        assert!(
            (1..12).contains(&first),
            "the first pass stopped early: {first}"
        );
        let mut total = first;
        while total < 12 {
            let ran = h.tick();
            assert!(ran >= 1, "every later pass still makes progress");
            total += ran;
        }
        assert_eq!(total, 12);
    }

    #[test]
    fn text_encoder_produces_utf8_for_every_kind_of_character() {
        let mut h = host("<p></p>");
        assert_eq!(
            log(
                &mut h,
                r"const e = new TextEncoder();
                  const hex = (s) => Array.from(e.encode(s), (b) => b.toString(16).padStart(2, '0')).join('');
                  console.log(hex('aZ'), hex('\u00e9'), hex('\u20ac'), hex('\u{1F600}'), hex('a\ud800b'), hex(''), hex(String(null)), e.encode('\u20ac') instanceof Uint8Array)"
            ),
            "[log] 615a c3a9 e282ac f09f9880 61efbfbd62  6e756c6c true"
        );
    }

    fn assert_text_conversion_callback(script: &str, expected: &str) {
        let mut h = host("<p></p>");
        h.console.clear();
        h.run("text conversion", script).unwrap();
        // Run the timer when it is due and let the VM enforce its callback limit.
        let due = h.next_timer_due().expect("text conversion timer");
        assert_eq!(h.tick_at(due), 1);
        assert_eq!(h.console(), &[expected]);
    }

    #[test]
    fn text_encoder_encodes_megabytes_inside_the_callback_limit() {
        assert_text_conversion_callback(
            r"const big = 'abc\u00e9\u20ac\u{1F600}'.repeat(500000);
              setTimeout(() => console.log(new TextEncoder().encode(big).length), 0)",
            "[log] 6000000",
        );
    }

    #[test]
    fn text_decoder_reads_utf8_from_every_kind_of_view() {
        let mut h = host("<p></p>");
        assert_eq!(
            log(
                &mut h,
                r"const d = new TextDecoder();
                  const enc = new TextEncoder();
                  const bytes = (...b) => new Uint8Array(b);
                  const slice = enc.encode('xx\u65e5\u672c!yy').subarray(2, 9);
                  console.log(d.decode(), JSON.stringify(d.decode(bytes())), d.decode(bytes(0x61, 0xc3, 0xa9)),
                    d.decode(enc.encode('\u{1F600}')), d.decode(bytes(0x61, 0xff, 0x62)), d.decode(bytes(0xe2, 0x82)),
                    d.decode(bytes(0xef, 0xbb, 0xbf, 0x61)), d.decode(slice), d.decode(enc.encode('\u20ac').buffer),
                    d.decode(new DataView(enc.encode('\u00e9').buffer)), d.encoding)"
            ),
            "[log]  \"\" a\u{e9} \u{1F600} a\u{fffd}b \u{fffd} a \u{65e5}\u{672c}! \u{20ac} \u{e9} utf-8"
        );
    }

    #[test]
    fn text_decoder_decodes_megabytes_inside_the_callback_limit() {
        assert_text_conversion_callback(
            r"const big = 'abc\u00e9\u20ac\u{1F600}'.repeat(300000);
              const bytes = new TextEncoder().encode(big);
              setTimeout(() => {
                const back = new TextDecoder().decode(bytes);
                console.log(back === big, back.length);
              }, 0)",
            "[log] true 2100000",
        );
    }

    #[test]
    fn btoa_and_atob_follow_the_html_rules() {
        let mut h = host("<p></p>");
        assert_eq!(
            log(
                &mut h,
                r"const err = (f) => { try { f(); return 'no error'; } catch (e) { return e.name; } };
                  console.log(btoa(''), btoa('hello'), btoa('\u00ff\u0080'), atob('aGVsbG8='), atob(' aGVs\nbG8 '), atob('YQ'), atob('YQ=='),
                    atob('/+8=').split('').map((c) => c.charCodeAt(0)).join(','),
                    err(() => btoa('\u20ac')), err(() => atob('a*b=')), err(() => atob('a')), btoa(null))"
            ),
            "[log]  aGVsbG8= /4A= hello hello a a 255,239 InvalidCharacterError InvalidCharacterError InvalidCharacterError bnVsbA=="
        );
    }

    #[test]
    fn btoa_and_atob_handle_megabytes_inside_the_callback_limit() {
        assert_text_conversion_callback(
            r"const big = 'abcdefgh'.repeat(400000);
              setTimeout(() => {
                const back = atob(btoa(big));
                console.log(back.length, back === big);
              }, 0)",
            "[log] 3200000 true",
        );
    }

    #[test]
    fn a_failing_script_reports_and_the_next_still_runs() {
        let mut h = host("<p></p>");
        assert!(h.run("bad", "throw new Error('boom')").is_err());
        assert!(h.run("syntax", "var = ;").is_err());
        assert_eq!(log(&mut h, "console.log('still here')"), "[log] still here");
    }

    #[test]
    fn location_history_and_urls_describe_the_document() {
        let mut h = host("<p></p>");
        assert_eq!(
            log(&mut h, "console.log(location.pathname, location.search, location.hash, location.origin, new URL('../x', location.href).href, new URLSearchParams('a=1&b=2').get('b'))"),
            "[log] /dir/page ?q=1 #top https://example.com https://example.com/x 2"
        );
        h.run("push", "history.pushState({ n: 1 }, '', '/dir/next'); ")
            .unwrap();
        assert_eq!(
            log(
                &mut h,
                "console.log(location.pathname, JSON.stringify(history.state), history.length)"
            ),
            "[log] /dir/next {\"n\":1} 2"
        );
        h.with_state(|s| {
            assert!(matches!(
                s.navigations.first(),
                Some(dom_bridge::NavigationRequest::PushState { .. })
            ));
        });
    }

    #[test]
    fn pushstate_to_another_origin_is_refused() {
        let mut h = host("");
        assert_eq!(
            log(&mut h, "try { history.pushState(null, '', 'https://evil.example/') } catch (e) { console.log(e.name) }"),
            "[log] SecurityError"
        );
    }

    #[test]
    fn popstate_fires_when_going_back_inside_the_document() {
        let mut h = host("");
        h.run("setup", "history.pushState({ p: 1 }, '', '/one'); window.addEventListener('popstate', (e) => console.log('pop', JSON.stringify(e.state))); history.back();").unwrap();
        h.tick();
        assert!(
            h.console().iter().any(|l| l == "[log] pop null"),
            "{:?}",
            h.console()
        );
        assert_eq!(
            log(&mut h, "console.log(location.pathname)"),
            "[log] /dir/page"
        );
    }

    #[test]
    fn mutation_observers_see_child_list_and_attribute_changes() {
        let mut h = host("<div id=d></div>");
        h.run(
            "m",
            "const d = document.getElementById('d');
             new MutationObserver((records) => console.log(records.map(r => r.type + ':' + (r.attributeName || r.addedNodes.length)).join(' '))).observe(d, { childList: true, attributes: true });
             d.appendChild(document.createElement('i')); d.setAttribute('title', 't');",
        )
        .unwrap();
        assert!(
            h.console()
                .iter()
                .any(|l| l == "[log] childList:1 attributes:title"),
            "{:?}",
            h.console()
        );
    }

    #[test]
    fn class_list_dataset_and_style_read_and_write_attributes() {
        let mut h = host("<p id=p class='a b' data-foo-bar=1 style='color: red'></p>");
        assert_eq!(
            log(&mut h, "const p = document.getElementById('p');
              p.classList.toggle('a'); p.classList.add('c'); p.dataset.fooBar = '2'; p.dataset.baz = 'z'; p.style.backgroundColor = 'blue'; p.style.setProperty('margin-top', '3px');
              console.log(p.className, p.getAttribute('data-foo-bar'), p.dataset.baz, p.getAttribute('style'), p.style.color)"),
            "[log] b c 2 z color: red; background-color: blue; margin-top: 3px; red"
        );
    }

    #[test]
    fn inner_html_scripts_templates_and_fragments_work() {
        let mut h = host("<div id=d></div><template id=t><b>x</b></template>");
        assert_eq!(
            log(&mut h, "const d = document.getElementById('d');
              d.innerHTML = '<p class=n>1</p><p class=n>2</p>';
              const c = document.getElementById('t').content.cloneNode(true);
              d.appendChild(c);
              d.insertAdjacentHTML('afterbegin', '<h1>t</h1>');
              console.log(d.children.length, d.firstElementChild.tagName, d.querySelectorAll('.n').length, d.lastElementChild.outerHTML)"),
            "[log] 4 H1 2 <b>x</b>"
        );
    }

    #[test]
    fn custom_elements_upgrade_existing_and_new_elements() {
        let mut h = host("<x-box id=a data-v=1></x-box>");
        assert_eq!(
            log(&mut h, "class XBox extends HTMLElement {
                 static get observedAttributes() { return ['data-v']; }
                 connectedCallback() { this.dataset.connected = 'yes'; }
                 attributeChangedCallback(name, old, now) { console.log('attr', name, old, now); }
                 hello() { return 'hi ' + this.id; }
               }
               customElements.define('x-box', XBox);
               const a = document.getElementById('a');
               const b = new XBox(); b.id = 'b'; document.body.appendChild(b);
               const c = document.createElement('x-box'); c.id = 'c';
               console.log(a.hello(), a.dataset.connected, b.hello(), b.dataset.connected, c instanceof XBox)"),
            "[log] hi a yes hi b yes true"
        );
        assert!(h.console().iter().any(|l| l == "[log] attr data-v null 1"));
    }

    #[test]
    fn dom_parser_and_matches_and_closest() {
        let mut h = host("<section class=s><p id=p></p></section>");
        assert_eq!(
            log(&mut h, "const doc = new DOMParser().parseFromString('<html><head><title>T</title></head><body><main id=m>hi</main></body></html>', 'text/html');
              const p = document.getElementById('p');
              console.log(doc.title, doc.querySelector('#m').textContent, doc.body.children.length, p.closest('.s').tagName, p.matches('section > p'))"),
            "[log] T hi 1 SECTION true"
        );
    }

    #[test]
    fn web_apis_pages_expect_exist_and_work() {
        let mut h = host("");
        assert_eq!(
            log(&mut h, "console.log(btoa('hello'), atob('aGVsbG8='), new TextEncoder().encode('é').length, new TextDecoder().decode(new TextEncoder().encode('日本')), JSON.stringify(structuredClone({ a: [1, { b: 2 }] })), typeof localStorage.getItem('x'), CSS.escape('a.b'), matchMedia('(min-width: 600px)').matches, typeof performance.now(), navigator.language)"),
            format!(
                "[log] aGVsbG8= hello 2 日本 {{\"a\":[1,{{\"b\":2}}]}} object a\\.b true number {}",
                blueice_net::system_languages()[0]
            )
        );
    }

    #[test]
    fn speech_recognition_and_media_devices_exist_and_report_no_permission() {
        // Safari has both. BlueIce has no audio input, so a page that asks is refused the way a
        // browser is when the person says no: an `error` event with `not-allowed`, then `end`.
        let mut h = host("");
        assert_eq!(
            log(&mut h, "console.log(typeof webkitSpeechRecognition, typeof SpeechRecognition, webkitSpeechRecognition === SpeechRecognition, typeof navigator.mediaDevices.getUserMedia, typeof navigator.mediaDevices.enumerateDevices)"),
            "[log] function function true function function"
        );
        h.run(
            "t",
            "const r = new webkitSpeechRecognition(); r.lang = 'zh-TW'; r.continuous = false; \
             r.onerror = (e) => console.log('error', e.error); r.onend = () => console.log('end'); r.onstart = () => console.log('start'); \
             r.start(); \
             navigator.mediaDevices.getUserMedia({ audio: true }).then(() => console.log('granted'), (e) => console.log('refused', e.name)); \
             navigator.mediaDevices.enumerateDevices().then((d) => console.log('devices', d.length));",
        )
        .unwrap();
        for _ in 0..5 {
            std::thread::sleep(std::time::Duration::from_millis(20));
            h.tick();
        }
        let lines = h.console().join("\n");
        assert!(lines.contains("error not-allowed"), "{lines}");
        assert!(lines.contains("end"), "{lines}");
        assert!(lines.contains("refused NotAllowedError"), "{lines}");
        assert!(lines.contains("devices 0"), "{lines}");
        assert!(!lines.contains("granted"), "{lines}");
    }

    #[test]
    fn navigator_language_is_the_systems_not_a_fixed_one() {
        // A page like example.com picks its paragraph by `navigator.languages`; a browser
        // reports the person's own, as `Accept-Language` does.
        let mut h = host("");
        let languages = blueice_net::system_languages();
        assert_eq!(
            log(&mut h, "console.log(navigator.language, JSON.stringify(navigator.languages), Array.isArray(navigator.languages), Object.isFrozen(navigator.languages))"),
            format!("[log] {} {} true true", languages[0], serde_json::to_string(languages).unwrap())
        );
    }

    #[test]
    fn storage_and_cookies_persist_for_the_page() {
        let mut h = host("");
        assert_eq!(
            log(&mut h, "localStorage.setItem('k', 'v'); localStorage.other = 'o'; document.cookie = 'a=1; path=/'; document.cookie = 'b=2';
              console.log(localStorage.getItem('k'), localStorage.length, localStorage.other, document.cookie)"),
            "[log] v 2 o a=1; b=2"
        );
    }

    #[test]
    fn intersection_observers_report_visible_so_reveal_on_scroll_runs() {
        let mut h = host("<div id=d class=hidden></div>");
        h.run("io", "const d = document.getElementById('d'); new IntersectionObserver((entries, obs) => { entries.forEach(e => { if (e.isIntersecting) { e.target.classList.remove('hidden'); e.target.classList.add('shown'); obs.unobserve(e.target); } }); }).observe(d);").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(10));
        h.tick();
        h.with_state(|s| {
            let d = s.call("byId", &[Reply::Text("d".into())]).unwrap();
            assert_eq!(
                s.call("getAttr", &[d, Reply::Text("class".into())])
                    .unwrap(),
                Reply::Text("shown".into())
            );
        });
    }
}
