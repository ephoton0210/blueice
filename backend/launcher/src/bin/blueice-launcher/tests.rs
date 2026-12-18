// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn args(flags: &[&str]) -> Result<Args, String> {
    parse_args(flags.iter().map(|s| s.to_string()))
}

#[test]
fn bounded_values_owner_policy_requires_an_explicit_debugger_socket() {
    assert_eq!(
        args(&["--debugger-bounded-values"]),
        Err("--debugger-bounded-values requires --debugger-socket".to_string())
    );
    let parsed = args(&[
        "--debugger-socket",
        "/tmp/debugger.sock",
        "--debugger-bounded-values",
    ])
    .unwrap();
    assert!(parsed.debugger_bounded_values);
    assert!(!parsed.debugger_static_metadata_inventory);
}

#[test]
fn generated_owner_policies_are_independent_and_require_a_debugger_socket() {
    for flag in [
        "--debugger-generated-breakpoint",
        "--debugger-generated-paused-location",
    ] {
        assert_eq!(
            args(&[flag]),
            Err(format!("{flag} requires --debugger-socket"))
        );
    }
    let parsed = args(&[
        "--debugger-socket",
        "/tmp/debugger.sock",
        "--debugger-generated-paused-location",
    ])
    .unwrap();
    assert!(!parsed.debugger_generated_breakpoint);
    assert!(parsed.debugger_generated_paused_location);
    assert!(!parsed.debugger_static_metadata_inventory);
}

#[test]
fn emitted_bluets_classic_requires_supervised_child_opt_in() {
    assert_eq!(
        args(&["--out-of-process-bluejs-emitted-blue-ts-classic"]),
        Err(
            "--out-of-process-bluejs-emitted-blue-ts-classic requires --out-of-process-bluejs"
                .to_string()
        )
    );
    let parsed = args(&[
        "--out-of-process-bluejs",
        "--out-of-process-bluejs-emitted-blue-ts-classic",
    ])
    .unwrap();
    assert!(parsed.emitted_blue_ts_classic);
}

#[test]
fn classic_page_console_ambient_is_owner_only_and_conflicts_with_system() {
    let flag = "--out-of-process-bluejs-emitted-blue-ts-classic-page-console-ambient";
    assert_eq!(
        args(&[flag]),
        Err(
            "--out-of-process-bluejs-emitted-blue-ts-classic requires --out-of-process-bluejs"
                .to_string()
        )
    );
    let selected = args(&["--out-of-process-bluejs", flag]).unwrap();
    assert!(selected.emitted_blue_ts_classic);
    assert!(selected.emitted_blue_ts_classic_page_console_ambient);
    assert!(!selected.emitted_blue_ts_module);
    assert!(!selected.emitted_blue_ts_module_page_console_ambient);
    assert_eq!(
        args(&[
            "--out-of-process-bluejs",
            flag,
            "--out-of-process-bluejs-emitted-blue-ts-classic-system",
        ]),
        Err("System emission already owns its console ambient".to_string())
    );
}

#[test]
fn legacy_metadata_profile_is_owner_only_and_implies_emitted_classic() {
    assert_eq!(
        args(&["--out-of-process-bluejs-emitted-blue-ts-classic-legacy-metadata"]),
        Err("--out-of-process-bluejs-emitted-blue-ts-classic-legacy-metadata requires --out-of-process-bluejs".to_string())
    );
    let parsed = args(&[
        "--out-of-process-bluejs",
        "--out-of-process-bluejs-emitted-blue-ts-classic-legacy-metadata",
    ])
    .unwrap();
    assert!(parsed.emitted_blue_ts_classic);
    assert!(parsed.emitted_blue_ts_classic_legacy_metadata);
    assert!(!parsed.emitted_blue_ts_module);
}

#[test]
fn legacy_decorators_without_metadata_are_separate_and_owner_only() {
    assert_eq!(
        args(&["--out-of-process-bluejs-emitted-blue-ts-classic-legacy-decorators"]),
        Err("--out-of-process-bluejs-emitted-blue-ts-classic-legacy-decorators requires --out-of-process-bluejs".to_string())
    );
    assert_eq!(
        args(&[
            "--out-of-process-bluejs",
            "--out-of-process-bluejs-emitted-blue-ts-classic-legacy-decorators",
            "--out-of-process-bluejs-emitted-blue-ts-classic-legacy-metadata",
        ]),
        Err("legacy decorator emission profiles are mutually exclusive".to_string())
    );
    let parsed = args(&[
        "--out-of-process-bluejs",
        "--out-of-process-bluejs-emitted-blue-ts-classic-legacy-decorators",
    ])
    .unwrap();
    assert!(parsed.emitted_blue_ts_classic);
    assert!(parsed.emitted_blue_ts_classic_legacy_decorators);
    assert!(!parsed.emitted_blue_ts_classic_legacy_metadata);
    assert!(!parsed.emitted_blue_ts_module);
}

#[test]
fn es5_emission_is_owner_only_and_excludes_legacy_profiles() {
    assert_eq!(
        args(&["--out-of-process-bluejs-emitted-blue-ts-classic-es5"]),
        Err(
            "--out-of-process-bluejs-emitted-blue-ts-classic-es5 requires --out-of-process-bluejs"
                .to_string()
        )
    );
    assert_eq!(
        args(&[
            "--out-of-process-bluejs",
            "--out-of-process-bluejs-emitted-blue-ts-classic-es5",
            "--out-of-process-bluejs-emitted-blue-ts-classic-legacy-decorators",
        ]),
        Err("emitted classic compiler profiles are mutually exclusive".to_string())
    );
    let parsed = args(&[
        "--out-of-process-bluejs",
        "--out-of-process-bluejs-emitted-blue-ts-classic-es5",
    ])
    .unwrap();
    assert!(parsed.emitted_blue_ts_classic);
    assert!(parsed.emitted_blue_ts_classic_es5);
    assert!(!parsed.emitted_blue_ts_classic_legacy_decorators);
    assert!(!parsed.emitted_blue_ts_classic_legacy_metadata);
    assert!(!parsed.emitted_blue_ts_module);
}

#[test]
fn system_wrapper_emission_is_owner_only_and_excludes_other_profiles() {
    assert_eq!(
        args(&["--out-of-process-bluejs-emitted-blue-ts-classic-system"]),
        Err("--out-of-process-bluejs-emitted-blue-ts-classic-system requires --out-of-process-bluejs".to_string())
    );
    assert_eq!(
        args(&[
            "--out-of-process-bluejs",
            "--out-of-process-bluejs-emitted-blue-ts-classic-system",
            "--out-of-process-bluejs-emitted-blue-ts-classic-es5",
        ]),
        Err("emitted classic compiler profiles are mutually exclusive".to_string())
    );
    let parsed = args(&[
        "--out-of-process-bluejs",
        "--out-of-process-bluejs-emitted-blue-ts-classic-system",
    ])
    .unwrap();
    assert!(parsed.emitted_blue_ts_classic);
    assert!(parsed.emitted_blue_ts_classic_system);
    assert!(!parsed.emitted_blue_ts_classic_es5);
    assert!(!parsed.emitted_blue_ts_module);
}

#[test]
fn emitted_bluets_module_requires_supervised_child_opt_in() {
    assert_eq!(
        args(&["--out-of-process-bluejs-emitted-blue-ts-module"]),
        Err(
            "--out-of-process-bluejs-emitted-blue-ts-module requires --out-of-process-bluejs"
                .to_string()
        )
    );
    let parsed = args(&[
        "--out-of-process-bluejs",
        "--out-of-process-bluejs-emitted-blue-ts-module",
    ])
    .unwrap();
    assert!(parsed.emitted_blue_ts_module);
    assert!(!parsed.emitted_blue_ts_classic);
    assert!(!parsed.emitted_blue_ts_module_page_console_ambient);
    assert_eq!(
        args(&["--out-of-process-bluejs-emitted-blue-ts-module-page-console-ambient"]),
        Err(
            "--out-of-process-bluejs-emitted-blue-ts-module requires --out-of-process-bluejs"
                .to_string()
        )
    );
    let selected = args(&[
        "--out-of-process-bluejs",
        "--out-of-process-bluejs-emitted-blue-ts-module-page-console-ambient",
    ])
    .unwrap();
    assert!(selected.emitted_blue_ts_module);
    assert!(selected.emitted_blue_ts_module_page_console_ambient);
    assert!(!selected.emitted_blue_ts_classic);
}

#[test]
fn owner_catalog_requires_a_compiler_endpoint() {
    assert!(args(&["--compiler-catalog-file", "/tmp/catalog.json"]).is_err());
    let parsed = args(&[
        "--compiler-mcp-socket",
        "/tmp/compiler.sock",
        "--compiler-catalog-file",
        "/tmp/catalog.json",
    ])
    .unwrap();
    assert_eq!(
        parsed.compiler_catalog_file,
        Some(PathBuf::from("/tmp/catalog.json"))
    );
    assert!(read_owner_compiler_catalog_file(std::path::Path::new("relative.json")).is_err());
}

#[test]
fn owner_http_policy_requires_the_supervised_page_host() {
    assert!(args(&["--page-http-policy-file", "/tmp/http-policy.json"]).is_err());
    let parsed = args(&[
        "--out-of-process-bluejs",
        "--page-http-policy-file",
        "/tmp/http-policy.json",
    ])
    .unwrap();
    assert_eq!(
        parsed.page_http_policy_file,
        Some(PathBuf::from("/tmp/http-policy.json"))
    );
    assert!(read_owner_http_policy_file(std::path::Path::new("relative.json")).is_err());
}

#[test]
fn owner_http_policy_file_rejects_symlink_and_malformed_content() {
    use std::os::unix::fs::symlink;

    let base = std::env::temp_dir().join(format!(
        "blueice-owner-http-policy-test-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let file = base.with_extension("json");
    let link = base.with_extension("link");
    std::fs::write(&file, b"not JSON").unwrap();
    symlink(&file, &link).unwrap();
    assert!(read_owner_http_policy_file(&file).is_err());
    assert!(read_owner_http_policy_file(&link).is_err());
    let _ = std::fs::remove_file(&link);
    let _ = std::fs::remove_file(&file);
}

#[test]
fn owner_catalog_file_rejects_symlink_and_malformed_content() {
    use std::os::unix::fs::symlink;

    let base = std::env::temp_dir().join(format!(
        "blueice-owner-catalog-test-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let file = base.with_extension("json");
    let link = base.with_extension("link");
    std::fs::write(&file, b"not JSON").unwrap();
    symlink(&file, &link).unwrap();
    assert!(read_owner_compiler_catalog_file(&file).is_err());
    assert!(read_owner_compiler_catalog_file(&link).is_err());
    let _ = std::fs::remove_file(&link);
    let _ = std::fs::remove_file(&file);
}

#[test]
fn owner_catalog_file_checks_physical_roots_before_launch() {
    use blueice_ipc::compiler_catalog::{
        CompilerCatalogModule, CompilerCatalogOptions, CompilerCatalogProject,
        COMPILER_CATALOG_BOOTSTRAP_VERSION,
    };
    use std::os::unix::fs::symlink;

    let directory = std::env::temp_dir().join(format!(
        "blueice-physical-owner-catalog-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&directory).unwrap();
    let directory = directory.canonicalize().unwrap();
    let project = directory.join("project");
    let output = directory.join("output");
    let catalog_file = directory.join("catalog.json");
    std::fs::create_dir(&project).unwrap();
    std::fs::create_dir(&output).unwrap();
    std::fs::write(project.join("blue-ts.json"), "{}").unwrap();
    std::fs::write(project.join("main.ts"), "export const answer = 42;").unwrap();
    let entry = project.join("main.ts").to_str().unwrap().to_string();
    let mut catalog = CompilerCatalogBootstrap {
        version: COMPILER_CATALOG_BOOTSTRAP_VERSION,
        projects: vec![CompilerCatalogProject {
            program_roots: None,
            canonical_project_root: project.to_str().unwrap().to_string(),
            canonical_config_root: project.join("blue-ts.json").to_str().unwrap().to_string(),
            canonical_output_root: output.to_str().unwrap().to_string(),
            entry_module: entry.clone(),
            modules: vec![CompilerCatalogModule {
                canonical_id: entry,
                text: "export const answer = 42;".into(),
            }],
            expose_to_compiler_ipc: true,
            grant_output_write: true,
            resolutions: Vec::new(),
            options: CompilerCatalogOptions::default(),
        }],
    };
    std::fs::write(&catalog_file, serde_json::to_vec(&catalog).unwrap()).unwrap();
    assert_eq!(
        read_owner_compiler_catalog_file(&catalog_file).unwrap(),
        catalog
    );

    let output_alias = directory.join("output-alias");
    symlink(&output, &output_alias).unwrap();
    catalog.projects[0].canonical_output_root = output_alias.to_str().unwrap().to_string();
    std::fs::write(&catalog_file, serde_json::to_vec(&catalog).unwrap()).unwrap();
    assert!(read_owner_compiler_catalog_file(&catalog_file).is_err());

    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn no_flags_uses_the_default_rendezvous_socket_and_default_size() {
    let parsed = args(&[]).unwrap();
    assert_eq!(parsed.rendezvous_socket, default_rendezvous_socket_path());
    assert_eq!(parsed.control_socket, default_control_socket_path());
    assert_eq!(parsed.width, 800.0);
    assert_eq!(parsed.height, 600.0);
    assert_eq!(parsed.frame_dir, None);
    assert_eq!(parsed.extension_manifest, None);
    assert!(!parsed.trusted_frontend);
    assert!(!parsed.exit_on_stdin_eof);
    assert_eq!(parsed.gatekeeper_socket, None);
    assert_eq!(parsed.owned_gatekeeper_socket, None);
    assert!(!parsed.out_of_process_bluejs);
    assert_eq!(parsed.compiler_mcp_socket, None);
    assert_eq!(parsed.compiler_catalog_file, None);
    assert_eq!(parsed.page_http_policy_file, None);
    assert_eq!(parsed.debugger_socket, None);
    assert!(!parsed.debugger_static_metadata_inventory);
    assert!(!parsed.debugger_static_metadata_summary);
    assert!(!parsed.debugger_static_metadata_source_inventory);
    assert!(!parsed.debugger_static_metadata_source_provenance);
    assert!(!parsed.debugger_static_metadata_type_inventory);
    assert!(!parsed.debugger_static_metadata_type_display);
    assert!(!parsed.debugger_static_metadata_symbol_inventory);
    assert!(!parsed.debugger_static_metadata_contract_inventory);
    assert!(!parsed.debugger_static_metadata_contract_display);
    assert!(!parsed.debugger_static_metadata_contract_validation);
    assert!(!parsed.debugger_static_metadata_lowering_summary);
    assert!(!parsed.debugger_static_metadata_symbol_display);
    assert!(!parsed.debugger_static_metadata_symbol_location);
    assert!(!parsed.debugger_static_metadata_safe_point_span);
    assert!(!parsed.debugger_static_metadata_symbol_type);
    assert!(!parsed.debugger_static_metadata_symbol_contract);
    assert!(!parsed.simulate_low_memory);
    assert_eq!(
        parsed.memory_poll_interval,
        memory_pressure::DEFAULT_POLL_INTERVAL
    );
}

#[test]
fn owned_gatekeeper_endpoint_cannot_be_combined_with_an_external_override() {
    assert_eq!(
        args(&["--owned-gatekeeper-socket", "/tmp/owned-review.sock"])
            .unwrap()
            .owned_gatekeeper_socket,
        Some(PathBuf::from("/tmp/owned-review.sock"))
    );
    assert!(args(&[
        "--owned-gatekeeper-socket",
        "/tmp/owned-review.sock",
        "--gatekeeper-socket",
        "/tmp/external-review.sock"
    ])
    .is_err());
    assert!(args(&["--owned-gatekeeper-socket"]).is_err());
}

#[test]
fn every_flag_is_parsed() {
    let parsed = args(&[
        "--socket",
        "/tmp/x.sock",
        "--control-socket",
        "/tmp/x-control.sock",
        "--width",
        "100",
        "--height",
        "50",
        "--frame-dir",
        "/tmp/frames",
        "--extension-manifest",
        "/tmp/extension.json",
        "--trusted-frontend",
        "--exit-on-stdin-eof",
        "--gatekeeper-socket",
        "/tmp/gatekeeper.sock",
        "--out-of-process-bluejs",
        "--compiler-mcp-socket",
        "/tmp/compiler-mcp.sock",
        "--debugger-socket",
        "/tmp/debugger.sock",
        "--debugger-static-metadata-inventory",
        "--debugger-static-metadata-summary",
        "--debugger-static-metadata-source-inventory",
        "--debugger-static-metadata-source-provenance",
        "--debugger-static-metadata-type-inventory",
        "--debugger-static-metadata-type-display",
        "--debugger-static-metadata-symbol-inventory",
        "--debugger-static-metadata-contract-inventory",
        "--debugger-static-metadata-contract-display",
        "--debugger-static-metadata-contract-validation",
        "--debugger-static-metadata-lowering-summary",
        "--debugger-static-metadata-symbol-display",
        "--debugger-static-metadata-symbol-location",
        "--debugger-static-metadata-safe-point-span",
        "--debugger-static-metadata-contract-location",
        "--debugger-static-metadata-symbol-type",
        "--debugger-static-metadata-symbol-contract",
        "--simulate-low-memory",
        "--memory-poll-interval-ms",
        "50",
    ])
    .unwrap();
    assert_eq!(
        parsed,
        Args {
            rendezvous_socket: PathBuf::from("/tmp/x.sock"),
            control_socket: PathBuf::from("/tmp/x-control.sock"),
            width: 100.0,
            height: 50.0,
            frame_dir: Some(PathBuf::from("/tmp/frames")),
            extension_manifest: Some(PathBuf::from("/tmp/extension.json")),
            trusted_frontend: true,
            no_page_scripts: false,
            no_script_process: false,
            exit_on_stdin_eof: true,
            gatekeeper_socket: Some(PathBuf::from("/tmp/gatekeeper.sock")),
            owned_gatekeeper_socket: None,
            out_of_process_bluejs: true,
            page_dom_bindings: false,
            emitted_blue_ts_classic: false,
            emitted_blue_ts_classic_page_console_ambient: false,
            emitted_blue_ts_classic_es5: false,
            emitted_blue_ts_classic_system: false,
            emitted_blue_ts_classic_legacy_decorators: false,
            emitted_blue_ts_classic_legacy_metadata: false,
            emitted_blue_ts_module: false,
            emitted_blue_ts_module_page_console_ambient: false,
            compiler_mcp_socket: Some(PathBuf::from("/tmp/compiler-mcp.sock")),
            compiler_catalog_file: None,
            page_http_policy_file: None,
            debugger_socket: Some(PathBuf::from("/tmp/debugger.sock")),
            debugger_bounded_values: false,
            debugger_generated_breakpoint: false,
            debugger_generated_paused_location: false,
            debugger_static_metadata_inventory: true,
            debugger_static_metadata_summary: true,
            debugger_static_metadata_source_inventory: true,
            debugger_static_metadata_source_provenance: true,
            debugger_static_metadata_type_inventory: true,
            debugger_static_metadata_type_display: true,
            debugger_static_metadata_symbol_inventory: true,
            debugger_static_metadata_contract_inventory: true,
            debugger_static_metadata_contract_display: true,
            debugger_static_metadata_contract_validation: true,
            debugger_static_metadata_lowering_summary: true,
            debugger_static_metadata_symbol_display: true,
            debugger_static_metadata_symbol_location: true,
            debugger_static_metadata_safe_point_span: true,
            debugger_static_metadata_source_breakpoint: false,
            debugger_static_metadata_source_span_step: false,
            debugger_static_metadata_contract_location: true,
            debugger_static_metadata_symbol_type: true,
            debugger_static_metadata_symbol_contract: true,
            debugger_static_scope_relation: false,
            simulate_low_memory: true,
            memory_poll_interval: Duration::from_millis(50),
            assistant_settings: None,
            assistant_bin: None,
            auto_update: None,
        }
    );
}

#[test]
fn assistant_flags_are_parsed_and_the_default_path_is_the_shared_default() {
    let none = args(&[]).unwrap();
    assert_eq!(none.assistant_settings, None);
    assert_eq!(none.assistant_bin, None);
    let explicit = args(&[
        "--assistant-settings",
        "/tmp/a.json",
        "--assistant-bin",
        "/tmp/assistant",
    ])
    .unwrap();
    assert_eq!(
        explicit.assistant_settings,
        Some(PathBuf::from("/tmp/a.json"))
    );
    assert_eq!(
        explicit.assistant_bin,
        Some(PathBuf::from("/tmp/assistant"))
    );
    let default = args(&["--assistant"]).unwrap();
    assert_eq!(
        default.assistant_settings,
        Some(blueice_assistant_settings::default_settings_path())
    );
    // An explicit path wins over `--assistant`, in either order.
    for flags in [
        ["--assistant", "--assistant-settings", "/tmp/a.json"],
        ["--assistant-settings", "/tmp/a.json", "--assistant"],
    ] {
        assert_eq!(
            args(&flags).unwrap().assistant_settings,
            Some(PathBuf::from("/tmp/a.json")),
            "{flags:?}"
        );
    }
    assert!(args(&["--assistant-settings"]).is_err());
}

#[test]
fn the_auto_update_interval_is_opt_in_and_must_be_positive() {
    assert_eq!(args(&[]).unwrap().auto_update, None);
    assert_eq!(
        args(&["--auto-update-secs", "30"]).unwrap().auto_update,
        Some(Duration::from_secs(30))
    );
    for bad in ["0", "soon", "-5"] {
        assert!(args(&["--auto-update-secs", bad]).is_err(), "{bad}");
    }
    assert!(args(&["--auto-update-secs"]).is_err());
}

#[test]
fn a_control_socket_flag_missing_its_value_is_an_error() {
    assert_eq!(
        args(&["--control-socket"]),
        Err("--control-socket requires a value".to_string())
    );
}

#[test]
fn a_non_numeric_memory_poll_interval_is_an_error() {
    assert_eq!(
        args(&["--memory-poll-interval-ms", "not-a-number"]),
        Err("--memory-poll-interval-ms must be a number".to_string())
    );
}

#[test]
fn a_flag_missing_its_value_is_an_error() {
    assert_eq!(
        args(&["--socket"]),
        Err("--socket requires a value".to_string())
    );
}

#[test]
fn a_non_numeric_width_is_an_error() {
    assert_eq!(
        args(&["--width", "not-a-number"]),
        Err("--width must be a number".to_string())
    );
}

#[test]
fn a_non_numeric_height_is_an_error() {
    assert_eq!(
        args(&["--height", "not-a-number"]),
        Err("--height must be a number".to_string())
    );
}

#[test]
fn an_unrecognized_flag_is_an_error() {
    assert_eq!(
        args(&["--bogus"]),
        Err("unrecognized argument: --bogus".to_string())
    );
}

#[test]
fn static_scope_relation_requires_independent_owner_prerequisites() {
    let flag = "--debugger-static-scope-relation";
    assert_eq!(
        args(&[flag]),
        Err(format!("{flag} requires --debugger-socket"))
    );
    let mut flags = vec!["--debugger-socket", "/tmp/debugger.sock", flag];
    assert_eq!(
        args(&flags),
        Err(format!(
            "{flag} requires --debugger-static-metadata-inventory"
        ))
    );
    flags.insert(flags.len() - 1, "--debugger-static-metadata-inventory");
    assert_eq!(
        args(&flags),
        Err(format!(
            "{flag} requires --debugger-static-metadata-type-inventory"
        ))
    );
    flags.insert(flags.len() - 1, "--debugger-static-metadata-type-inventory");
    assert_eq!(
        args(&flags),
        Err(format!(
            "{flag} requires --debugger-static-metadata-symbol-inventory"
        ))
    );
    flags.insert(
        flags.len() - 1,
        "--debugger-static-metadata-symbol-inventory",
    );
    let parsed = args(&flags).unwrap();
    assert!(parsed.debugger_static_scope_relation);
    assert!(!parsed.debugger_bounded_values);
    assert!(!args(&[]).unwrap().debugger_static_scope_relation);
}

#[test]
fn static_metadata_symbol_location_requires_its_owner_prerequisites() {
    assert_eq!(
        args(&[
            "--debugger-socket",
            "/tmp/debugger.sock",
            "--debugger-static-metadata-symbol-location",
        ]),
        Err(
            "--debugger-static-metadata-symbol-location requires --debugger-static-metadata-inventory"
                .to_string()
        )
    );
    assert_eq!(
        args(&[
            "--debugger-socket",
            "/tmp/debugger.sock",
            "--debugger-static-metadata-inventory",
            "--debugger-static-metadata-symbol-location",
        ]),
        Err(
            "--debugger-static-metadata-symbol-location requires --debugger-static-metadata-source-inventory"
                .to_string()
        )
    );
    let parsed = args(&[
        "--debugger-socket",
        "/tmp/debugger.sock",
        "--debugger-static-metadata-inventory",
        "--debugger-static-metadata-source-inventory",
        "--debugger-static-metadata-symbol-inventory",
        "--debugger-static-metadata-symbol-location",
    ])
    .unwrap();
    assert!(parsed.debugger_static_metadata_symbol_location);
}

#[test]
fn static_metadata_safe_point_span_requires_explicit_owner_prerequisites() {
    assert_eq!(
        args(&["--debugger-static-metadata-safe-point-span"]),
        Err("--debugger-static-metadata-safe-point-span requires --debugger-socket".to_string())
    );
    assert_eq!(
        args(&[
            "--debugger-socket", "/tmp/debugger.sock",
            "--debugger-static-metadata-safe-point-span",
        ]),
        Err("--debugger-static-metadata-safe-point-span requires --debugger-static-metadata-inventory".to_string())
    );
    assert_eq!(
        args(&[
            "--debugger-socket", "/tmp/debugger.sock",
            "--debugger-static-metadata-inventory", "--debugger-static-metadata-safe-point-span",
        ]),
        Err("--debugger-static-metadata-safe-point-span requires --debugger-static-metadata-source-inventory".to_string())
    );
    let parsed = args(&[
        "--debugger-socket",
        "/tmp/debugger.sock",
        "--debugger-static-metadata-inventory",
        "--debugger-static-metadata-source-inventory",
        "--debugger-static-metadata-safe-point-span",
    ])
    .unwrap();
    assert!(parsed.debugger_static_metadata_safe_point_span);
}

#[test]
fn static_metadata_source_breakpoint_requires_independent_owner_prerequisites() {
    let flag = "--debugger-static-metadata-source-breakpoint";
    assert_eq!(
        args(&[flag]),
        Err(format!("{flag} requires --debugger-socket"))
    );
    assert_eq!(
        args(&["--debugger-socket", "/tmp/debugger.sock", flag]),
        Err(format!(
            "{flag} requires --debugger-static-metadata-inventory"
        ))
    );
    assert_eq!(
        args(&[
            "--debugger-socket",
            "/tmp/debugger.sock",
            "--debugger-static-metadata-inventory",
            flag,
        ]),
        Err(format!(
            "{flag} requires --debugger-static-metadata-source-inventory"
        ))
    );
    let parsed = args(&[
        "--debugger-socket",
        "/tmp/debugger.sock",
        "--debugger-static-metadata-inventory",
        "--debugger-static-metadata-source-inventory",
        flag,
    ])
    .unwrap();
    assert!(parsed.debugger_static_metadata_source_breakpoint);
    assert!(!parsed.debugger_static_metadata_safe_point_span);
}

#[test]
fn static_metadata_source_span_step_requires_separate_owner_prerequisites() {
    let flag = "--debugger-static-metadata-source-span-step";
    assert_eq!(
        args(&[flag]),
        Err(format!("{flag} requires --debugger-socket"))
    );
    assert_eq!(
        args(&["--debugger-socket", "/tmp/debugger.sock", flag]),
        Err(format!(
            "{flag} requires --debugger-static-metadata-safe-point-span"
        ))
    );
    let parsed = args(&[
        "--debugger-socket",
        "/tmp/debugger.sock",
        "--debugger-static-metadata-inventory",
        "--debugger-static-metadata-source-inventory",
        "--debugger-static-metadata-safe-point-span",
        flag,
    ])
    .unwrap();
    assert!(parsed.debugger_static_metadata_source_span_step);
}

#[test]
fn static_metadata_contract_location_requires_its_owner_prerequisites() {
    assert_eq!(
        args(&["--debugger-static-metadata-contract-location"]),
        Err("--debugger-static-metadata-contract-location requires --debugger-socket".to_string())
    );
    assert_eq!(
        args(&[
            "--debugger-socket", "/tmp/debugger.sock",
            "--debugger-static-metadata-contract-location",
        ]),
        Err("--debugger-static-metadata-contract-location requires --debugger-static-metadata-inventory".to_string())
    );
    assert_eq!(
        args(&[
            "--debugger-socket", "/tmp/debugger.sock",
            "--debugger-static-metadata-inventory",
            "--debugger-static-metadata-contract-location",
        ]),
        Err("--debugger-static-metadata-contract-location requires --debugger-static-metadata-source-inventory".to_string())
    );
    assert_eq!(
        args(&[
            "--debugger-socket", "/tmp/debugger.sock",
            "--debugger-static-metadata-inventory",
            "--debugger-static-metadata-source-inventory",
            "--debugger-static-metadata-contract-location",
        ]),
        Err("--debugger-static-metadata-contract-location requires --debugger-static-metadata-contract-inventory".to_string())
    );
    assert!(
        args(&[
            "--debugger-socket",
            "/tmp/debugger.sock",
            "--debugger-static-metadata-inventory",
            "--debugger-static-metadata-source-inventory",
            "--debugger-static-metadata-contract-inventory",
            "--debugger-static-metadata-contract-location",
        ])
        .unwrap()
        .debugger_static_metadata_contract_location
    );
}

#[test]
fn static_metadata_symbol_type_requires_its_owner_prerequisites() {
    assert_eq!(
        args(&[
            "--debugger-socket",
            "/tmp/debugger.sock",
            "--debugger-static-metadata-symbol-type",
        ]),
        Err(
            "--debugger-static-metadata-symbol-type requires --debugger-static-metadata-inventory"
                .to_string()
        )
    );
    assert_eq!(
        args(&[
            "--debugger-socket",
            "/tmp/debugger.sock",
            "--debugger-static-metadata-inventory",
            "--debugger-static-metadata-symbol-type",
        ]),
        Err(
            "--debugger-static-metadata-symbol-type requires --debugger-static-metadata-type-inventory"
                .to_string()
        )
    );
    assert_eq!(
        args(&[
            "--debugger-socket",
            "/tmp/debugger.sock",
            "--debugger-static-metadata-inventory",
            "--debugger-static-metadata-type-inventory",
            "--debugger-static-metadata-symbol-type",
        ]),
        Err(
            "--debugger-static-metadata-symbol-type requires --debugger-static-metadata-symbol-inventory"
                .to_string()
        )
    );
    let parsed = args(&[
        "--debugger-socket",
        "/tmp/debugger.sock",
        "--debugger-static-metadata-inventory",
        "--debugger-static-metadata-type-inventory",
        "--debugger-static-metadata-symbol-inventory",
        "--debugger-static-metadata-symbol-type",
    ])
    .unwrap();
    assert!(parsed.debugger_static_metadata_symbol_type);
}

#[test]
fn static_metadata_symbol_contract_requires_its_owner_prerequisites() {
    assert_eq!(
        args(&[
            "--debugger-socket",
            "/tmp/debugger.sock",
            "--debugger-static-metadata-symbol-contract",
        ]),
        Err("--debugger-static-metadata-symbol-contract requires --debugger-static-metadata-inventory".to_string())
    );
    assert_eq!(
        args(&[
            "--debugger-socket",
            "/tmp/debugger.sock",
            "--debugger-static-metadata-inventory",
            "--debugger-static-metadata-symbol-contract",
        ]),
        Err("--debugger-static-metadata-symbol-contract requires --debugger-static-metadata-symbol-inventory".to_string())
    );
    assert_eq!(
        args(&[
            "--debugger-socket",
            "/tmp/debugger.sock",
            "--debugger-static-metadata-inventory",
            "--debugger-static-metadata-symbol-inventory",
            "--debugger-static-metadata-symbol-contract",
        ]),
        Err("--debugger-static-metadata-symbol-contract requires --debugger-static-metadata-contract-inventory".to_string())
    );
    let parsed = args(&[
        "--debugger-socket",
        "/tmp/debugger.sock",
        "--debugger-static-metadata-inventory",
        "--debugger-static-metadata-symbol-inventory",
        "--debugger-static-metadata-contract-inventory",
        "--debugger-static-metadata-symbol-contract",
    ])
    .unwrap();
    assert!(parsed.debugger_static_metadata_symbol_contract);
}

#[test]
fn page_scripts_can_be_left_off_for_the_core_it_starts() {
    assert!(!args(&[]).unwrap().no_page_scripts);
    assert!(args(&["--no-page-scripts"]).unwrap().no_page_scripts);
}

#[test]
fn page_scripts_can_be_kept_on_a_thread_of_the_core() {
    assert!(!args(&[]).unwrap().no_script_process);
    assert!(args(&["--no-script-process"]).unwrap().no_script_process);
}
