// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

/// Shared session implementation for the observer-only direct host and the
/// explicitly enabled inline runners. [`PageScriptRuntime`] rejects multiple
/// hosts at once: independent hosts would allocate separate page realms for
/// one page.
pub(super) fn run_session_with_script_runtime<S: Read + Write + ReadTimeout>(
    tabs: &mut TabManager,
    stream: &mut S,
    frame_dir: &Path,
    generation: &mut u64,
    gatekeeper_socket: &Path,
    requests: CoreSessionRequests<'_>,
    mut page_script_runtime: PageScriptRuntime<'_>,
) -> io::Result<()> {
    if [
        page_script_runtime.direct_page_host.is_some(),
        page_script_runtime.inline_page_executor.is_some(),
        page_script_runtime.javascript_executor.is_some(),
    ]
    .into_iter()
    .filter(|enabled| *enabled)
    .count()
        > 1
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "page-script runtime owners cannot share one session",
        ));
    }
    // Best-effort: on at least one real platform, setting a read
    // timeout on a Unix domain socket whose peer has *already*
    // disconnected (a client that connects and drops the connection
    // before this thread even starts) can itself fail with `EINVAL`,
    // even though nothing is actually wrong with the connection from
    // this session's own perspective -- the very next read below
    // simply returns immediately with a real disconnect error either
    // way. Propagating that failure via `?` here would turn a client
    // that never sent anything at all into a spurious session error,
    // instead of the ordinary clean-disconnect outcome every other
    // never-sent-anything case already gets. A failure here just means
    // the loop falls back to plain blocking reads (no completion-
    // draining poll tick between messages) rather than ending the
    // session outright.
    let read_timeout_set = stream.set_read_timeout(Some(POLL_INTERVAL)).is_ok();
    trace_navigation(
        if read_timeout_set {
            "frontend-poll-enabled"
        } else {
            "frontend-poll-unavailable"
        },
        tabs.default_tab(),
    );
    if !perform_handshake(stream)? {
        return Ok(());
    }
    synchronize_page_script_runtime(&mut page_script_runtime, tabs, requests.script)?;
    let extension_requests = requests.extension;
    let extension_events = requests.extension_events;

    let (completion_tx, completion_rx) = mpsc::channel::<Completion>();
    let (assistant_tx, assistant_rx) = mpsc::channel::<AssistantCompletion>();
    let mut pending_nav_seq: HashMap<TabId, u64> = HashMap::new();
    let mut print_jobs = printing::PrintJobs::default();
    let mut pending_downloads: HashMap<TabId, response_downloads::PendingDownload> = HashMap::new();
    let mut pending_resubmissions: HashMap<TabId, PendingResubmission> = HashMap::new();
    let (listing_tx, listing_rx) = mpsc::channel::<DownloadsListing>();
    let mut downloads_refresher = DownloadsRefresher::default();
    // Only the connection that published the native button can remove it.
    let mut extension_toolbar: Option<(u64, String, u64)> = None;
    let mut extension_popup: Option<(u64, ExtensionPopup, u64)> = None;

    let mut requests = requests;
    let mut last_poll_trace = navigation_trace_enabled().then(Instant::now);
    loop {
        let timeout = page_script_runtime
            .javascript_executor
            .as_deref()
            .and_then(|executor| executor.next_task_wake())
            .map_or(POLL_INTERVAL, |deadline| {
                deadline
                    .saturating_duration_since(Instant::now())
                    .min(POLL_INTERVAL)
            })
            .min(tabs.next_web_wake().unwrap_or(POLL_INTERVAL))
            .max(Duration::from_millis(1));
        // As during setup, a peer disconnect may make setsockopt fail;
        // the following read owns clean-disconnect handling.
        let _ = stream.set_read_timeout(Some(timeout));
        print_jobs.expire(tabs);
        pending_downloads.retain(|tab, pending| pending.is_current(tabs, &pending_nav_seq, *tab));
        pending_resubmissions.retain(|tab, pending| {
            tabs.get(*tab)
                .is_some_and(|page| page.document_generation() == pending.document)
                && pending_nav_seq.get(tab) == Some(&pending.sequence)
        });
        let incoming = blueice_ipc::read_client_message_with_ids(stream);
        if !matches!(&incoming, Err(error) if !is_timeout(error)) {
            prune_stale_extension_effects(
                tabs,
                stream,
                &mut extension_toolbar,
                &mut extension_popup,
            )?;
        }
        match incoming {
            Ok((tab_id, request_id, msg)) => {
                let (msg, context_scope) = if let ClientMessage::BrowserContext(
                    blueice_ipc::browser_contexts::ContextAction::Command {
                        context_id,
                        message,
                    },
                ) = msg
                {
                    tabs.enable_native_contexts();
                    let context = crate::BrowserContextId::from_u64(context_id);
                    match contexts::scoped_command(tabs, context, tab_id, *message) {
                        Ok(message) => (message, Some(context)),
                        Err(message) => {
                            write_error(stream, tab_id, request_id, message)?;
                            continue;
                        }
                    }
                } else {
                    (msg, None)
                };
                // A tab can move while native callbacks are queued. Validate
                // its original window before dispatching any page operation.
                let msg =
                    if let ClientMessage::Window(blueice_ipc::windows::WindowAction::Command {
                        window_id,
                        message,
                    }) = msg
                    {
                        let target = tab_id
                            .map(TabId::from_u64)
                            .unwrap_or_else(|| tabs.default_tab());
                        if tabs.tab_window(target) != Some(crate::WindowId::from_u64(window_id))
                            || matches!(
                                *message,
                                ClientMessage::Window(_) | ClientMessage::BrowserContext(_)
                            )
                        {
                            write_error(
                                stream,
                                tab_id,
                                request_id,
                                "Native tab window is stale".into(),
                            )?;
                            continue;
                        }
                        *message
                    } else {
                        msg
                    };

                let target = tab_id
                    .map(TabId::from_u64)
                    .unwrap_or_else(|| tabs.default_tab());
                // Every per-tab reply below echoes `Some(target.as_u64())`,
                // the *resolved* tab -- not the raw (possibly `None`, if
                // the request left it defaulted) `tab_id` the request
                // carried. Echoing the ambiguous original back would
                // defeat the whole point of this field: a client watching
                // a shared, multi-tab, broadcast connection (`blueice-
                // launcher`'s broker) needs every reply to self-disclose
                // which concrete tab it's about, including one produced
                // by a request that left it implicit.
                let reply_tab = Some(target.as_u64());
                match msg {
                    ClientMessage::ContinueNavigationDownload {
                        navigation_id,
                        accept,
                    } => {
                        response_downloads::continue_download(
                            tabs,
                            stream,
                            target,
                            request_id,
                            navigation_id,
                            accept,
                            &pending_nav_seq,
                            &mut pending_downloads,
                            &completion_tx,
                        )?;
                    }
                    ClientMessage::BrowserContext(action) => {
                        contexts::handle_context_action(tabs, stream, request_id, action)?
                    }
                    ClientMessage::Hello { protocol_version } => {
                        reply_hello(stream, request_id, protocol_version)?
                    }
                    ClientMessage::Navigate { url } => {
                        if tabs.get(target).is_none() {
                            write_unknown_tab_error(stream, request_id, target)?;
                        } else {
                            begin_gated_navigation(
                                tabs,
                                stream,
                                frame_dir,
                                generation,
                                reply_tab,
                                request_id,
                                target,
                                url,
                                PendingKind::Navigate,
                                &mut pending_nav_seq,
                                &mut downloads_refresher,
                                &completion_tx,
                                gatekeeper_socket,
                                extension_events,
                            )?;
                        }
                    }
                    ClientMessage::Reload => {
                        let Some(page) = tabs.get(target) else {
                            write_unknown_tab_error(stream, request_id, target)?;
                            continue;
                        };
                        if page.post_expired {
                            write_error(
                                stream,
                                reply_tab,
                                request_id,
                                "Form data has expired; submit the form again".into(),
                            )?;
                            continue;
                        }
                        let Some(url) = page.url().map(str::to_string) else {
                            continue;
                        };
                        let navigation = page.last_navigation.clone().unwrap_or_else(|| url.into());
                        if navigation.request.method() == "POST" {
                            request_resubmission(
                                tabs,
                                stream,
                                target,
                                request_id,
                                navigation,
                                PendingKind::Reload,
                                &mut pending_nav_seq,
                                &mut pending_resubmissions,
                            )?;
                        } else {
                            begin_gated_request(
                                tabs,
                                stream,
                                frame_dir,
                                generation,
                                reply_tab,
                                request_id,
                                target,
                                navigation,
                                PendingKind::Reload,
                                &mut pending_nav_seq,
                                &mut downloads_refresher,
                                &completion_tx,
                                gatekeeper_socket,
                                extension_events,
                            )?;
                        }
                    }
                    ClientMessage::ConfirmFormResubmission {
                        confirmation_id,
                        accept,
                    } => {
                        let valid = pending_resubmissions.get(&target).is_some_and(|pending| {
                            pending.id == confirmation_id
                                && pending_nav_seq.get(&target) == Some(&pending.sequence)
                                && tabs.get(target).is_some_and(|page| {
                                    page.document_generation() == pending.document
                                })
                        });
                        if !valid {
                            write_error(
                                stream,
                                reply_tab,
                                request_id,
                                "Form resubmission confirmation is stale".into(),
                            )?;
                            continue;
                        }
                        let pending = pending_resubmissions
                            .remove(&target)
                            .expect("validated confirmation");
                        blueice_ipc::write_server_message_with_ids(
                            stream,
                            reply_tab,
                            request_id,
                            &ServerMessage::FormResubmissionResolved {
                                confirmation_id,
                                accepted: accept,
                            },
                        )?;
                        if accept {
                            begin_gated_request(
                                tabs,
                                stream,
                                frame_dir,
                                generation,
                                reply_tab,
                                request_id,
                                target,
                                pending.navigation,
                                pending.kind,
                                &mut pending_nav_seq,
                                &mut downloads_refresher,
                                &completion_tx,
                                gatekeeper_socket,
                                extension_events,
                            )?;
                        }
                    }
                    history_message @ (ClientMessage::GoBack | ClientMessage::GoForward) => {
                        if tabs.get(target).is_none() {
                            write_unknown_tab_error(stream, request_id, target)?;
                            continue;
                        }
                        let direction = if matches!(history_message, ClientMessage::GoBack) {
                            HistoryDirection::Back
                        } else {
                            HistoryDirection::Forward
                        };
                        if let Some(HistoryDestination::Post { navigation, .. }) =
                            tabs.history_destination(target, direction)
                        {
                            if let Some(navigation) = navigation {
                                request_resubmission(
                                    tabs,
                                    stream,
                                    target,
                                    request_id,
                                    navigation,
                                    PendingKind::History(direction),
                                    &mut pending_nav_seq,
                                    &mut pending_resubmissions,
                                )?;
                            } else {
                                write_error(
                                    stream,
                                    reply_tab,
                                    request_id,
                                    "Form data has expired; submit the form again".into(),
                                )?;
                            }
                            continue;
                        }
                        begin_history_navigation(
                            tabs,
                            stream,
                            frame_dir,
                            generation,
                            reply_tab,
                            request_id,
                            target,
                            direction,
                            &mut pending_nav_seq,
                            &mut downloads_refresher,
                            &completion_tx,
                            gatekeeper_socket,
                            extension_events,
                        )?;
                    }
                    ClientMessage::GetHistoryState => {
                        let Some(can_go_back) = tabs.can_go_back(target) else {
                            write_unknown_tab_error(stream, request_id, target)?;
                            continue;
                        };
                        let can_go_forward = tabs
                            .can_go_forward(target)
                            .expect("a live tab has a history state");
                        blueice_ipc::write_server_message_with_ids(
                            stream,
                            reply_tab,
                            request_id,
                            &ServerMessage::HistoryState {
                                can_go_back,
                                can_go_forward,
                            },
                        )?;
                    }
                    ClientMessage::NavigationSession(action) => {
                        use blueice_ipc::navigation_session::{
                            NavigationSessionAction, SessionDocument,
                        };
                        let Some(page) = tabs.get(target) else {
                            write_unknown_tab_error(stream, request_id, target)?;
                            continue;
                        };
                        let source = blueice_ipc::shm::frame_source_id(frame_dir);
                        let restoring = !matches!(action, NavigationSessionAction::Inspect);
                        let mut replaced = false;
                        if let NavigationSessionAction::Restore { context, history } = action {
                            if context.tab_id != target.as_u64()
                                || context.frame_source != source
                                || context.document_generation != page.document_generation()
                            {
                                write_error(
                                    stream,
                                    reply_tab,
                                    request_id,
                                    "Session document is stale".into(),
                                )?;
                                continue;
                            }
                            match tabs.restore_navigation_session(target, history) {
                                Ok(changed) => {
                                    replaced = changed;
                                    supersede_pending_navigation(&mut pending_nav_seq, target);
                                }
                                Err(reason) => {
                                    write_error(stream, reply_tab, request_id, reason.into())?;
                                    continue;
                                }
                            }
                        }
                        match tabs.navigation_session(target) {
                            Ok(history) => {
                                let page = tabs.get_mut(target).expect("checked session tab");
                                blueice_ipc::write_server_message_with_ids(
                                    stream,
                                    reply_tab,
                                    request_id,
                                    &ServerMessage::NavigationSessionState {
                                        context: SessionDocument {
                                            tab_id: target.as_u64(),
                                            frame_source: source,
                                            document_generation: page.document_generation(),
                                        },
                                        history,
                                    },
                                )?;
                                if replaced {
                                    reply_navigated(page, stream, reply_tab, request_id)?;
                                }
                                // Inspection is read-only; restoration publishes its zoom or fixed POST notice.
                                if restoring {
                                    send_frame(
                                        page, stream, frame_dir, generation, reply_tab, request_id,
                                    )?;
                                }
                            }
                            Err(reason) => {
                                write_error(stream, reply_tab, request_id, reason.into())?
                            }
                        }
                    }
                    ClientMessage::SetTranslationLanguage { target_language } => {
                        if tabs.get(target).is_none() {
                            write_unknown_tab_error(stream, request_id, target)?;
                            continue;
                        }
                        if let Some(tag) = &target_language {
                            if let Err(reason) = blueice_ipc::assistant::validate_language_tag(tag)
                            {
                                write_error(stream, reply_tab, request_id, reason)?;
                                continue;
                            }
                        }
                        if !tabs.set_translation_language(target_language) {
                            write_error(
                                stream,
                                reply_tab,
                                request_id,
                                "translation is unavailable: blueice-core was started without an assistant"
                                    .to_string(),
                            )?;
                            continue;
                        }
                        write_translation_state(tabs, stream, reply_tab, request_id, target)?;
                    }
                    ClientMessage::ShowTranslation { shown } => {
                        let Some(page) = tabs.get_mut(target) else {
                            write_unknown_tab_error(stream, request_id, target)?;
                            continue;
                        };
                        let changed = page.set_translation_shown(shown);
                        write_translation_state(tabs, stream, reply_tab, request_id, target)?;
                        if changed {
                            let page = tabs.get_mut(target).expect("checked immediately above");
                            send_frame(page, stream, frame_dir, generation, reply_tab, request_id)?;
                        }
                    }
                    ClientMessage::GetTranslationState => {
                        if tabs.get(target).is_none() {
                            write_unknown_tab_error(stream, request_id, target)?;
                            continue;
                        }
                        write_translation_state(tabs, stream, reply_tab, request_id, target)?;
                    }
                    task @ (ClientMessage::SummarizePage | ClientMessage::OrganizePage { .. }) => {
                        begin_assistant_task(
                            tabs,
                            stream,
                            reply_tab,
                            request_id,
                            target,
                            (task, None),
                            &assistant_tx,
                        )?;
                    }
                    ClientMessage::AssistantPage { context, action } => {
                        use blueice_ipc::assistant_page::AssistantPageAction;
                        let Some(page) = tabs.get_mut(target) else {
                            write_unknown_tab_error(stream, request_id, target)?;
                            continue;
                        };
                        if context.tab_id != target.as_u64()
                            || context.frame_source != blueice_ipc::shm::frame_source_id(frame_dir)
                            || context.document_generation != page.document_generation()
                        {
                            write_error(
                                stream,
                                reply_tab,
                                request_id,
                                "Assistant document is stale".into(),
                            )?;
                            continue;
                        }
                        let task = match action {
                            AssistantPageAction::Summarize => ClientMessage::SummarizePage,
                            AssistantPageAction::Organize { instruction } => {
                                ClientMessage::OrganizePage { instruction }
                            }
                            AssistantPageAction::ShowTranslation { shown } => {
                                let changed = page.set_translation_shown(shown);
                                write_translation_state(
                                    tabs, stream, reply_tab, request_id, target,
                                )?;
                                if changed {
                                    let page =
                                        tabs.get_mut(target).expect("checked immediately above");
                                    send_frame(
                                        page, stream, frame_dir, generation, reply_tab, request_id,
                                    )?;
                                }
                                continue;
                            }
                        };
                        begin_assistant_task(
                            tabs,
                            stream,
                            reply_tab,
                            request_id,
                            target,
                            (task, Some(context)),
                            &assistant_tx,
                        )?;
                    }
                    ClientMessage::SetViewport { viewport } => {
                        if tabs.get(target).is_none() {
                            write_unknown_tab_error(stream, request_id, target)?;
                            continue;
                        }
                        if let Err(message) = viewport.validate() {
                            write_error(stream, reply_tab, request_id, message)?;
                            continue;
                        }
                        let window = tabs.tab_window(target).expect("live viewport tab");
                        tabs.configure_window_viewport(window, viewport)
                            .expect("validated viewport");
                        let ids: Vec<_> = tabs.window_tabs(window).collect();
                        for id in ids {
                            send_frame(
                                tabs.get_mut(id).expect("live viewport tab"),
                                stream,
                                frame_dir,
                                generation,
                                Some(id.as_u64()),
                                request_id,
                            )?;
                        }
                    }
                    ClientMessage::SetDisplayPreferences { preferences } => {
                        if tabs.get(target).is_none() {
                            write_unknown_tab_error(stream, request_id, target)?;
                            continue;
                        }
                        tabs.set_display_preferences_all(preferences);
                        let ids: Vec<_> = tabs.ids().collect();
                        for id in ids {
                            send_frame(
                                tabs.get_mut(id).expect("live display tab"),
                                stream,
                                frame_dir,
                                generation,
                                Some(id.as_u64()),
                                request_id,
                            )?;
                        }
                    }
                    ClientMessage::GetDisplayPreferences => {
                        let Some(page) = tabs.get(target) else {
                            write_unknown_tab_error(stream, request_id, target)?;
                            continue;
                        };
                        blueice_ipc::write_server_message_with_ids(
                            stream,
                            reply_tab,
                            request_id,
                            &ServerMessage::DisplayPreferencesState(
                                page.display_preferences_state(
                                    blueice_ipc::shm::frame_source_id(frame_dir),
                                    target.as_u64(),
                                ),
                            ),
                        )?;
                    }
                    ClientMessage::SetPageZoom { zoom } => {
                        let Some(page) = tabs.get(target) else {
                            write_unknown_tab_error(stream, request_id, target)?;
                            continue;
                        };
                        if !zoom.is_finite()
                            || !(blueice_ipc::viewport::MIN_PAGE_ZOOM
                                ..=blueice_ipc::viewport::MAX_PAGE_ZOOM)
                                .contains(&zoom)
                        {
                            write_error(
                                stream,
                                reply_tab,
                                request_id,
                                "Page zoom must be between 25% and 500%".into(),
                            )?;
                            continue;
                        }
                        // Legacy sessions may have larger initial dimensions.
                        // Validate their display before opting into bounded raster.
                        let state = page.viewport_state(0, target.as_u64());
                        let display = blueice_ipc::viewport::DisplayViewport {
                            width: state.width,
                            height: state.height,
                            device_scale: state.device_scale,
                            backing_scale: state.backing_scale,
                        };
                        if let Err(message) = display.validate() {
                            write_error(stream, reply_tab, request_id, message)?;
                            continue;
                        }
                        tabs.set_page_zoom(target, zoom);
                        send_frame(
                            tabs.get_mut(target).expect("live zoom tab"),
                            stream,
                            frame_dir,
                            generation,
                            reply_tab,
                            request_id,
                        )?;
                    }
                    ClientMessage::GetViewportState => {
                        let Some(page) = tabs.get(target) else {
                            write_unknown_tab_error(stream, request_id, target)?;
                            continue;
                        };
                        blueice_ipc::write_server_message_with_ids(
                            stream,
                            reply_tab,
                            request_id,
                            &ServerMessage::ViewportState(page.viewport_state(
                                blueice_ipc::shm::frame_source_id(frame_dir),
                                target.as_u64(),
                            )),
                        )?;
                    }
                    ClientMessage::Resize { width, height } => {
                        if !(1..=4096).contains(&width) || !(1..=4096).contains(&height) {
                            write_error(
                                stream,
                                reply_tab,
                                request_id,
                                "Viewport dimensions must be between 1 and 4096".into(),
                            )?;
                            continue;
                        }
                        if tabs.get(target).is_none() {
                            write_unknown_tab_error(stream, request_id, target)?;
                            continue;
                        }
                        // Reflow all members of the addressed tab's window;
                        // other native windows keep their own environments.
                        let window = tabs.tab_window(target).expect("live resize tab");
                        tabs.resize_window(window, width as f64, height as f64);
                        let resized: Vec<TabId> = tabs.window_tabs(window).collect();
                        for id in resized {
                            let page = tabs.get_mut(id).expect("ids only yields live tabs");
                            send_frame(
                                page,
                                stream,
                                frame_dir,
                                generation,
                                Some(id.as_u64()),
                                (id == target).then_some(request_id).flatten(),
                            )?;
                        }
                    }
                    ClientMessage::Click { x, y }
                    | ClientMessage::NativeClick { x, y, .. }
                    | ClientMessage::NativeActivate { x, y, .. } => {
                        let gesture = match &msg {
                            ClientMessage::NativeActivate { gesture, .. } => Some(*gesture),
                            _ => None,
                        };
                        let native_activation = gesture.is_some();
                        if gesture == Some(0) {
                            write_error(
                                stream,
                                reply_tab,
                                request_id,
                                "Invalid native gesture".into(),
                            )?;
                            continue;
                        }
                        if let ClientMessage::NativeClick { context, .. }
                        | ClientMessage::NativeActivate { context, .. } = msg
                        {
                            let source = blueice_ipc::shm::frame_source_id(frame_dir);
                            let validation = tabs
                                .get(target)
                                .ok_or_else(|| "Unknown native click tab".to_string())
                                .and_then(|page| {
                                    page.validate_native_input_context(&context, source)
                                });
                            if let Err(message) = validation {
                                write_error(stream, reply_tab, request_id, message)?;
                                continue;
                            }
                            if !x.is_finite() || !y.is_finite() || x.abs() > 1e9 || y.abs() > 1e9 {
                                write_error(
                                    stream,
                                    reply_tab,
                                    request_id,
                                    "Invalid native click point".into(),
                                )?;
                                continue;
                            }
                        }
                        let Some((node, event_target, href)) = tabs.get(target).map(|page| {
                            (
                                page.click_target(x, y),
                                page.click_event_target(x, y)
                                    .map(|node| (node, page.document_generation())),
                                page.click(x, y),
                            )
                        }) else {
                            write_unknown_tab_error(stream, request_id, target)?;
                            continue;
                        };
                        // A BlueJS click listener (when one is configured)
                        // runs before any default action and may prevent it.
                        let mut prevented = None;
                        if let Some((event_node, clicked_generation)) = event_target {
                            let page = tabs.get_mut(target).expect("hit-tested tab is live");
                            if page.preview_pointer_focus_while_script_runs(node) {
                                // Draw the pressed target while the click still waits for the
                                // script worker. Activation and its default action stay ordered.
                                let preview = send_frame(
                                    page, stream, frame_dir, generation, reply_tab, None,
                                );
                                page.clear_pointer_focus_preview();
                                preview?;
                            }
                            match dispatch_click_before_default(
                                &mut page_script_runtime.javascript_executor,
                                tabs,
                                target,
                                event_node,
                                Some((x, y)),
                                requests.script,
                            ) {
                                Err(_) => {
                                    write_error(
                                        stream,
                                        reply_tab,
                                        request_id,
                                        "page click listener unavailable".to_string(),
                                    )?;
                                    continue;
                                }
                                Ok(result) => prevented = result,
                            }
                            let page = tabs.get_mut(target).expect("hit-tested tab is live");
                            if page.document_generation() != clicked_generation {
                                send_frame(
                                    page, stream, frame_dir, generation, reply_tab, request_id,
                                )?;
                                if native_activation {
                                    blueice_ipc::write_server_message_with_ids(
                                        stream,
                                        reply_tab,
                                        request_id,
                                        &ServerMessage::NativeActivationCompleted {
                                            gesture: gesture.expect("native gesture"),
                                            file_input: None,
                                        },
                                    )?;
                                }
                                continue;
                            }
                        }
                        let mut focus_changed = false;
                        if prevented != Some(true) {
                            focus_changed = tabs
                                .get_mut(target)
                                .expect("checked immediately above")
                                .focus_native_editor_at(node);
                            if node.is_some_and(|node| {
                                tabs.get_mut(target)
                                    .expect("checked immediately above")
                                    .apply_gatekeeper_settings_control(node)
                                    .is_some()
                            }) {
                                let page = tabs
                                    .get_mut(target)
                                    .expect("a settings control cannot close a core-owned tab");
                                send_frame(
                                    page, stream, frame_dir, generation, reply_tab, request_id,
                                )?;
                                if native_activation {
                                    blueice_ipc::write_server_message_with_ids(
                                        stream,
                                        reply_tab,
                                        request_id,
                                        &ServerMessage::NativeActivationCompleted {
                                            gesture: gesture.expect("native gesture"),
                                            file_input: None,
                                        },
                                    )?;
                                }
                                continue;
                            }
                            let native_navigation = if let Some(node) = node {
                                match tabs
                                    .get_mut(target)
                                    .expect("checked above")
                                    .native_control_activation(node)
                                {
                                    Ok(url) => url,
                                    Err(message) => {
                                        write_error(stream, reply_tab, request_id, message)?;
                                        continue;
                                    }
                                }
                            } else {
                                None
                            };
                            let kind = if native_activation && href.is_some() {
                                PendingKind::NativeLink
                            } else {
                                PendingKind::Navigate
                            };
                            if let Some(href) =
                                href.map(BrowserNavigation::from).or(native_navigation)
                            {
                                if native_activation {
                                    blueice_ipc::write_server_message_with_ids(
                                        stream,
                                        reply_tab,
                                        request_id,
                                        &ServerMessage::NativeActivationCompleted {
                                            gesture: gesture.expect("native gesture"),
                                            file_input: None,
                                        },
                                    )?;
                                }
                                begin_gated_request(
                                    tabs,
                                    stream,
                                    frame_dir,
                                    generation,
                                    reply_tab,
                                    request_id,
                                    target,
                                    href,
                                    kind,
                                    &mut pending_nav_seq,
                                    &mut downloads_refresher,
                                    &completion_tx,
                                    gatekeeper_socket,
                                    extension_events,
                                )?;
                                continue;
                            }
                        }
                        if prevented.is_some() || focus_changed || node.is_some() {
                            let page = tabs
                                .get_mut(target)
                                .expect("a click cannot close a core-owned tab");
                            send_frame(page, stream, frame_dir, generation, reply_tab, request_id)?;
                        }
                        if native_activation {
                            let source = blueice_ipc::shm::frame_source_id(frame_dir);
                            let file_input = (prevented != Some(true))
                                .then(|| {
                                    let page = tabs.get(target)?;
                                    let activated = node.map(|id| {
                                        page.native_label_activation_target(id).unwrap_or(id)
                                    })?;
                                    let mut state = page
                                        .file_input_state(
                                            activated.as_u64(),
                                            source,
                                            page.document_generation(),
                                        )
                                        .ok()?;
                                    state.context.tab_id = target.as_u64();
                                    Some(state)
                                })
                                .flatten();
                            blueice_ipc::write_server_message_with_ids(
                                stream,
                                reply_tab,
                                request_id,
                                &ServerMessage::NativeActivationCompleted {
                                    gesture: gesture.expect("native gesture"),
                                    file_input,
                                },
                            )?;
                        }
                    }
                    ClientMessage::Scroll { .. } | ClientMessage::ScrollTo { .. } => match tabs
                        .get_mut(target)
                    {
                        Some(page) => {
                            match msg {
                                ClientMessage::Scroll { delta_y } => page.scroll_by(delta_y),
                                ClientMessage::ScrollTo { y } => page.scroll_to(y),
                                _ => unreachable!(),
                            }
                            send_frame(page, stream, frame_dir, generation, reply_tab, request_id)?;
                        }
                        None => write_unknown_tab_error(stream, request_id, target)?,
                    },
                    ClientMessage::InsertText { text } => {
                        let changed = match tabs.get_mut(target) {
                            Some(page) => page.insert_focused_text(&text),
                            None => {
                                write_unknown_tab_error(stream, request_id, target)?;
                                continue;
                            }
                        };
                        if changed {
                            let page = tabs
                                .get_mut(target)
                                .expect("a text edit cannot close a core-owned tab");
                            send_frame(page, stream, frame_dir, generation, reply_tab, request_id)?;
                        }
                    }
                    ClientMessage::DeleteBackward => {
                        let changed = match tabs.get_mut(target) {
                            Some(page) => page.delete_focused_text_backward(),
                            None => {
                                write_unknown_tab_error(stream, request_id, target)?;
                                continue;
                            }
                        };
                        if changed {
                            let page = tabs
                                .get_mut(target)
                                .expect("a text edit cannot close a core-owned tab");
                            send_frame(page, stream, frame_dir, generation, reply_tab, request_id)?;
                        }
                    }
                    ClientMessage::FileInput(action) => {
                        use blueice_ipc::file_input::FileInputAction;
                        let source = shm::frame_source_id(frame_dir);
                        let mut dispatched = false;
                        let selection = match &action {
                            FileInputAction::Set { context, .. } => Some((
                                *context,
                                vec![
                                    blueice_ipc::page_host::PageHostFileSelectionEvent::Input,
                                    blueice_ipc::page_host::PageHostFileSelectionEvent::Change,
                                ],
                            )),
                            FileInputAction::Cancel { context } => Some((
                                *context,
                                vec![blueice_ipc::page_host::PageHostFileSelectionEvent::Cancel],
                            )),
                            _ => None,
                        };
                        let mut result = match action {
                            FileInputAction::Prepare {
                                frame_source,
                                document_generation,
                                node_id,
                            } => {
                                let available = frame_source == source
                                    && tabs.get(target).is_some_and(|page| {
                                        page.file_input_state(node_id, source, document_generation)
                                            .is_ok()
                                    });
                                if !available {
                                    Err("File control is stale or unavailable".into())
                                } else {
                                    dispatched = true;
                                    match dispatch_click_before_default(
                                        &mut page_script_runtime.javascript_executor,
                                        tabs,
                                        target,
                                        NodeId::from_u64(node_id),
                                        None,
                                        requests.script,
                                    ) {
                                        Ok(Some(true)) => {
                                            Err("File selection was cancelled by the page".into())
                                        }
                                        Err(_) => {
                                            Err("Page activation listener unavailable".into())
                                        }
                                        Ok(_) => {
                                            let page = tabs
                                                .get_mut(target)
                                                .expect("activation retains tab");
                                            page.file_input_state(
                                                node_id,
                                                source,
                                                document_generation,
                                            )
                                            .inspect(
                                                |_| {
                                                    page.native_focus_at(Some(NodeId::from_u64(
                                                        node_id,
                                                    )));
                                                },
                                            )
                                        }
                                    }
                                }
                            }
                            FileInputAction::Set { context, .. }
                            | FileInputAction::Cancel { context }
                            | FileInputAction::Validate { context }
                                if context.tab_id != target.as_u64() =>
                            {
                                Err("File selection belongs to another tab".into())
                            }
                            FileInputAction::Set { context, files } => tabs
                                .get_mut(target)
                                .ok_or_else(|| "Unknown file tab".to_string())
                                .and_then(|page| page.set_file_input(&context, source, files)),
                            FileInputAction::Cancel { context }
                            | FileInputAction::Validate { context } => tabs
                                .get(target)
                                .ok_or_else(|| "Unknown file tab".to_string())
                                .and_then(|page| page.validate_file_input(&context, source)),
                        };
                        if result.is_ok() {
                            if let Some((context, events)) = selection {
                                for event in events {
                                    dispatched = true;
                                    if let Some(executor) =
                                        page_script_runtime.javascript_executor.as_deref_mut()
                                    {
                                        if executor
                                            .dispatch_file_selection_serving_script(
                                                tabs,
                                                target,
                                                context.node_id,
                                                event,
                                                requests.script,
                                            )
                                            .is_err()
                                        {
                                            result =
                                                Err("Page selection listener unavailable".into());
                                            break;
                                        }
                                    }
                                }
                                if result.is_ok() {
                                    if let Some(executor) =
                                        page_script_runtime.javascript_executor.as_deref_mut()
                                    {
                                        if executor
                                            .flush_browser_tasks_serving_script(
                                                tabs,
                                                target,
                                                requests.script,
                                            )
                                            .is_err()
                                        {
                                            result = Err("Page file reading unavailable".into());
                                        }
                                    }
                                }
                                if result.is_ok() {
                                    result = tabs
                                        .get(target)
                                        .ok_or_else(|| {
                                            "File tab is no longer available".to_string()
                                        })
                                        .and_then(|page| {
                                            page.file_input_state(
                                                context.node_id,
                                                source,
                                                context.document_generation,
                                            )
                                        });
                                }
                            }
                        }
                        match result {
                            Ok(mut state) => {
                                state.context.tab_id = target.as_u64();
                                let page = tabs.get_mut(target).expect("file reply retains tab");
                                send_frame(
                                    page, stream, frame_dir, generation, reply_tab, request_id,
                                )?;
                                blueice_ipc::write_server_message_with_ids(
                                    stream,
                                    reply_tab,
                                    request_id,
                                    &ServerMessage::FileInputState(state),
                                )?;
                            }
                            Err(message) => {
                                if dispatched {
                                    if let Some(page) = tabs.get_mut(target) {
                                        send_frame(
                                            page, stream, frame_dir, generation, reply_tab,
                                            request_id,
                                        )?;
                                    }
                                }
                                write_error(stream, reply_tab, request_id, message)?;
                            }
                        }
                    }
                    ClientMessage::AccessibilityAcknowledge { delivery } => {
                        let Some(page) = tabs.get_mut(target) else {
                            write_unknown_tab_error(stream, request_id, target)?;
                            continue;
                        };
                        let source = blueice_ipc::shm::frame_source_id(frame_dir);
                        match page.accessibility_acknowledge(&delivery, source) {
                            Ok(reply) => blueice_ipc::write_server_message_with_ids(
                                stream,
                                reply_tab,
                                request_id,
                                &ServerMessage::AccessibilityAcknowledged(reply),
                            )?,
                            Err(message) => write_error(stream, reply_tab, request_id, message)?,
                        }
                    }
                    ClientMessage::AccessibilityReveal { mut context } => {
                        let Some(page) = tabs.get_mut(target) else {
                            write_unknown_tab_error(stream, request_id, target)?;
                            continue;
                        };
                        let source = blueice_ipc::shm::frame_source_id(frame_dir);
                        match page.accessibility_reveal(&context, source) {
                            Ok(bounds) => {
                                send_frame(
                                    page, stream, frame_dir, generation, reply_tab, request_id,
                                )?;
                                context.frame_generation = page.frame_generation();
                                blueice_ipc::write_server_message_with_ids(
                                    stream,
                                    reply_tab,
                                    request_id,
                                    &ServerMessage::AccessibilityRevealed(
                                        blueice_ipc::accessibility::AccessibilityRevealReply {
                                            context,
                                            bounds,
                                        },
                                    ),
                                )?;
                            }
                            Err(message) => write_error(stream, reply_tab, request_id, message)?,
                        }
                    }
                    ClientMessage::AccessibilityText { context, action } => {
                        let source = blueice_ipc::shm::frame_source_id(frame_dir);
                        let Some(page) = tabs.get_mut(target) else {
                            write_unknown_tab_error(stream, request_id, target)?;
                            continue;
                        };
                        match page.accessibility_text(&context, source, action) {
                            Ok((changed, result)) => {
                                if changed {
                                    send_frame(
                                        page, stream, frame_dir, generation, reply_tab, request_id,
                                    )?;
                                }
                                let reply = page.accessibility_text_reply(context, result);
                                blueice_ipc::write_server_message_with_ids(
                                    stream,
                                    reply_tab,
                                    request_id,
                                    &ServerMessage::AccessibilityTextState(reply),
                                )?;
                            }
                            Err(message) => write_error(stream, reply_tab, request_id, message)?,
                        }
                    }
                    ClientMessage::Print(action) => {
                        match print_jobs.handle(tabs, target, frame_dir, action) {
                            Ok(state) => blueice_ipc::write_server_message_with_ids(
                                stream,
                                reply_tab,
                                request_id,
                                &ServerMessage::PrintState(state),
                            )?,
                            Err(message) => write_error(stream, reply_tab, request_id, message)?,
                        }
                    }
                    ClientMessage::GetContextMenu {
                        tab_id,
                        frame_source,
                        frame_generation,
                        x,
                        y,
                    } => {
                        let source = blueice_ipc::shm::frame_source_id(frame_dir);
                        let Some(page) = tabs.get_mut(target) else {
                            write_unknown_tab_error(stream, request_id, target)?;
                            continue;
                        };
                        if tab_id != target.as_u64()
                            || frame_source != source
                            || frame_generation != page.frame_generation()
                            || !page.validate_menu_point(x, y)
                        {
                            write_error(
                                stream,
                                reply_tab,
                                request_id,
                                "Context menu frame is stale or outside the viewport".into(),
                            )?;
                            continue;
                        }
                        if page.prepare_context_menu(x, y) {
                            send_frame(page, stream, frame_dir, generation, reply_tab, request_id)?;
                        }
                        blueice_ipc::write_server_message_with_ids(
                            stream,
                            reply_tab,
                            request_id,
                            &ServerMessage::ContextMenu(page.context_menu_state(
                                source,
                                target.as_u64(),
                                x,
                                y,
                            )),
                        )?;
                    }
                    ClientMessage::ContextMenuLink { context, action } => {
                        use blueice_ipc::context_menu::ContextMenuLinkAction;
                        let Some(page) = tabs.get(target) else {
                            write_unknown_tab_error(stream, request_id, target)?;
                            continue;
                        };
                        if context.tab_id != target.as_u64()
                            || context.frame_source != blueice_ipc::shm::frame_source_id(frame_dir)
                            || context.document_generation != page.document_generation()
                            || context.frame_generation != page.frame_generation()
                            || !page.validate_menu_point(context.x, context.y)
                        {
                            write_error(
                                stream,
                                reply_tab,
                                request_id,
                                "Context menu is stale".into(),
                            )?;
                            continue;
                        }
                        let Some(url) = page.menu_link(context.x, context.y) else {
                            write_error(
                                stream,
                                reply_tab,
                                request_id,
                                "Context menu has no supported link".into(),
                            )?;
                            continue;
                        };
                        match action {
                            ContextMenuLinkAction::Copy => {
                                blueice_ipc::write_server_message_with_ids(
                                    stream,
                                    reply_tab,
                                    request_id,
                                    &ServerMessage::ContextMenuLink { context, url },
                                )?
                            }
                            ContextMenuLinkAction::Open => begin_gated_navigation(
                                tabs,
                                stream,
                                frame_dir,
                                generation,
                                reply_tab,
                                request_id,
                                target,
                                url,
                                PendingKind::Navigate,
                                &mut pending_nav_seq,
                                &mut downloads_refresher,
                                &completion_tx,
                                gatekeeper_socket,
                                extension_events,
                            )?,
                            ContextMenuLinkAction::OpenInNewTab => {
                                let window = tabs.tab_window(target).expect("live context tab");
                                handle_open_tab(
                                    tabs,
                                    stream,
                                    frame_dir,
                                    generation,
                                    request_id,
                                    Some(url),
                                    window,
                                    &mut pending_nav_seq,
                                    &mut downloads_refresher,
                                    &completion_tx,
                                    gatekeeper_socket,
                                    extension_events,
                                )?
                            }
                        }
                    }
                    ClientMessage::Find {
                        tab_id,
                        frame_source,
                        document_generation,
                        action,
                    } => {
                        let source = blueice_ipc::shm::frame_source_id(frame_dir);
                        let Some(page) = tabs.get_mut(target) else {
                            write_unknown_tab_error(stream, request_id, target)?;
                            continue;
                        };
                        if tab_id != target.as_u64()
                            || frame_source != source
                            || document_generation != page.document_generation()
                        {
                            write_error(
                                stream,
                                reply_tab,
                                request_id,
                                "Find context is stale".into(),
                            )?;
                            continue;
                        }
                        match page.find_action(action) {
                            Ok(()) => {
                                send_frame(
                                    page, stream, frame_dir, generation, reply_tab, request_id,
                                )?;
                                let state = page.find_state(source, target.as_u64());
                                blueice_ipc::write_server_message_with_ids(
                                    stream,
                                    reply_tab,
                                    request_id,
                                    &ServerMessage::FindState(state),
                                )?;
                            }
                            Err(message) => write_error(stream, reply_tab, request_id, message)?,
                        }
                    }
                    ClientMessage::GetFindState => match tabs.get(target) {
                        Some(page) => blueice_ipc::write_server_message_with_ids(
                            stream,
                            reply_tab,
                            request_id,
                            &ServerMessage::FindState(page.find_state(
                                blueice_ipc::shm::frame_source_id(frame_dir),
                                target.as_u64(),
                            )),
                        )?,
                        None => write_unknown_tab_error(stream, request_id, target)?,
                    },
                    ClientMessage::GetTextInputState => match tabs.get(target) {
                        Some(page) => {
                            let mut state = page.native_text_input_state(
                                blueice_ipc::shm::frame_source_id(frame_dir),
                            );
                            state.tab_id = target.as_u64();
                            blueice_ipc::write_server_message_with_ids(
                                stream,
                                reply_tab,
                                request_id,
                                &ServerMessage::TextInputState(state),
                            )?;
                        }
                        None => write_unknown_tab_error(stream, request_id, target)?,
                    },
                    ClientMessage::TextInput { context, action } => {
                        let source = blueice_ipc::shm::frame_source_id(frame_dir);
                        let Some(page) = tabs.get(target) else {
                            write_unknown_tab_error(stream, request_id, target)?;
                            continue;
                        };
                        if let Err(message) = page.validate_native_input_context(&context, source) {
                            write_error(stream, reply_tab, request_id, message)?;
                            continue;
                        }
                        let activation = page.native_key_activation(&action);
                        let document = page.document_generation();
                        let href = activation.and_then(|node| page.native_activation_link(node));
                        let prevented = if let Some(node) = activation {
                            match dispatch_click_before_default(
                                &mut page_script_runtime.javascript_executor,
                                tabs,
                                target,
                                node,
                                None,
                                requests.script,
                            ) {
                                Ok(prevented) => prevented == Some(true),
                                Err(_) => {
                                    write_error(
                                        stream,
                                        reply_tab,
                                        request_id,
                                        "page activation listener unavailable".into(),
                                    )?;
                                    continue;
                                }
                            }
                        } else {
                            false
                        };
                        let page = tabs
                            .get_mut(target)
                            .expect("activation retains its tab owner");
                        let mut navigation = None;
                        let implicit_form = activation
                            .is_none()
                            .then(|| page.native_implicit_form(&action))
                            .flatten();
                        let result = if page.document_generation() != document || prevented {
                            Ok(true)
                        } else {
                            page.native_text_input(&context, source, action)
                                .and_then(|changed| {
                                    if let Some(node) = activation {
                                        if page.apply_gatekeeper_settings_control(node).is_none() {
                                            navigation = href
                                                .map(BrowserNavigation::from)
                                                .or(page.native_control_activation(node)?);
                                        }
                                        Ok(true)
                                    } else {
                                        if let Some(form) = implicit_form {
                                            navigation = Some(
                                                page.prepare_native_form_submission(form, None)?,
                                            );
                                        }
                                        Ok(changed)
                                    }
                                })
                        };
                        match result {
                            Ok(changed) => {
                                if changed {
                                    send_frame(
                                        page, stream, frame_dir, generation, reply_tab, request_id,
                                    )?;
                                }
                                let mut state = page.native_text_input_state(source);
                                state.tab_id = target.as_u64();
                                blueice_ipc::write_server_message_with_ids(
                                    stream,
                                    reply_tab,
                                    request_id,
                                    &ServerMessage::TextInputState(state),
                                )?;
                                if let Some(url) = navigation {
                                    begin_gated_request(
                                        tabs,
                                        stream,
                                        frame_dir,
                                        generation,
                                        reply_tab,
                                        request_id,
                                        target,
                                        url,
                                        PendingKind::Navigate,
                                        &mut pending_nav_seq,
                                        &mut downloads_refresher,
                                        &completion_tx,
                                        gatekeeper_socket,
                                        extension_events,
                                    )?;
                                }
                            }
                            Err(message) => write_error(stream, reply_tab, request_id, message)?,
                        }
                    }
                    ClientMessage::Hover { x, y } => {
                        if let Some(page) = tabs.get_mut(target) {
                            page.hover_at(x, y);
                        } else {
                            write_unknown_tab_error(stream, request_id, target)?;
                        }
                    }
                    ClientMessage::NativeHover {
                        context,
                        frame_generation,
                        point,
                    } => {
                        let source = blueice_ipc::shm::frame_source_id(frame_dir);
                        let Some(page) = tabs.get_mut(target) else {
                            write_unknown_tab_error(stream, request_id, target)?;
                            continue;
                        };
                        if let Err(message) = page.validate_native_hover_context(&context, source) {
                            write_error(stream, reply_tab, request_id, message)?;
                            continue;
                        }
                        if point.is_some_and(|point| {
                            frame_generation != page.frame_generation()
                                || !page.validate_menu_point(point.x, point.y)
                        }) {
                            write_error(
                                stream,
                                reply_tab,
                                request_id,
                                "Native hover frame is stale or outside the viewport".into(),
                            )?;
                            continue;
                        }
                        if let Some(point) = point {
                            page.hover_at(point.x, point.y);
                        } else {
                            page.clear_hover();
                        }
                    }
                    ClientMessage::NativeDrag {
                        context,
                        frame_generation,
                        action,
                        mouse,
                    } => {
                        let source = blueice_ipc::shm::frame_source_id(frame_dir);
                        let previous_visual = tabs
                            .get(target)
                            .map(|page| (page.render(), page.scroll_y()));
                        let outcome = native_drag::handle_native_drag(
                            tabs,
                            target,
                            source,
                            &context,
                            frame_generation,
                            action,
                            mouse,
                            &mut page_script_runtime.javascript_executor,
                            requests.script,
                        );
                        if let Some(page) = tabs.get_mut(target).filter(|page| {
                            previous_visual.as_ref().is_some_and(|(paint, scroll)| {
                                paint != &page.render() || *scroll != page.scroll_y()
                            })
                        }) {
                            send_frame(page, stream, frame_dir, generation, reply_tab, request_id)?;
                        }
                        match outcome {
                            Ok(mut state) => {
                                state.frame_generation = tabs
                                    .get(target)
                                    .expect("a successful native drag retains its tab")
                                    .frame_generation();
                                blueice_ipc::write_server_message_with_ids(
                                    stream,
                                    reply_tab,
                                    request_id,
                                    &ServerMessage::NativeDragState(state),
                                )?;
                            }
                            Err(message) => write_error(stream, reply_tab, request_id, message)?,
                        }
                    }
                    ClientMessage::GetRepresentation => match tabs.get_mut(target) {
                        Some(page) => {
                            reply_representation(
                                page, stream, frame_dir, target, reply_tab, request_id,
                            )?;
                        }
                        None => write_unknown_tab_error(stream, request_id, target)?,
                    },
                    ClientMessage::GetDom => match tabs.get_mut(target) {
                        Some(page) => blueice_ipc::write_server_message_with_ids(
                            stream,
                            reply_tab,
                            request_id,
                            &ServerMessage::Dom(page.dom_dump()),
                        )?,
                        None => write_unknown_tab_error(stream, request_id, target)?,
                    },
                    ClientMessage::GetBlueTsScriptReports => match tabs.get(target) {
                        Some(_) => {
                            if let Some(executor) =
                                page_script_runtime.inline_page_executor.as_deref_mut()
                            {
                                blueice_ipc::write_server_message_with_ids(
                                    stream,
                                    reply_tab,
                                    request_id,
                                    &ServerMessage::BlueTsScriptReports(inline_execution_reports(
                                        executor.drain_reports_for_tab(target),
                                    )),
                                )?;
                            } else if let Some(executor) =
                                page_script_runtime.javascript_executor.as_deref_mut()
                            {
                                if executor.supports_blue_ts_page_execution() {
                                    blueice_ipc::write_server_message_with_ids(
                                        stream,
                                        reply_tab,
                                        request_id,
                                        &ServerMessage::BlueTsScriptReports(
                                            child_blue_ts_execution_reports(
                                                executor.drain_blue_ts_reports_for_tab(target),
                                            ),
                                        ),
                                    )?;
                                } else {
                                    write_error(
                                        stream,
                                        reply_tab,
                                        request_id,
                                        "inline BlueTS execution is not enabled".to_string(),
                                    )?;
                                }
                            } else {
                                write_error(
                                    stream,
                                    reply_tab,
                                    request_id,
                                    "inline BlueTS execution is not enabled".to_string(),
                                )?;
                            }
                        }
                        None => write_unknown_tab_error(stream, request_id, target)?,
                    },
                    ClientMessage::GetConsoleMessages => {
                        if tabs.get(target).is_none() {
                            write_unknown_tab_error(stream, request_id, target)?;
                        } else {
                            let result = page_script_runtime
                                .javascript_executor
                                .as_deref_mut()
                                .ok_or_else(|| io::Error::other("Page console is unavailable"))
                                .and_then(|executor| executor.drain_console(tabs, target));
                            match result {
                                Ok(messages) => blueice_ipc::write_server_message_with_ids(
                                    stream,
                                    reply_tab,
                                    request_id,
                                    &ServerMessage::ConsoleMessages(messages),
                                )?,
                                Err(_) => write_error(
                                    stream,
                                    reply_tab,
                                    request_id,
                                    "Page console is unavailable".into(),
                                )?,
                            }
                        }
                    }
                    ClientMessage::GetBlueJsScriptReports => match tabs.get(target) {
                        Some(_) => match page_script_runtime.javascript_executor.as_deref_mut() {
                            Some(executor) => blueice_ipc::write_server_message_with_ids(
                                stream,
                                reply_tab,
                                request_id,
                                &ServerMessage::BlueJsScriptReports(
                                    inline_javascript_execution_reports(
                                        executor.drain_reports_for_tab(target),
                                    ),
                                ),
                            )?,
                            None => write_error(
                                stream,
                                reply_tab,
                                request_id,
                                "inline JavaScript execution is not enabled".to_string(),
                            )?,
                        },
                        None => write_unknown_tab_error(stream, request_id, target)?,
                    },
                    ClientMessage::ActOn { id, action } => {
                        if tabs.get(target).is_none() {
                            write_unknown_tab_error(stream, request_id, target)?;
                            continue;
                        }
                        let node = NodeId::from_u64(id);
                        let is_click = matches!(&action, NodeAction::Click);
                        let clicked_generation = if is_click {
                            tabs.get(target).map(Page::document_generation)
                        } else {
                            None
                        };
                        // A click listener (when configured) runs before the
                        // default action and may prevent it.
                        let dispatch = if is_click {
                            tabs.get(target)
                                .and_then(|page| page.event_element_target(node))
                                .map(|event_node| {
                                    dispatch_click_before_default(
                                        &mut page_script_runtime.javascript_executor,
                                        tabs,
                                        target,
                                        event_node,
                                        None,
                                        requests.script,
                                    )
                                })
                        } else {
                            None
                        };
                        if matches!(dispatch, Some(Err(_))) {
                            write_error(
                                stream,
                                reply_tab,
                                request_id,
                                "page click listener unavailable".to_string(),
                            )?;
                            continue;
                        }
                        let prevented = dispatch.and_then(Result::ok).flatten();
                        let page = tabs
                            .get_mut(target)
                            .expect("a click listener cannot close a core-owned tab");
                        if is_click
                            && (clicked_generation != Some(page.document_generation())
                                || prevented == Some(true))
                        {
                            send_frame(page, stream, frame_dir, generation, reply_tab, request_id)?;
                            continue;
                        }
                        let href = page.act(node, action);
                        if is_click {
                            if tabs
                                .get_mut(target)
                                .expect("checked immediately above")
                                .apply_gatekeeper_settings_control(node)
                                .is_some()
                            {
                                let page = tabs
                                    .get_mut(target)
                                    .expect("a settings control cannot close a core-owned tab");
                                send_frame(
                                    page, stream, frame_dir, generation, reply_tab, request_id,
                                )?;
                                continue;
                            }
                            let native_navigation = match tabs
                                .get_mut(target)
                                .expect("checked immediately above")
                                .native_control_activation(node)
                            {
                                Ok(url) => url,
                                Err(message) => {
                                    write_error(stream, reply_tab, request_id, message)?;
                                    continue;
                                }
                            };
                            if let Some(href) =
                                href.map(BrowserNavigation::from).or(native_navigation)
                            {
                                begin_gated_request(
                                    tabs,
                                    stream,
                                    frame_dir,
                                    generation,
                                    reply_tab,
                                    request_id,
                                    target,
                                    href,
                                    PendingKind::Navigate,
                                    &mut pending_nav_seq,
                                    &mut downloads_refresher,
                                    &completion_tx,
                                    gatekeeper_socket,
                                    extension_events,
                                )?;
                                continue;
                            }
                            if prevented.is_some()
                                || tabs
                                    .get(target)
                                    .is_some_and(|page| page.native_focusable(node))
                            {
                                let page = tabs
                                    .get_mut(target)
                                    .expect("a click listener cannot close a core-owned tab");
                                send_frame(
                                    page, stream, frame_dir, generation, reply_tab, request_id,
                                )?;
                            } else if request_id.is_some() {
                                // A tagged click must complete even when it did
                                // not navigate, run a listener, or repaint.
                                let page = tabs
                                    .get(target)
                                    .expect("the action cannot close a core-owned tab");
                                reply_representation(
                                    page, stream, frame_dir, target, reply_tab, request_id,
                                )?;
                            }
                        } else {
                            send_frame(page, stream, frame_dir, generation, reply_tab, request_id)?;
                        }
                    }
                    ClientMessage::Highlight { id } => match tabs.get_mut(target) {
                        Some(page) => {
                            page.set_highlight(id.map(NodeId::from_u64));
                            send_frame(page, stream, frame_dir, generation, reply_tab, request_id)?;
                        }
                        None => write_unknown_tab_error(stream, request_id, target)?,
                    },
                    ClientMessage::Window(action) => {
                        use blueice_ipc::windows::WindowAction;
                        tabs.enable_native_windows();
                        if let WindowAction::OpenTab { window_id, url } = action {
                            handle_open_tab(
                                tabs,
                                stream,
                                frame_dir,
                                generation,
                                request_id,
                                url,
                                crate::WindowId::from_u64(window_id),
                                &mut pending_nav_seq,
                                &mut downloads_refresher,
                                &completion_tx,
                                gatekeeper_socket,
                                extension_events,
                            )?;
                        } else {
                            windows::handle_window_action(
                                tabs, stream, frame_dir, generation, request_id, target, action,
                            )?;
                        }
                    }
                    ClientMessage::OpenTab { url } => handle_open_tab(
                        tabs,
                        stream,
                        frame_dir,
                        generation,
                        request_id,
                        url,
                        crate::WindowId::from_u64(1),
                        &mut pending_nav_seq,
                        &mut downloads_refresher,
                        &completion_tx,
                        gatekeeper_socket,
                        extension_events,
                    )?,
                    ClientMessage::CloseTab => {
                        pending_resubmissions.remove(&target);
                        let window = tabs.tab_window(target);
                        if tabs.close_tab(target) {
                            if let Some(window) = window {
                                windows::write_window_state(
                                    tabs,
                                    stream,
                                    None,
                                    blueice_ipc::windows::WindowEvent::TabClosed {
                                        tab_id: target.as_u64(),
                                        window_id: window.as_u64(),
                                    },
                                )?;
                            }
                            blueice_ipc::write_server_message_with_ids(
                                stream,
                                reply_tab,
                                request_id,
                                &ServerMessage::TabClosed {
                                    tab_id: target.as_u64(),
                                },
                            )?;
                            if extension_popup
                                .as_ref()
                                .is_some_and(|(_, popup, _)| popup.tab_id == target.as_u64())
                            {
                                extension_popup = None;
                                blueice_ipc::write_server_message_with_ids(
                                    stream,
                                    None,
                                    None,
                                    &ServerMessage::ExtensionPopup { popup: None },
                                )?;
                            }
                        } else {
                            write_unknown_tab_error(stream, request_id, target)?;
                        }
                    }
                    ClientMessage::ListTabs => {
                        let summaries: Vec<TabSummary> = tabs
                            .ids()
                            .filter(|&id| {
                                context_scope
                                    .is_none_or(|context| tabs.tab_context(id) == Some(context))
                            })
                            .map(|id| TabSummary {
                                id: id.as_u64(),
                                url: tabs.get(id).and_then(Page::url).map(str::to_string),
                                group_id: tabs.tab_group(id).map(GroupId::as_u64),
                            })
                            .collect();
                        blueice_ipc::write_server_message_with_id(
                            stream,
                            request_id,
                            &ServerMessage::Tabs(summaries),
                        )?;
                    }
                    ClientMessage::CreateTabGroup { name, color } => {
                        let name = match validate_group_name(name) {
                            Ok(name) => name,
                            Err(message) => {
                                write_error(stream, None, request_id, message)?;
                                continue;
                            }
                        };
                        let color = match validate_group_color(color) {
                            Ok(color) => color,
                            Err(message) => {
                                write_error(stream, None, request_id, message)?;
                                continue;
                            }
                        };
                        let context =
                            context_scope.unwrap_or_else(|| crate::BrowserContextId::from_u64(1));
                        let id = match tabs.create_group_in_context(context, name, color) {
                            Ok(id) => id,
                            Err(message) => {
                                write_error(stream, None, request_id, message)?;
                                continue;
                            }
                        };
                        contexts::write_context_state(
                            tabs,
                            stream,
                            None,
                            blueice_ipc::browser_contexts::ContextEvent::Snapshot,
                        )?;
                        let summary = tab_group_summary(
                            tabs.group(id).expect("a just-created group is live"),
                        );
                        blueice_ipc::write_server_message_with_id(
                            stream,
                            request_id,
                            &ServerMessage::TabGroupCreated(summary),
                        )?;
                    }
                    ClientMessage::SetTabGroup { group_id } => {
                        if tabs.get(target).is_none() {
                            write_unknown_tab_error(stream, request_id, target)?;
                            continue;
                        }
                        let group_id = group_id.map(GroupId::from_u64);
                        if let Some(group_id) = group_id {
                            if tabs.group(group_id).is_none() {
                                write_error(
                                    stream,
                                    reply_tab,
                                    request_id,
                                    format!("unknown tab group {}", group_id.as_u64()),
                                )?;
                                continue;
                            }
                        }
                        if let Err(message) = tabs.assign_tab_group(target, group_id) {
                            write_error(stream, reply_tab, request_id, message)?;
                            continue;
                        }
                        windows::write_window_state(
                            tabs,
                            stream,
                            None,
                            blueice_ipc::windows::WindowEvent::Snapshot,
                        )?;
                        blueice_ipc::write_server_message_with_ids(
                            stream,
                            reply_tab,
                            request_id,
                            &ServerMessage::TabGroupAssigned {
                                tab_id: target.as_u64(),
                                group_id: group_id.map(GroupId::as_u64),
                            },
                        )?;
                    }
                    ClientMessage::RenameTabGroup { group_id, name } => {
                        let id = GroupId::from_u64(group_id);
                        if tabs.group(id).is_none() {
                            write_error(
                                stream,
                                None,
                                request_id,
                                format!("unknown tab group {group_id}"),
                            )?;
                            continue;
                        }
                        let name = match validate_group_name(name) {
                            Ok(name) => name,
                            Err(message) => {
                                write_error(stream, None, request_id, message)?;
                                continue;
                            }
                        };
                        tabs.rename_group(id, name);
                        contexts::write_context_state(
                            tabs,
                            stream,
                            None,
                            blueice_ipc::browser_contexts::ContextEvent::Snapshot,
                        )?;
                        let summary =
                            tab_group_summary(tabs.group(id).expect("group remains live"));
                        blueice_ipc::write_server_message_with_id(
                            stream,
                            request_id,
                            &ServerMessage::TabGroupUpdated(summary),
                        )?;
                    }
                    ClientMessage::SetTabGroupColor { group_id, color } => {
                        let id = GroupId::from_u64(group_id);
                        if tabs.group(id).is_none() {
                            write_error(
                                stream,
                                None,
                                request_id,
                                format!("unknown tab group {group_id}"),
                            )?;
                            continue;
                        }
                        let color = match validate_group_color(color) {
                            Ok(color) => color,
                            Err(message) => {
                                write_error(stream, None, request_id, message)?;
                                continue;
                            }
                        };
                        tabs.set_group_color(id, color);
                        contexts::write_context_state(
                            tabs,
                            stream,
                            None,
                            blueice_ipc::browser_contexts::ContextEvent::Snapshot,
                        )?;
                        let summary =
                            tab_group_summary(tabs.group(id).expect("group remains live"));
                        blueice_ipc::write_server_message_with_id(
                            stream,
                            request_id,
                            &ServerMessage::TabGroupUpdated(summary),
                        )?;
                    }
                    ClientMessage::SetTabGroupCollapsed {
                        group_id,
                        collapsed,
                    } => {
                        let id = GroupId::from_u64(group_id);
                        if tabs.group(id).is_none() {
                            write_error(
                                stream,
                                None,
                                request_id,
                                format!("unknown tab group {group_id}"),
                            )?;
                            continue;
                        }
                        tabs.set_group_collapsed(id, collapsed);
                        contexts::write_context_state(
                            tabs,
                            stream,
                            None,
                            blueice_ipc::browser_contexts::ContextEvent::Snapshot,
                        )?;
                        let summary =
                            tab_group_summary(tabs.group(id).expect("group remains live"));
                        blueice_ipc::write_server_message_with_id(
                            stream,
                            request_id,
                            &ServerMessage::TabGroupUpdated(summary),
                        )?;
                    }
                    ClientMessage::CloseTabGroup { group_id } => {
                        let id = GroupId::from_u64(group_id);
                        if !tabs.close_group(id) {
                            write_error(
                                stream,
                                None,
                                request_id,
                                format!("unknown tab group {group_id}"),
                            )?;
                            continue;
                        }
                        blueice_ipc::write_server_message_with_id(
                            stream,
                            request_id,
                            &ServerMessage::TabGroupClosed { group_id },
                        )?;
                        windows::write_window_state(
                            tabs,
                            stream,
                            None,
                            blueice_ipc::windows::WindowEvent::Snapshot,
                        )?;
                    }
                    ClientMessage::ListTabGroups => {
                        let groups = tabs
                            .context_groups(
                                context_scope
                                    .unwrap_or_else(|| crate::BrowserContextId::from_u64(1)),
                            )
                            .map(tab_group_summary)
                            .collect();
                        blueice_ipc::write_server_message_with_id(
                            stream,
                            request_id,
                            &ServerMessage::TabGroups(groups),
                        )?;
                    }
                    ClientMessage::GetExtensionToolbar => {
                        blueice_ipc::write_server_message_with_ids(
                            stream,
                            None,
                            request_id,
                            &ServerMessage::ExtensionToolbar {
                                label: extension_toolbar
                                    .as_ref()
                                    .map(|(_, label, _)| label.clone()),
                            },
                        )?;
                    }
                    ClientMessage::ActivateExtensionToolbar => {
                        #[allow(clippy::unnecessary_unwrap)]
                        let result = if extension_toolbar.is_none() {
                            Err("no extension toolbar button is installed".to_string())
                        } else if tabs.get(target).is_none() {
                            Err(format!("unknown tab {}", target.as_u64()))
                        } else if let Some(events) = extension_events {
                            events
                                .try_send(ExtensionRuntimeEvent::ToolbarActivated {
                                    tab_id: target.as_u64(),
                                    grant_generation: extension_toolbar.as_ref().unwrap().2,
                                })
                                .map_err(|_| "extension event queue is unavailable".to_string())
                        } else {
                            Err("the extension runtime is unavailable".to_string())
                        };
                        if let Err(message) = result {
                            blueice_ipc::write_server_message_with_ids(
                                stream,
                                reply_tab,
                                request_id,
                                &ServerMessage::Error { message },
                            )?;
                        }
                    }
                    ClientMessage::GetExtensionPopup => {
                        blueice_ipc::write_server_message_with_ids(
                            stream,
                            None,
                            request_id,
                            &ServerMessage::ExtensionPopup {
                                popup: extension_popup.as_ref().map(|(_, popup, _)| popup.clone()),
                            },
                        )?;
                    }
                    ClientMessage::DismissExtensionPopup => {
                        if extension_popup
                            .as_ref()
                            .is_some_and(|(_, popup, _)| popup.tab_id == target.as_u64())
                        {
                            extension_popup = None;
                            blueice_ipc::write_server_message_with_ids(
                                stream,
                                None,
                                None,
                                &ServerMessage::ExtensionPopup { popup: None },
                            )?;
                        }
                    }
                    ClientMessage::ActivateExtensionPopupAction { popup_id } => {
                        let valid_popup = extension_popup.as_ref().is_some_and(|(_, popup, _)| {
                            popup.id != 0
                                && popup.id == popup_id
                                && popup.tab_id == target.as_u64()
                                && popup.action_label.is_some()
                        });
                        let result = if !valid_popup || tabs.get(target).is_none() {
                            Err("no matching live extension popup action".to_string())
                        } else if let Some(events) = extension_events {
                            events
                                .try_send(ExtensionRuntimeEvent::PopupActionActivated {
                                    tab_id: target.as_u64(),
                                    grant_generation: extension_popup.as_ref().unwrap().2,
                                })
                                .map_err(|_| "extension event queue is unavailable".to_string())
                        } else {
                            Err("the extension runtime is unavailable".to_string())
                        };
                        match result {
                            Ok(()) => {
                                extension_popup = None;
                                blueice_ipc::write_server_message_with_ids(
                                    stream,
                                    None,
                                    None,
                                    &ServerMessage::ExtensionPopup { popup: None },
                                )?;
                            }
                            Err(message) => blueice_ipc::write_server_message_with_ids(
                                stream,
                                reply_tab,
                                request_id,
                                &ServerMessage::Error { message },
                            )?,
                        }
                    }
                    // Chrome commands (window show/hide) operate on
                    // `frontend`'s own window, not on anything `core`
                    // owns -- see module docs.
                    ClientMessage::Chrome(_) => {}
                    ClientMessage::Shutdown => return Ok(()),
                    // Forward-compatibility fallback (plan §3): a variant
                    // this build doesn't recognize is ignored rather than
                    // treated as a protocol violation.
                    ClientMessage::Unknown => {}
                }
            }
            Err(e) if is_timeout(&e) => {
                if let Some(last) = last_poll_trace
                    .as_mut()
                    .filter(|last| last.elapsed() >= Duration::from_secs(1))
                {
                    trace_navigation("frontend-poll-timeout", tabs.default_tab());
                    *last = Instant::now();
                }
            } // no message yet -- fall through to drain completions
            Err(_) => return Ok(()), // client disconnected without an explicit Shutdown
        }

        while let Ok(done) = assistant_rx.try_recv() {
            finish_assistant_task(tabs, stream, frame_dir, generation, done)?;
        }

        let mut synchronized_after_completion = false;
        while let Ok(completion) = completion_rx.try_recv() {
            synchronized_after_completion |= apply_completion(
                tabs,
                stream,
                frame_dir,
                generation,
                &pending_nav_seq,
                completion,
                &mut pending_downloads,
                &mut downloads_refresher,
                &mut page_script_runtime,
                requests.script,
                extension_events,
            )?;
        }

        // Page scripts' timers, then any navigation they asked for.
        let script_tabs: Vec<_> = tabs.ids().collect();
        for tab in script_tabs {
            let Some(page) = tabs.get_mut(tab) else {
                continue;
            };
            page.tick_web();
            if let Some(url) = page.take_web_navigation() {
                begin_gated_navigation(
                    tabs,
                    stream,
                    frame_dir,
                    generation,
                    Some(tab.as_u64()),
                    None,
                    tab,
                    url,
                    PendingKind::Navigate,
                    &mut pending_nav_seq,
                    &mut downloads_refresher,
                    &completion_tx,
                    gatekeeper_socket,
                    extension_events,
                )?;
            }
        }

        // Keep any open `about:downloads` tab current, off this thread.
        downloads_refresher.tick(tabs, &listing_tx, Instant::now());
        while let Ok(listing) = listing_rx.try_recv() {
            downloads_refresher.apply(tabs, stream, frame_dir, generation, listing)?;
        }

        if let Some(extension_requests) = extension_requests {
            while let Ok(request) = extension_requests.try_recv() {
                handle_extension_page_request(
                    tabs,
                    stream,
                    frame_dir,
                    generation,
                    &mut extension_toolbar,
                    &mut extension_popup,
                    request,
                )?;
            }
        }
        if let Some(script_requests) = requests.script {
            script_requests.dispatch_pending(tabs);
        }
        if let Some(automation) = requests.automation.as_mut() {
            automation.state.observe_generation(*generation);
            automation.receiver.dispatch_pending(tabs, automation.state);
        }
        if let Some(debugger_requests) = requests.debugger {
            let debugger_executor = page_script_runtime.javascript_executor.as_deref_mut();
            debugger_requests.dispatch_pending(tabs, debugger_executor);
        }
        if let Some(compiler_requests) = requests.compiler.as_mut() {
            compiler_requests
                .service
                .dispatch_pending(compiler_requests.receiver);
        }
        // `apply_completion` already synchronized the just-admitted document
        // before publishing its navigation reply. Do not immediately run a
        // second lifecycle turn here: that would make a newly admitted
        // root-entry debugger program execute before its peer can even ask
        // for the opaque location needed to arm it.
        if !synchronized_after_completion {
            synchronize_page_script_runtime(&mut page_script_runtime, tabs, requests.script)?;
        }
        if let Some(executor) = page_script_runtime.javascript_executor.as_deref_mut() {
            executor.run_render_opportunities_serving_script(tabs, requests.script)?;
        }
        // Page script changes the document between client requests (timers,
        // and later network completions). Publish that render pass now, with
        // the next frame generation, so the human frame and a following
        // representation read the same state.
        let changed: Vec<_> = tabs.ids().collect();
        for tab in changed {
            if let Some(page) = tabs.get_mut(tab) {
                if page.take_unpublished_script_change() {
                    send_frame(
                        page,
                        stream,
                        frame_dir,
                        generation,
                        Some(tab.as_u64()),
                        None,
                    )?;
                }
            }
        }
    }
}

fn reply_representation<S: Write>(
    page: &Page,
    stream: &mut S,
    frame_dir: &Path,
    target: TabId,
    reply_tab: Option<u64>,
    request_id: Option<u64>,
) -> io::Result<()> {
    let mut snapshot = page.snapshot(page.frame_generation(), target.as_u64());
    snapshot.frame_source = blueice_ipc::shm::frame_source_id(frame_dir);
    blueice_ipc::write_server_message_with_ids(
        stream,
        reply_tab,
        request_id,
        &ServerMessage::Representation(snapshot),
    )
}
