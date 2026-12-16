// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

/// Takes an injectable argument iterator (rather than reading
/// `std::env::args()` directly) so every flag-parsing branch is a
/// plain unit test, not something only exercisable by actually
/// spawning the binary -- the subprocess-level integration test in
/// `tests/core_binary.rs` covers `main`'s own process wiring (bind,
/// accept, cleanup) instead, which this function deliberately knows
/// nothing about.
#[cfg(unix)]
pub(super) fn parse_args(args: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut socket = None;
    let mut width = 800.0;
    let mut height = 600.0;
    let mut frame_dir = None;
    let mut gatekeeper_socket = None;
    let mut downloads_socket = None;
    let mut history_snapshots = false;
    let mut extension_socket = None;
    let mut extension_manifest = None;
    let mut extension_host = None;
    let mut permission_control_stdio = false;
    let mut assistant_socket = None;
    let mut translate_to = None;
    let mut translate_deadline_ms = None;
    let mut assistant_settings = None;
    let mut script_socket = None;
    let mut automation_socket = None;
    let mut script_session_token = None;
    let mut debugger_socket = None;
    let mut debugger_bounded_values = false;
    let mut debugger_generated_breakpoint = false;
    let mut debugger_generated_paused_location = false;
    let mut debugger_static_metadata_inventory = false;
    let mut debugger_static_metadata_summary = false;
    let mut debugger_static_metadata_source_inventory = false;
    let mut debugger_static_metadata_source_provenance = false;
    let mut debugger_static_metadata_type_inventory = false;
    let mut debugger_static_metadata_type_display = false;
    let mut debugger_static_metadata_symbol_inventory = false;
    let mut debugger_static_metadata_contract_inventory = false;
    let mut debugger_static_metadata_contract_display = false;
    let mut debugger_static_metadata_contract_validation = false;
    let mut debugger_static_metadata_lowering_summary = false;
    let mut debugger_static_metadata_symbol_display = false;
    let mut debugger_static_metadata_symbol_location = false;
    let mut debugger_static_metadata_safe_point_span = false;
    let mut debugger_static_metadata_source_breakpoint = false;
    let mut debugger_static_metadata_source_span_step = false;
    let mut debugger_static_metadata_contract_location = false;
    let mut debugger_static_metadata_symbol_type = false;
    let mut debugger_static_metadata_symbol_contract = false;
    let mut debugger_static_scope_relation = false;
    let mut compiler_socket = None;
    let mut compiler_output_socket = None;
    let mut compiler_project_profile = None;
    let mut compiler_catalog_stdin = false;
    let mut owner_bootstrap_stdin = false;
    let mut inline_bluets_profile = None;
    let mut inline_bluejs = false;
    let mut out_of_process_bluejs_socket = None;
    let mut out_of_process_bluejs_token = None;
    let mut out_of_process_bluejs_page_script_profile = None;
    let mut out_of_process_bluejs_emitted_blue_ts_classic = false;
    let mut out_of_process_bluejs_emitted_blue_ts_classic_page_console_ambient = false;
    let mut out_of_process_bluejs_emitted_blue_ts_classic_es5 = false;
    let mut out_of_process_bluejs_emitted_blue_ts_classic_system = false;
    let mut out_of_process_bluejs_emitted_blue_ts_classic_legacy_decorators = false;
    let mut out_of_process_bluejs_emitted_blue_ts_classic_legacy_metadata = false;
    let mut out_of_process_bluejs_emitted_blue_ts_module = false;
    let mut out_of_process_bluejs_emitted_blue_ts_module_page_console_ambient = false;

    let mut it = args;
    while let Some(flag) = it.next() {
        let mut value = || it.next().ok_or_else(|| format!("{flag} requires a value"));
        match flag.as_str() {
            "--socket" => socket = Some(PathBuf::from(value()?)),
            "--width" => {
                width = value()?
                    .parse()
                    .map_err(|_| "--width must be a number".to_string())?
            }
            "--height" => {
                height = value()?
                    .parse()
                    .map_err(|_| "--height must be a number".to_string())?
            }
            "--frame-dir" => frame_dir = Some(PathBuf::from(value()?)),
            "--gatekeeper-socket" => gatekeeper_socket = Some(PathBuf::from(value()?)),
            "--downloads-socket" => downloads_socket = Some(PathBuf::from(value()?)),
            "--history-snapshots" => history_snapshots = true,
            // Run each page's own scripts (ordinary web JavaScript) in its
            // BlueJS realm. Off unless the embedder asks for it.
            "--web-scripts" => blueice_engine::enable_web_scripts(true),
            // Page scripts run on a thread of their own, so a long script turn
            // does not hold the session. Meaningful with `--web-scripts`.
            "--async-scripts" => blueice_engine::enable_async_scripts(true),
            // Each page's scripts run in a process of their own (this binary,
            // started with `--page-scripts-child`). Meaningful with `--web-scripts`.
            "--script-process" => match std::env::current_exe() {
                Ok(exe) => blueice_engine::enable_script_process(Some(exe)),
                Err(error) => return Err(format!("--script-process: no executable path: {error}")),
            },
            "--extension-socket" => extension_socket = Some(PathBuf::from(value()?)),
            "--extension-manifest" => extension_manifest = Some(PathBuf::from(value()?)),
            "--extension-host" => extension_host = Some(PathBuf::from(value()?)),
            "--permission-control-stdio" => permission_control_stdio = true,
            "--assistant-socket" => assistant_socket = Some(PathBuf::from(value()?)),
            "--assistant-settings" => assistant_settings = Some(PathBuf::from(value()?)),
            "--translate-to" => translate_to = Some(value()?),
            "--translate-deadline-ms" => {
                translate_deadline_ms =
                    Some(value()?.parse().ok().filter(|ms| *ms > 0).ok_or_else(|| {
                        "--translate-deadline-ms must be a positive number".to_string()
                    })?)
            }
            "--script-socket" => script_socket = Some(PathBuf::from(value()?)),
            "--automation-socket" => automation_socket = Some(PathBuf::from(value()?)),
            "--script-session-token" => script_session_token = Some(value()?),
            "--debugger-socket" => debugger_socket = Some(PathBuf::from(value()?)),
            "--debugger-bounded-values" => debugger_bounded_values = true,
            "--debugger-generated-breakpoint" => debugger_generated_breakpoint = true,
            "--debugger-generated-paused-location" => debugger_generated_paused_location = true,
            "--debugger-static-metadata-inventory" => debugger_static_metadata_inventory = true,
            "--debugger-static-metadata-summary" => debugger_static_metadata_summary = true,
            "--debugger-static-metadata-source-inventory" => {
                debugger_static_metadata_source_inventory = true
            }
            "--debugger-static-metadata-source-provenance" => {
                debugger_static_metadata_source_provenance = true
            }
            "--debugger-static-metadata-type-inventory" => {
                debugger_static_metadata_type_inventory = true
            }
            "--debugger-static-metadata-type-display" => {
                debugger_static_metadata_type_display = true
            }
            "--debugger-static-metadata-symbol-inventory" => {
                debugger_static_metadata_symbol_inventory = true
            }
            "--debugger-static-metadata-contract-inventory" => {
                debugger_static_metadata_contract_inventory = true
            }
            "--debugger-static-metadata-contract-display" => {
                debugger_static_metadata_contract_display = true
            }
            "--debugger-static-metadata-contract-validation" => {
                debugger_static_metadata_contract_validation = true
            }
            "--debugger-static-metadata-lowering-summary" => {
                debugger_static_metadata_lowering_summary = true
            }
            "--debugger-static-metadata-symbol-display" => {
                debugger_static_metadata_symbol_display = true
            }
            "--debugger-static-metadata-symbol-location" => {
                debugger_static_metadata_symbol_location = true
            }
            "--debugger-static-metadata-safe-point-span" => {
                debugger_static_metadata_safe_point_span = true
            }
            "--debugger-static-metadata-source-breakpoint" => {
                debugger_static_metadata_source_breakpoint = true
            }
            "--debugger-static-metadata-source-span-step" => {
                debugger_static_metadata_source_span_step = true
            }
            "--debugger-static-metadata-contract-location" => {
                debugger_static_metadata_contract_location = true
            }
            "--debugger-static-metadata-symbol-type" => debugger_static_metadata_symbol_type = true,
            "--debugger-static-metadata-symbol-contract" => {
                debugger_static_metadata_symbol_contract = true
            }
            "--debugger-static-scope-relation" => debugger_static_scope_relation = true,
            "--compiler-socket" => compiler_socket = Some(PathBuf::from(value()?)),
            "--compiler-output-socket" => compiler_output_socket = Some(PathBuf::from(value()?)),
            "--compiler-project-profile" => compiler_project_profile = Some(value()?),
            "--compiler-catalog-stdin" => compiler_catalog_stdin = true,
            "--owner-bootstrap-stdin" => owner_bootstrap_stdin = true,
            "--inline-bluets-profile" => inline_bluets_profile = Some(value()?),
            "--inline-bluejs" => inline_bluejs = true,
            "--out-of-process-bluejs-socket" => {
                out_of_process_bluejs_socket = Some(PathBuf::from(value()?))
            }
            "--out-of-process-bluejs-token" => out_of_process_bluejs_token = Some(value()?),
            "--out-of-process-bluejs-page-script-profile" => {
                out_of_process_bluejs_page_script_profile = Some(value()?)
            }
            "--out-of-process-bluejs-emitted-blue-ts-classic" => {
                out_of_process_bluejs_emitted_blue_ts_classic = true
            }
            "--out-of-process-bluejs-emitted-blue-ts-classic-page-console-ambient" => {
                out_of_process_bluejs_emitted_blue_ts_classic = true;
                out_of_process_bluejs_emitted_blue_ts_classic_page_console_ambient = true;
            }
            "--out-of-process-bluejs-emitted-blue-ts-classic-es5" => {
                out_of_process_bluejs_emitted_blue_ts_classic = true;
                out_of_process_bluejs_emitted_blue_ts_classic_es5 = true;
            }
            "--out-of-process-bluejs-emitted-blue-ts-classic-system" => {
                out_of_process_bluejs_emitted_blue_ts_classic = true;
                out_of_process_bluejs_emitted_blue_ts_classic_system = true;
            }
            "--out-of-process-bluejs-emitted-blue-ts-classic-legacy-decorators" => {
                out_of_process_bluejs_emitted_blue_ts_classic = true;
                out_of_process_bluejs_emitted_blue_ts_classic_legacy_decorators = true;
            }
            "--out-of-process-bluejs-emitted-blue-ts-classic-legacy-metadata" => {
                out_of_process_bluejs_emitted_blue_ts_classic = true;
                out_of_process_bluejs_emitted_blue_ts_classic_legacy_metadata = true;
            }
            "--out-of-process-bluejs-emitted-blue-ts-module" => {
                out_of_process_bluejs_emitted_blue_ts_module = true
            }
            "--out-of-process-bluejs-emitted-blue-ts-module-page-console-ambient" => {
                out_of_process_bluejs_emitted_blue_ts_module = true;
                out_of_process_bluejs_emitted_blue_ts_module_page_console_ambient = true;
            }
            other => return Err(format!("unrecognized argument: {other}")),
        }
    }

    let socket = socket.ok_or_else(|| "--socket <path> is required".to_string())?;
    if extension_socket.is_some() != extension_manifest.is_some() {
        return Err(
            "--extension-socket and --extension-manifest must be supplied together".to_string(),
        );
    }
    if extension_host.is_some() && extension_socket.is_none() {
        return Err(
            "--extension-host requires --extension-socket and --extension-manifest".to_string(),
        );
    }
    if permission_control_stdio && extension_host.is_none() {
        return Err(
            "--permission-control-stdio requires an authenticated --extension-host".to_string(),
        );
    }
    if translate_to.is_some() && assistant_socket.is_none() {
        return Err("--translate-to requires --assistant-socket".to_string());
    }
    if let Some(tag) = &translate_to {
        blueice_ipc::assistant::validate_language_tag(tag)?;
    }
    if translate_deadline_ms.is_some() && assistant_socket.is_none() {
        return Err("--translate-deadline-ms requires --assistant-socket".to_string());
    }
    if script_socket.is_some() != script_session_token.is_some() {
        return Err(
            "--script-socket and --script-session-token must be provided together".to_string(),
        );
    }
    if script_session_token
        .as_deref()
        .is_some_and(|token| !blueice_ipc::script::valid_script_session_token(token))
    {
        return Err("--script-session-token must be 64 lowercase hexadecimal bytes".to_string());
    }
    if inline_bluets_profile.is_some() && inline_bluejs {
        return Err("--inline-bluejs cannot be combined with --inline-bluets-profile".to_string());
    }
    if out_of_process_bluejs_socket.is_some() != out_of_process_bluejs_token.is_some() {
        return Err(
            "--out-of-process-bluejs-socket and --out-of-process-bluejs-token must be provided together"
                .to_string(),
        );
    }
    if out_of_process_bluejs_token
        .as_deref()
        .is_some_and(str::is_empty)
    {
        return Err("--out-of-process-bluejs-token must not be empty".to_string());
    }
    if let (Some(script_token), Some(page_host_token)) = (
        script_session_token.as_deref(),
        out_of_process_bluejs_token.as_deref(),
    ) {
        if script_token != page_host_token {
            return Err(
                "--script-session-token must match the supervised BlueJS child capability"
                    .to_string(),
            );
        }
    }
    if out_of_process_bluejs_page_script_profile.is_some() && out_of_process_bluejs_socket.is_none()
    {
        return Err(
            "--out-of-process-bluejs-page-script-profile requires the private out-of-process BlueJS host"
                .to_string(),
        );
    }
    if out_of_process_bluejs_emitted_blue_ts_classic_legacy_decorators
        && out_of_process_bluejs_emitted_blue_ts_classic_legacy_metadata
    {
        return Err("legacy decorator emission profiles are mutually exclusive".to_string());
    }
    if out_of_process_bluejs_emitted_blue_ts_classic_es5
        && (out_of_process_bluejs_emitted_blue_ts_classic_legacy_decorators
            || out_of_process_bluejs_emitted_blue_ts_classic_legacy_metadata)
    {
        return Err("emitted classic compiler profiles are mutually exclusive".to_string());
    }
    if out_of_process_bluejs_emitted_blue_ts_classic_system
        && (out_of_process_bluejs_emitted_blue_ts_classic_es5
            || out_of_process_bluejs_emitted_blue_ts_classic_legacy_decorators
            || out_of_process_bluejs_emitted_blue_ts_classic_legacy_metadata)
    {
        return Err("emitted classic compiler profiles are mutually exclusive".to_string());
    }
    if out_of_process_bluejs_emitted_blue_ts_classic_system
        && out_of_process_bluejs_emitted_blue_ts_classic_page_console_ambient
    {
        return Err("System emission already owns its console ambient".to_string());
    }
    if out_of_process_bluejs_emitted_blue_ts_classic_system
        && out_of_process_bluejs_socket.is_none()
    {
        return Err("--out-of-process-bluejs-emitted-blue-ts-classic-system requires the private out-of-process BlueJS host".to_string());
    }
    if out_of_process_bluejs_emitted_blue_ts_classic_es5 && out_of_process_bluejs_socket.is_none() {
        return Err("--out-of-process-bluejs-emitted-blue-ts-classic-es5 requires the private out-of-process BlueJS host".to_string());
    }
    if out_of_process_bluejs_emitted_blue_ts_classic_legacy_decorators
        && out_of_process_bluejs_socket.is_none()
    {
        return Err("--out-of-process-bluejs-emitted-blue-ts-classic-legacy-decorators requires the private out-of-process BlueJS host".to_string());
    }
    if out_of_process_bluejs_emitted_blue_ts_classic_legacy_metadata
        && out_of_process_bluejs_socket.is_none()
    {
        return Err("--out-of-process-bluejs-emitted-blue-ts-classic-legacy-metadata requires the private out-of-process BlueJS host".to_string());
    }
    if out_of_process_bluejs_emitted_blue_ts_classic && out_of_process_bluejs_socket.is_none() {
        return Err(
            "--out-of-process-bluejs-emitted-blue-ts-classic requires the private out-of-process BlueJS host"
                .to_string(),
        );
    }
    if out_of_process_bluejs_emitted_blue_ts_module && out_of_process_bluejs_socket.is_none() {
        return Err(
            "--out-of-process-bluejs-emitted-blue-ts-module requires the private out-of-process BlueJS host"
                .to_string(),
        );
    }
    if let Some(profile) = out_of_process_bluejs_page_script_profile.as_deref() {
        if profile != script::http_resource_authorizer::CORE_HTTP_PAGE_SCRIPT_FIXTURE_PROFILE {
            return Err(
                "--out-of-process-bluejs-page-script-profile must name the fixed core HTTP page-script profile"
                    .to_string(),
            );
        }
    }
    if out_of_process_bluejs_socket.is_some() && (inline_bluets_profile.is_some() || inline_bluejs)
    {
        return Err(
            "--out-of-process-bluejs-socket cannot be combined with --inline-bluejs or --inline-bluets-profile"
                .to_string(),
        );
    }
    if debugger_bounded_values && debugger_socket.is_none() {
        return Err("--debugger-bounded-values requires --debugger-socket".to_string());
    }
    if debugger_generated_breakpoint && debugger_socket.is_none() {
        return Err("--debugger-generated-breakpoint requires --debugger-socket".to_string());
    }
    if debugger_generated_paused_location && debugger_socket.is_none() {
        return Err("--debugger-generated-paused-location requires --debugger-socket".to_string());
    }
    if debugger_static_metadata_inventory && debugger_socket.is_none() {
        return Err("--debugger-static-metadata-inventory requires --debugger-socket".to_string());
    }
    if debugger_static_metadata_summary && debugger_socket.is_none() {
        return Err("--debugger-static-metadata-summary requires --debugger-socket".to_string());
    }
    if debugger_static_metadata_summary && !debugger_static_metadata_inventory {
        return Err(
            "--debugger-static-metadata-summary requires --debugger-static-metadata-inventory"
                .to_string(),
        );
    }
    if debugger_static_metadata_source_inventory && debugger_socket.is_none() {
        return Err(
            "--debugger-static-metadata-source-inventory requires --debugger-socket".to_string(),
        );
    }
    if debugger_static_metadata_source_inventory && !debugger_static_metadata_inventory {
        return Err(
            "--debugger-static-metadata-source-inventory requires --debugger-static-metadata-inventory"
                .to_string(),
        );
    }
    if debugger_static_metadata_source_provenance && debugger_socket.is_none() {
        return Err(
            "--debugger-static-metadata-source-provenance requires --debugger-socket".to_string(),
        );
    }
    if debugger_static_metadata_source_provenance && !debugger_static_metadata_source_inventory {
        return Err(
            "--debugger-static-metadata-source-provenance requires --debugger-static-metadata-source-inventory"
                .to_string(),
        );
    }
    if debugger_static_metadata_type_inventory && debugger_socket.is_none() {
        return Err(
            "--debugger-static-metadata-type-inventory requires --debugger-socket".to_string(),
        );
    }
    if debugger_static_metadata_type_inventory && !debugger_static_metadata_inventory {
        return Err(
            "--debugger-static-metadata-type-inventory requires --debugger-static-metadata-inventory"
                .to_string(),
        );
    }
    if debugger_static_metadata_type_display && debugger_socket.is_none() {
        return Err(
            "--debugger-static-metadata-type-display requires --debugger-socket".to_string(),
        );
    }
    if debugger_static_metadata_type_display && !debugger_static_metadata_type_inventory {
        return Err(
            "--debugger-static-metadata-type-display requires --debugger-static-metadata-type-inventory"
                .to_string(),
        );
    }
    if debugger_static_metadata_symbol_inventory && debugger_socket.is_none() {
        return Err(
            "--debugger-static-metadata-symbol-inventory requires --debugger-socket".to_string(),
        );
    }
    if debugger_static_metadata_symbol_inventory && !debugger_static_metadata_inventory {
        return Err(
            "--debugger-static-metadata-symbol-inventory requires --debugger-static-metadata-inventory"
                .to_string(),
        );
    }
    if debugger_static_metadata_contract_inventory && debugger_socket.is_none() {
        return Err(
            "--debugger-static-metadata-contract-inventory requires --debugger-socket".to_string(),
        );
    }
    if debugger_static_metadata_contract_inventory && !debugger_static_metadata_inventory {
        return Err(
            "--debugger-static-metadata-contract-inventory requires --debugger-static-metadata-inventory"
                .to_string(),
        );
    }
    if debugger_static_metadata_contract_display && debugger_socket.is_none() {
        return Err(
            "--debugger-static-metadata-contract-display requires --debugger-socket".to_string(),
        );
    }
    if debugger_static_metadata_contract_display && !debugger_static_metadata_inventory {
        return Err(
            "--debugger-static-metadata-contract-display requires --debugger-static-metadata-inventory"
                .to_string(),
        );
    }
    if debugger_static_metadata_contract_validation && debugger_socket.is_none() {
        return Err(
            "--debugger-static-metadata-contract-validation requires --debugger-socket".to_string(),
        );
    }
    if debugger_static_metadata_contract_validation && !debugger_static_metadata_inventory {
        return Err(
            "--debugger-static-metadata-contract-validation requires --debugger-static-metadata-inventory"
                .to_string(),
        );
    }
    if debugger_static_metadata_lowering_summary && debugger_socket.is_none() {
        return Err(
            "--debugger-static-metadata-lowering-summary requires --debugger-socket".to_string(),
        );
    }
    if debugger_static_metadata_lowering_summary && !debugger_static_metadata_inventory {
        return Err(
            "--debugger-static-metadata-lowering-summary requires --debugger-static-metadata-inventory"
                .to_string(),
        );
    }
    if debugger_static_metadata_symbol_display && debugger_socket.is_none() {
        return Err(
            "--debugger-static-metadata-symbol-display requires --debugger-socket".to_string(),
        );
    }
    if debugger_static_metadata_symbol_display && !debugger_static_metadata_inventory {
        return Err(
            "--debugger-static-metadata-symbol-display requires --debugger-static-metadata-inventory"
                .to_string(),
        );
    }
    if debugger_static_metadata_symbol_location && debugger_socket.is_none() {
        return Err(
            "--debugger-static-metadata-symbol-location requires --debugger-socket".to_string(),
        );
    }
    if debugger_static_metadata_symbol_location && !debugger_static_metadata_inventory {
        return Err(
            "--debugger-static-metadata-symbol-location requires --debugger-static-metadata-inventory"
                .to_string(),
        );
    }
    if debugger_static_metadata_symbol_location && !debugger_static_metadata_source_inventory {
        return Err(
            "--debugger-static-metadata-symbol-location requires --debugger-static-metadata-source-inventory"
                .to_string(),
        );
    }
    if debugger_static_metadata_symbol_location && !debugger_static_metadata_symbol_inventory {
        return Err(
            "--debugger-static-metadata-symbol-location requires --debugger-static-metadata-symbol-inventory"
                .to_string(),
        );
    }
    if debugger_static_metadata_safe_point_span && debugger_socket.is_none() {
        return Err(
            "--debugger-static-metadata-safe-point-span requires --debugger-socket".to_string(),
        );
    }
    if debugger_static_metadata_safe_point_span && !debugger_static_metadata_inventory {
        return Err("--debugger-static-metadata-safe-point-span requires --debugger-static-metadata-inventory".to_string());
    }
    if debugger_static_metadata_safe_point_span && !debugger_static_metadata_source_inventory {
        return Err("--debugger-static-metadata-safe-point-span requires --debugger-static-metadata-source-inventory".to_string());
    }
    if debugger_static_metadata_source_breakpoint && debugger_socket.is_none() {
        return Err(
            "--debugger-static-metadata-source-breakpoint requires --debugger-socket".to_string(),
        );
    }
    if debugger_static_metadata_source_breakpoint && !debugger_static_metadata_inventory {
        return Err("--debugger-static-metadata-source-breakpoint requires --debugger-static-metadata-inventory".to_string());
    }
    if debugger_static_metadata_source_breakpoint && !debugger_static_metadata_source_inventory {
        return Err("--debugger-static-metadata-source-breakpoint requires --debugger-static-metadata-source-inventory".to_string());
    }
    if debugger_static_metadata_source_span_step && debugger_socket.is_none() {
        return Err(
            "--debugger-static-metadata-source-span-step requires --debugger-socket".to_string(),
        );
    }
    if debugger_static_metadata_source_span_step && !debugger_static_metadata_safe_point_span {
        return Err("--debugger-static-metadata-source-span-step requires --debugger-static-metadata-safe-point-span".to_string());
    }
    if debugger_static_metadata_contract_location && debugger_socket.is_none() {
        return Err(
            "--debugger-static-metadata-contract-location requires --debugger-socket".to_string(),
        );
    }
    if debugger_static_metadata_contract_location && !debugger_static_metadata_inventory {
        return Err("--debugger-static-metadata-contract-location requires --debugger-static-metadata-inventory".to_string());
    }
    if debugger_static_metadata_contract_location && !debugger_static_metadata_source_inventory {
        return Err("--debugger-static-metadata-contract-location requires --debugger-static-metadata-source-inventory".to_string());
    }
    if debugger_static_metadata_contract_location && !debugger_static_metadata_contract_inventory {
        return Err("--debugger-static-metadata-contract-location requires --debugger-static-metadata-contract-inventory".to_string());
    }
    if debugger_static_metadata_symbol_type && debugger_socket.is_none() {
        return Err(
            "--debugger-static-metadata-symbol-type requires --debugger-socket".to_string(),
        );
    }
    if debugger_static_metadata_symbol_type && !debugger_static_metadata_inventory {
        return Err(
            "--debugger-static-metadata-symbol-type requires --debugger-static-metadata-inventory"
                .to_string(),
        );
    }
    if debugger_static_metadata_symbol_type && !debugger_static_metadata_type_inventory {
        return Err("--debugger-static-metadata-symbol-type requires --debugger-static-metadata-type-inventory".to_string());
    }
    if debugger_static_metadata_symbol_type && !debugger_static_metadata_symbol_inventory {
        return Err("--debugger-static-metadata-symbol-type requires --debugger-static-metadata-symbol-inventory".to_string());
    }
    if debugger_static_metadata_symbol_contract && debugger_socket.is_none() {
        return Err(
            "--debugger-static-metadata-symbol-contract requires --debugger-socket".to_string(),
        );
    }
    if debugger_static_metadata_symbol_contract && !debugger_static_metadata_inventory {
        return Err("--debugger-static-metadata-symbol-contract requires --debugger-static-metadata-inventory".to_string());
    }
    if debugger_static_metadata_symbol_contract && !debugger_static_metadata_symbol_inventory {
        return Err("--debugger-static-metadata-symbol-contract requires --debugger-static-metadata-symbol-inventory".to_string());
    }
    if debugger_static_metadata_symbol_contract && !debugger_static_metadata_contract_inventory {
        return Err("--debugger-static-metadata-symbol-contract requires --debugger-static-metadata-contract-inventory".to_string());
    }
    if debugger_static_scope_relation && debugger_socket.is_none() {
        return Err("--debugger-static-scope-relation requires --debugger-socket".to_string());
    }
    if debugger_static_scope_relation && !debugger_static_metadata_inventory {
        return Err(
            "--debugger-static-scope-relation requires --debugger-static-metadata-inventory"
                .to_string(),
        );
    }
    if debugger_static_scope_relation && !debugger_static_metadata_type_inventory {
        return Err(
            "--debugger-static-scope-relation requires --debugger-static-metadata-type-inventory"
                .to_string(),
        );
    }
    if debugger_static_scope_relation && !debugger_static_metadata_symbol_inventory {
        return Err(
            "--debugger-static-scope-relation requires --debugger-static-metadata-symbol-inventory"
                .to_string(),
        );
    }
    if owner_bootstrap_stdin
        && (compiler_catalog_stdin || out_of_process_bluejs_page_script_profile.is_some())
    {
        return Err(
            "--owner-bootstrap-stdin cannot be combined with other compiler/page startup selectors"
                .to_string(),
        );
    }
    if (compiler_project_profile.is_some() || compiler_catalog_stdin) && compiler_socket.is_none()
        || (compiler_project_profile.is_some() && compiler_catalog_stdin)
        || (compiler_socket.is_some()
            && !(compiler_project_profile.is_some()
                || compiler_catalog_stdin
                || owner_bootstrap_stdin))
    {
        return Err("--compiler-socket requires exactly one compiler startup selector".to_string());
    }
    if compiler_output_socket.is_some()
        && (compiler_socket.is_none() || !(compiler_catalog_stdin || owner_bootstrap_stdin))
    {
        return Err(
            "--compiler-output-socket requires a compiler socket and owner catalog".to_string(),
        );
    }
    Ok(Args {
        socket,
        width,
        height,
        frame_dir,
        gatekeeper_socket,
        downloads_socket,
        history_snapshots,
        extension_socket,
        extension_manifest,
        extension_host,
        permission_control_stdio,
        assistant_socket,
        translate_to,
        translate_deadline_ms,
        assistant_settings,
        script_socket,
        automation_socket,
        script_session_token,
        debugger_socket,
        debugger_bounded_values,
        debugger_generated_breakpoint,
        debugger_generated_paused_location,
        debugger_static_metadata_inventory,
        debugger_static_metadata_summary,
        debugger_static_metadata_source_inventory,
        debugger_static_metadata_source_provenance,
        debugger_static_metadata_type_inventory,
        debugger_static_metadata_type_display,
        debugger_static_metadata_symbol_inventory,
        debugger_static_metadata_contract_inventory,
        debugger_static_metadata_contract_display,
        debugger_static_metadata_contract_validation,
        debugger_static_metadata_lowering_summary,
        debugger_static_metadata_symbol_display,
        debugger_static_metadata_symbol_location,
        debugger_static_metadata_safe_point_span,
        debugger_static_metadata_source_breakpoint,
        debugger_static_metadata_source_span_step,
        debugger_static_metadata_contract_location,
        debugger_static_metadata_symbol_type,
        debugger_static_metadata_symbol_contract,
        debugger_static_scope_relation,
        compiler_socket,
        compiler_output_socket,
        compiler_project_profile,
        compiler_catalog_stdin,
        owner_bootstrap_stdin,
        inline_bluets_profile,
        inline_bluejs,
        out_of_process_bluejs_socket,
        out_of_process_bluejs_token,
        out_of_process_bluejs_page_script_profile,
        out_of_process_bluejs_emitted_blue_ts_classic,
        out_of_process_bluejs_emitted_blue_ts_classic_page_console_ambient,
        out_of_process_bluejs_emitted_blue_ts_classic_es5,
        out_of_process_bluejs_emitted_blue_ts_classic_system,
        out_of_process_bluejs_emitted_blue_ts_classic_legacy_decorators,
        out_of_process_bluejs_emitted_blue_ts_classic_legacy_metadata,
        out_of_process_bluejs_emitted_blue_ts_module,
        out_of_process_bluejs_emitted_blue_ts_module_page_console_ambient,
    })
}
