// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Ties the pipeline stages together: fetch -> parse -> DOM -> CSS
//! cascade -> layout -> paint -> raster. This is Phase 3's end-to-end
//! path (see `tests/fixtures.rs` for the fixture-driven smoke test)
//! plus Phase 4's page-state layer ([`Page`]) that the `core` process
//! binary (`src/bin/blueice-core.rs`) drives from IPC messages.

mod ai_snapshot;
pub mod assistant_client;
pub mod assistant_page;
pub mod automation_service;
pub mod compiler_ipc;
pub mod compiler_service;
pub mod credits;
pub mod debugger;
pub mod downloads_page;
mod fonts;
mod gatekeeper_client;
pub mod gatekeeper_settings_page;
mod images;
mod linked_styles;
mod navigation_request;
mod object_urls;
mod page;
mod page_text;
pub mod script;
mod scripts_fetch;
pub mod session;
mod stylesheet;
mod web;

static WEB_SCRIPTS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Turns page-script execution on for every page in this process. Off by
/// default: running a site's own JavaScript is a reviewed decision of the
/// embedder (`blueice-core --web-scripts`), not something a page can ask for.
pub fn enable_web_scripts(enabled: bool) {
    WEB_SCRIPTS.store(enabled, std::sync::atomic::Ordering::SeqCst);
}

pub(crate) fn web_scripts_enabled() -> bool {
    WEB_SCRIPTS.load(std::sync::atomic::Ordering::SeqCst)
}

static ASYNC_SCRIPTS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Runs each page's scripts in the background: the session keeps painting and
/// answering input from the document it has while a script turn runs, and takes
/// the result when it is done. Off by default, as page scripts themselves are.
pub fn enable_async_scripts(enabled: bool) {
    ASYNC_SCRIPTS.store(enabled, std::sync::atomic::Ordering::SeqCst);
}

pub(crate) fn async_scripts_enabled() -> bool {
    ASYNC_SCRIPTS.load(std::sync::atomic::Ordering::SeqCst)
}

static SCRIPT_PROCESS: std::sync::Mutex<Option<std::path::PathBuf>> = std::sync::Mutex::new(None);

/// Runs each page's scripts in a process of its own: `exe` is started as
/// `exe --page-scripts-child <socket>` (the core binary does this itself; see
/// [`run_script_child`]). `None` goes back to a thread. A script that crashes, hangs
/// or eats memory then costs the page its scripts, not the core.
pub fn enable_script_process(exe: Option<std::path::PathBuf>) {
    *SCRIPT_PROCESS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = exe;
}

pub(crate) fn script_process_exe() -> Option<std::path::PathBuf> {
    SCRIPT_PROCESS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

/// The scripts' process: what `blueice-core --page-scripts-child <socket>` runs.
/// Returns the exit status.
#[doc(hidden)]
#[cfg(unix)]
pub fn run_script_child(socket: &std::path::Path) -> i32 {
    web::process_child::run_script_child(socket)
}
mod tabs;
mod translation;

use blueice_css::{cascade, ua_stylesheet, Origin};
use blueice_paint::Frame;

pub use object_urls::{ObjectUrlLease, ObjectUrlPurpose};
pub use page::printing::{FrozenPrintDocument, PrintedDocument};
pub use page::Page;
pub use tabs::{
    BrowserContext, BrowserContextId, ClosedBrowserContext, GroupId, HistorySnapshotMode, TabGroup,
    TabId, TabManager, WindowId,
};

/// One-shot render: parse `html`, cascade with `css` (an explicit
/// stylesheet, e.g. from a test fixture) plus any `<style>` tags found
/// inside `html` itself (see `stylesheet.rs`), lay out at
/// `viewport_width`, and paint. For anything stateful (navigation,
/// resize, scrolling, hit-testing across repeated interactions), use
/// [`Page`] instead -- this function re-does every stage from scratch
/// on each call, which is exactly right for a single fixture assertion
/// and exactly wrong for an interactive session.
pub fn render(html: &str, css: &str, viewport_width: f64) -> Frame {
    let doc = blueice_html::parse(html);
    let ua = ua_stylesheet();
    let mut author = blueice_css::parse(css).rules;
    author.extend(stylesheet::extract_inline_stylesheets(&doc));
    let styles = cascade(&doc, &[(Origin::Ua, &ua), (Origin::Author, &author)]);
    let fragment = blueice_layout::layout(
        &doc,
        doc.root(),
        &styles,
        blueice_layout::Constraints {
            available_width: viewport_width,
            viewport_height: viewport_width * 9.0 / 16.0,
        },
    );
    blueice_paint::paint(&fragment, &styles)
}

#[cfg(test)]
mod tests {
    use super::*;
    use blueice_paint::PaintCommand;

    #[test]
    fn render_produces_a_frame_with_paint_commands_for_a_simple_page() {
        let frame = render("<p>hi</p>", "p { color: red; }", 320.0);
        assert_eq!(frame.width, 320.0);
        assert!(frame
            .commands
            .iter()
            .any(|c| matches!(c, PaintCommand::Text { text, .. } if text == "hi")));
    }

    #[test]
    fn render_applies_both_ua_and_author_styles() {
        let frame = render("<div>x</div>", "div { background-color: blue; }", 320.0);
        assert!(frame.commands.iter().any(|c| matches!(c, PaintCommand::Rect { color, .. } if *color == blueice_css::Color::Rgba(0, 0, 255, 255))));
    }

    #[test]
    fn render_applies_inline_style_tags_found_in_the_html_itself() {
        let frame = render(
            "<html><head><style>p { color: purple; }</style></head><body><p>hi</p></body></html>",
            "",
            320.0,
        );
        assert!(frame.commands.iter().any(|c| matches!(c, PaintCommand::Text { color, .. } if *color == blueice_css::Color::Rgba(128, 0, 128, 255))));
    }

    #[test]
    fn explicit_css_param_and_inline_style_tags_both_apply() {
        let frame = render(
            "<html><body><style>p { color: red; }</style><p>hi</p></body></html>",
            "div { background-color: yellow; }",
            320.0,
        );
        assert!(frame.commands.iter().any(|c| matches!(c, PaintCommand::Text { color, .. } if *color == blueice_css::Color::Rgba(255, 0, 0, 255))));
    }
}
