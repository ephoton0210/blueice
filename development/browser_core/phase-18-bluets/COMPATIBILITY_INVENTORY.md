# BlueTS compatibility inventory against pinned TypeScript 5.9.3 (J.6.1)

**Status: full `tsc` parity is not claimed and must not be advertised.** BlueTS is a checked,
emitting TypeScript front end for a defined subset of the language. Every form in that subset is
compared with the pinned 5.9.3 compiler by the differential suites in section 1, and everything
outside it is refused with a diagnostic (section 4) or is listed as an open gap (section 3). The
claim "full parity" is the conjunction of J.6.1 to J.6.3 *and* no open required gap; section 3
has required gaps open, so it stays closed.

K.1–K.14 are complete within their measured subsets and decision scope. K.13.2 confirms the four
hosted oracle legs (Ubuntu, macOS, Windows x86_64 and Windows arm64) in
[run 38877729768](https://github.com/ephoton0210/blueice/actions/runs/38877729768)
at `d4b13ff5e`; this is an oracle result, not a claim that the entire workflow
or the later K.13.4 source has passed that run. AC-K14.2's versioned case-rate
measurement is complete. AC-K14.3 uses the user's accepted Windows VM/local gates.
AC-K14.4 row accounting, AC-K14.5's scoped decision and AC-K14.6's four-document
consistency verification are complete. Broader required G-* gaps remain open.

The authority for every expectation is the pinned `typescript@5.9.3` executable (`BLUEICE_BLUETSC_ORACLE`),
not documentation. Section 1 is generated from one committed Git tree using a
Rust syntax parser, including tests in external modules, not a grep over text.
Section 4 is `python3 tools/inventory_refusals.py` over production source.
CI runs the ignored suites on four oracle platforms; the Windows legs report
their Unix-only exclusions explicitly (`.github/workflows/ci.yml`, job
`typescript-oracle`). Suite/function counts in section 1 are not a substitute
for K.14.2's versioned program/configuration denominators or agreement rates.
An agreement is limited to the properties asserted by that named suite
(for example diagnostics, execution, declarations or source-map metadata),
not universal byte-for-byte output or language-wide equivalence.
Broader unmeasured gaps in section 3 remain outside this finite case set;
the agreement percentage does not close them.

<!-- BEGIN CURRENT BLUETS STATUS -->

**Current BlueTS / BlueTSC compatibility status (2026-12-14).**
**Full TypeScript parity: OFF; do not advertise full parity.**

Pinned compiler: **TypeScript 5.9.3**. **N = 43,628 suite-qualified
case assertions**, not unique programs or a percentage of the TypeScript language.

| Current measurement | Count / scope |
| --- | --- |
| Direct agreement | 42,601/42,619 (99.9578%); 11 open, 7 refused observations |
| Separate controls | 633 native-reference + 376 BlueTS owner = 1,009; excluded from direct agreement |
| Case labels | 43,610 scoped closed (including controls), 11 open, 7 refused |
| Suite inventory | 194 suites / 399 ignored Rust functions; not a case denominator |
| Suite labels | 189 scoped closed, 2 open, 3 refused |
| Broader G-* feature rows | 23 total: 1 scoped closed, 22 open |
| Direct BlueJS runtime profile | Open; separate from the TypeScript comparison claim |
| Source refusal sites | 230 in 11 areas; condition-specific locations, not extra failing cases |

All 43,628 recorded case expectations pass; expected differences/refusals are not
agreements. The complete case measurement is **darwin-arm64**, not all-platform proof.
Accepted baseline runtime evidence (AC-K14.3; its recorded source): Windows
x86_64 VM **82/82** core oracles plus the complete local test gate. This is not
a new Windows run for the compiler/oracle source below. Hosted CI and coverage
are supplementary, not prerequisites. This consistency check does not rerun
those runtime gates.

Compiler/oracle source: `backend-tree:db0772155faec5c7daa13748153e340cd262b152`.
Input graph SHA-256: `ac0bd4589f560b39c551de2ef612941573794602810617d3a26fee35348bdb08`.
Versioned authorities: `COMPATIBILITY_CASES.json`, `COMPATIBILITY_SUITES.json`
and `COMPATIBILITY_MEASUREMENT.json` in `development/browser_core/phase-18-bluets/`.
Older dated measurements below retain their original scope; they are not this current summary.

<!-- END CURRENT BLUETS STATUS -->

The GC3 diagnostic path correction changes a regular Rust test outside the 194
oracle suites. The GM1 change uses the shared path helper to check the selected
files in the Windows `--listFiles` owner control. The 194 suites retain their
test names, fixtures and 43,628 case assertions. The complete execution and
the 767 regular and 399 pinned local replay results are recorded under
`source_equivalence` in `COMPATIBILITY_MEASUREMENT.json`.
The updated GM1 suite passed all 13 tests on macOS with Rust 1.96. On Windows
x64, the native CLI replay reproduced both original assertions and verified
the normalized file sets and TypeScript sibling removal and restoration.
The changed GC3 harness passed all nine tests on macOS and Windows x64.

**Same-source Windows follow-up (2026-11-26):** P0-K source `backend-tree:f37bddc3ad3d842b3dcf261e7c6e6fedcca1290e` passes all **78 compiler cohorts, 82 core oracles and 25 path cases** on the Windows x86_64 VM. The [acceptance](ERASED_TYPE_REGIONS_ACCEPTANCE.md), [measurements](ERASED_TYPE_REGIONS_MEASUREMENT.json) and [final review](ERASED_TYPE_REGIONS_FINAL_REVIEW.json) bind the actual compiler and full source. This is a finite Windows regression profile; the full 43,628-case measurement above retains its darwin-arm64 scope. All 22 broader rows remain open.


<!-- BEGIN GM3 CURRENT PLATFORM EVIDENCE -->

**Current platform regression (2026-11-09):** source `backend-tree:ad7f2dc43c2b7f2eefcaadf97312ee7d8da68fb3` passes Windows x86_64 symlink 25/25 and core oracle 82/82 plus the complete local gates after the module split. All 14,605 files in the recorded source-archive-plus-patches manifest match their expected hashes. [Current modularization acceptance](MODULARIZATION_MEASUREMENT.json) retains fresh commands and raw evidence; the [original G-M3 acceptance](GM3_CURRENT_INTEGRATION_MEASUREMENT.json) keeps its prior recorded source. Broader platform/toolchain combinations remain open.

<!-- END GM3 CURRENT PLATFORM EVIDENCE -->

## 1. What is compared with `tsc`, and how

<!-- BEGIN GENERATED K14 SUITES -->

Generated by `cargo run -p blueice-bluets --example compatibility_inventory -- --write backend-tree:db0772155faec5c7daa13748153e340cd262b152`.

Immutable backend tree: `backend-tree:db0772155faec5c7daa13748153e340cd262b152`. Pinned compiler: TypeScript **5.9.3**.
Input graph SHA-256: `ac0bd4589f560b39c551de2ef612941573794602810617d3a26fee35348bdb08`.

**194 Cargo integration suites, 399 ignored Rust test functions.**
These are harness counts, not program/configuration denominators or a pass rate.
Unix-only tests remain included in this source inventory; platform selection is separate.
The complete function names and Git blob ids of each harness's literal include/module closure
are versioned in [COMPATIBILITY_SUITES.json](COMPATIBILITY_SUITES.json).

Row labels apply only to the measured case properties, not every possible program in a harness.
Without a source-matched complete measurement a source row stays open.

| Harness (repository-relative) | Ignored Rust functions | Status | Evidence |
| --- | ---: | --- | --- |
| `backend/bluets-bluejs/tests/async_generator_targets.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/0) |
| `backend/bluets-bluejs/tests/async_targets.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/1) |
| `backend/bluets-bluejs/tests/decorators_direct.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/2) |
| `backend/bluets-bluejs/tests/emitted_target_editions.rs` | 4 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/3) |
| `backend/bluets-bluejs/tests/es5_scope_targets.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/4) |
| `backend/bluets-bluejs/tests/explicit_this_parameters.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/5) |
| `backend/bluets-bluejs/tests/exponentiation_targets.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/6) |
| `backend/bluets-bluejs/tests/jsx_direct.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/7) |
| `backend/bluets-bluejs/tests/logical_assignment_targets.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/8) |
| `backend/bluets-bluejs/tests/namespace_parity.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/9) |
| `backend/bluets-bluejs/tests/optional_targets.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/10) |
| `backend/bluets-bluejs/tests/rest_array_parameters.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/11) |
| `backend/bluets-bluejs/tests/target_syntax_profiles.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/12) |
| `backend/bluets-bluejs/tests/template_suspension_order.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/13) |
| `backend/bluets-bluejs/tests/variable_patterns.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/14) |
| `backend/bluets/tests/ambient_checker_matrix.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/15) |
| `backend/bluets/tests/assertion_results.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/16) |
| `backend/bluets/tests/async_generator_context.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/17) |
| `backend/bluets/tests/callable_utilities.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/18) |
| `backend/bluets/tests/catch_flow_context.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/19) |
| `backend/bluets/tests/class_checker_matrix.rs` | 1 | refused | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/20) |
| `backend/bluets/tests/class_downlevel_oracle.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/21) |
| `backend/bluets/tests/class_dynamic_checker_matrix.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/22) |
| `backend/bluets/tests/class_modifiers.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/23) |
| `backend/bluets/tests/class_modifiers_checker_matrix.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/24) |
| `backend/bluets/tests/class_retirement_checker_matrix.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/25) |
| `backend/bluets/tests/cli_surface.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/26) |
| `backend/bluets/tests/commonjs_oracle.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/27) |
| `backend/bluets/tests/compatibility_checker_matrix.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/28) |
| `backend/bluets/tests/conditional_inference.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/29) |
| `backend/bluets/tests/contextual_member_results.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/30) |
| `backend/bluets/tests/contextual_type_imports.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/31) |
| `backend/bluets/tests/declaration_inference.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/32) |
| `backend/bluets/tests/declaration_options.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/33) |
| `backend/bluets/tests/decorator_residuals.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/34) |
| `backend/bluets/tests/decorator_targets.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/35) |
| `backend/bluets/tests/decorator_typing.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/36) |
| `backend/bluets/tests/decorators_checker_matrix.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/37) |
| `backend/bluets/tests/decorators_oracle.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/38) |
| `backend/bluets/tests/default_generators.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/39) |
| `backend/bluets/tests/defu_prerequisites.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/40) |
| `backend/bluets/tests/diagnostic_source_families.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/41) |
| `backend/bluets/tests/diagnostics_matrix.rs` | 1 | refused | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/42) |
| `backend/bluets/tests/diagnostics_presentation.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/43) |
| `backend/bluets/tests/diagnostics_projects.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/44) |
| `backend/bluets/tests/enum_checker_matrix.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/45) |
| `backend/bluets/tests/enum_oracle.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/46) |
| `backend/bluets/tests/erased_type_regions.rs` | 1 | open | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/47) |
| `backend/bluets/tests/explicit_this_context.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/48) |
| `backend/bluets/tests/gc1_explain_files.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/49) |
| `backend/bluets/tests/gc1_object_generic_methods.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/50) |
| `backend/bluets/tests/gc1_source_diagnostics.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/51) |
| `backend/bluets/tests/gc3_compositions.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/52) |
| `backend/bluets/tests/gc3_decorated_parameter_properties.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/53) |
| `backend/bluets/tests/gd1_declarations.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/54) |
| `backend/bluets/tests/gd2_declaration_maps.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/55) |
| `backend/bluets/tests/ge1_downlevel.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/56) |
| `backend/bluets/tests/ge2_module_helpers.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/57) |
| `backend/bluets/tests/ge3_decorator_compositions.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/58) |
| `backend/bluets/tests/ge4_declaration_options.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/59) |
| `backend/bluets/tests/ge5_async_arrow_family.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/60) |
| `backend/bluets/tests/ge5_async_arrow_finally_endpoints.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/61) |
| `backend/bluets/tests/ge5_async_arrow_finally_family.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/62) |
| `backend/bluets/tests/ge5_async_class_method_family.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/63) |
| `backend/bluets/tests/ge5_async_generator_family.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/64) |
| `backend/bluets/tests/ge5_async_generator_g2_endpoints.rs` | 3 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/65) |
| `backend/bluets/tests/ge5_async_generator_g2_family.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/66) |
| `backend/bluets/tests/ge5_async_generator_operands.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/67) |
| `backend/bluets/tests/ge5_async_generator_runtime.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/68) |
| `backend/bluets/tests/ge5_async_method_family.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/69) |
| `backend/bluets/tests/ge5_async_super_family.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/70) |
| `backend/bluets/tests/ge5_binding_maps.rs` | 5 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/71) |
| `backend/bluets/tests/ge5_class_expressions.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/72) |
| `backend/bluets/tests/ge5_class_maps.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/73) |
| `backend/bluets/tests/ge5_class_retained.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/74) |
| `backend/bluets/tests/ge5_decorator_adjacent_observations.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/75) |
| `backend/bluets/tests/ge5_double_accessor_family.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/76) |
| `backend/bluets/tests/ge5_generator_switch_endpoints.rs` | 4 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/77) |
| `backend/bluets/tests/ge5_generator_switch_family.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/78) |
| `backend/bluets/tests/ge5_helper_collision_family.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/79) |
| `backend/bluets/tests/ge5_helper_collision_maps.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/80) |
| `backend/bluets/tests/ge5_helper_provider_globals.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/81) |
| `backend/bluets/tests/ge5_interop_expression_maps.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/82) |
| `backend/bluets/tests/ge5_interop_module_maps.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/83) |
| `backend/bluets/tests/ge5_iteration_maps.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/84) |
| `backend/bluets/tests/ge5_legacy_class_phase.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/85) |
| `backend/bluets/tests/ge5_legacy_decorator_module_maps.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/86) |
| `backend/bluets/tests/ge5_lexical_arrow_driver.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/87) |
| `backend/bluets/tests/ge5_lexical_arrow_family.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/88) |
| `backend/bluets/tests/ge5_literal_accessor_module_maps.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/89) |
| `backend/bluets/tests/ge5_literal_auto_accessor_module_maps.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/90) |
| `backend/bluets/tests/ge5_literal_decorator_module_maps.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/91) |
| `backend/bluets/tests/ge5_literal_method_family.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/92) |
| `backend/bluets/tests/ge5_literal_replacement_module_maps.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/93) |
| `backend/bluets/tests/ge5_metadata_callable.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/94) |
| `backend/bluets/tests/ge5_metadata_class_alias.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/95) |
| `backend/bluets/tests/ge5_metadata_classes.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/96) |
| `backend/bluets/tests/ge5_metadata_import_type.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/97) |
| `backend/bluets/tests/ge5_metadata_inline_type.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/98) |
| `backend/bluets/tests/ge5_metadata_interface.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/99) |
| `backend/bluets/tests/ge5_metadata_local_alias.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/100) |
| `backend/bluets/tests/ge5_metadata_namespace_reexport.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/101) |
| `backend/bluets/tests/ge5_metadata_nullable.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/102) |
| `backend/bluets/tests/ge5_metadata_numeric_enum.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/103) |
| `backend/bluets/tests/ge5_metadata_primitive.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/104) |
| `backend/bluets/tests/ge5_metadata_reexport.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/105) |
| `backend/bluets/tests/ge5_metadata_string_enum.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/106) |
| `backend/bluets/tests/ge5_object_maps.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/107) |
| `backend/bluets/tests/ge5_private_accessor_family.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/108) |
| `backend/bluets/tests/ge5_retained_decorator_maps.rs` | 4 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/109) |
| `backend/bluets/tests/ge5_safe_home_object.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/110) |
| `backend/bluets/tests/ge5_source_maps.rs` | 21 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/111) |
| `backend/bluets/tests/ge5_standard_decorator_family.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/112) |
| `backend/bluets/tests/ge5_static_super_complete_family.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/113) |
| `backend/bluets/tests/ge5_static_super_family.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/114) |
| `backend/bluets/tests/gm1_resolver_compositions.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/115) |
| `backend/bluets/tests/gm2_build_interop.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/116) |
| `backend/bluets/tests/gm2_incremental_options.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/117) |
| `backend/bluets/tests/gt10_import_types.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/118) |
| `backend/bluets/tests/gt1_declaration_order.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/119) |
| `backend/bluets/tests/gt1_flow.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/120) |
| `backend/bluets/tests/gt2_inference.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/121) |
| `backend/bluets/tests/gt3_operators.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/122) |
| `backend/bluets/tests/gt4_overload_chains.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/123) |
| `backend/bluets/tests/gt5_compositions.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/124) |
| `backend/bluets/tests/gt6_structural.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/125) |
| `backend/bluets/tests/gt7_library_manifest.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/126) |
| `backend/bluets/tests/gt8_return_context.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/127) |
| `backend/bluets/tests/gt9_classes.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/128) |
| `backend/bluets/tests/guards_checker_matrix.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/129) |
| `backend/bluets/tests/higher_order_inference.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/130) |
| `backend/bluets/tests/immutable_checker_matrix.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/131) |
| `backend/bluets/tests/imported_value_checker_matrix.rs` | 3 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/132) |
| `backend/bluets/tests/indexed_call_context.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/133) |
| `backend/bluets/tests/inference_checker_matrix.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/134) |
| `backend/bluets/tests/inferred_return_checker_matrix.rs` | 4 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/135) |
| `backend/bluets/tests/json_default_binding.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/136) |
| `backend/bluets/tests/jsx_checker_matrix.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/137) |
| `backend/bluets/tests/jsx_oracle.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/138) |
| `backend/bluets/tests/jsx_runtime_namespace.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/139) |
| `backend/bluets/tests/jsx_typing_extras.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/140) |
| `backend/bluets/tests/legacy_decorators_checker_matrix.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/141) |
| `backend/bluets/tests/legacy_decorators_oracle.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/142) |
| `backend/bluets/tests/mapped_inference.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/143) |
| `backend/bluets/tests/module_exports_checker_matrix.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/144) |
| `backend/bluets/tests/module_script_helpers.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/145) |
| `backend/bluets/tests/module_systems.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/146) |
| `backend/bluets/tests/module_type_resolution.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/147) |
| `backend/bluets/tests/module_types_checker_matrix.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/148) |
| `backend/bluets/tests/more_types_checker_matrix.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/149) |
| `backend/bluets/tests/namespace_checker_matrix.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/150) |
| `backend/bluets/tests/namespace_declaration_oracle.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/151) |
| `backend/bluets/tests/namespace_oracle.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/152) |
| `backend/bluets/tests/narrowing_checker_matrix.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/153) |
| `backend/bluets/tests/noinfer.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/154) |
| `backend/bluets/tests/nonnullable_awaited.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/155) |
| `backend/bluets/tests/object_method_context.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/156) |
| `backend/bluets/tests/operators_checker_matrix.rs` | 3 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/157) |
| `backend/bluets/tests/option_combinations_oracle.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/158) |
| `backend/bluets/tests/output_options.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/159) |
| `backend/bluets/tests/output_validation.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/160) |
| `backend/bluets/tests/overloads_checker_matrix.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/161) |
| `backend/bluets/tests/package_extras.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/162) |
| `backend/bluets/tests/path_extras.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/163) |
| `backend/bluets/tests/project_build_corrupt_state.rs` | 3 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/164) |
| `backend/bluets/tests/project_build_equivalence.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/165) |
| `backend/bluets/tests/project_build_errors.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/166) |
| `backend/bluets/tests/project_build_freshness.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/167) |
| `backend/bluets/tests/project_build_invalidation.rs` | 2 | open | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/168) |
| `backend/bluets/tests/project_build_order.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/169) |
| `backend/bluets/tests/project_build_watch.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/170) |
| `backend/bluets/tests/project_cache_key.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/171) |
| `backend/bluets/tests/project_config.rs` | 3 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/172) |
| `backend/bluets/tests/project_reference_owner_gate.rs` | 1 | refused | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/173) |
| `backend/bluets/tests/project_referenced_declarations.rs` | 4 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/174) |
| `backend/bluets/tests/project_references.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/175) |
| `backend/bluets/tests/receiver_parameter_boundaries.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/176) |
| `backend/bluets/tests/receiver_utilities.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/177) |
| `backend/bluets/tests/rest_array_context.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/178) |
| `backend/bluets/tests/source_extras.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/179) |
| `backend/bluets/tests/source_map_publication.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/180) |
| `backend/bluets/tests/source_map_tokens_oracle.rs` | 9 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/181) |
| `backend/bluets/tests/standard_library_checker_matrix.rs` | 3 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/182) |
| `backend/bluets/tests/strictness_controls.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/183) |
| `backend/bluets/tests/strictness_flags.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/184) |
| `backend/bluets/tests/string_intrinsics.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/185) |
| `backend/bluets/tests/symbolic_keys.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/186) |
| `backend/bluets/tests/target_library_options.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/187) |
| `backend/bluets/tests/target_protocols.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/188) |
| `backend/bluets/tests/targets_checker_matrix.rs` | 5 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/189) |
| `backend/bluets/tests/template_constant_context.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/190) |
| `backend/bluets/tests/typescript_oracle.rs` | 82 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/191) |
| `backend/bluets/tests/unknown_name_checker_matrix.rs` | 2 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/192) |
| `backend/bluets/tests/variable_pattern_context.rs` | 1 | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/193) |

The versioned `typescript_oracle/` corpus has **3392 top-level fixture directories**.
The shared diagnostic record contains **3182 unique programs, 221 templates, 1855 accepts and 1327 rejects**.
These overlapping observations must not be added to the harness count or to each other.

<!-- END GENERATED K14 SUITES -->

<!-- BEGIN GENERATED K14 CASES -->

### Versioned case pass rate (AC-K14.2)

Pinned TypeScript **5.9.3**; source `backend-tree:db0772155faec5c7daa13748153e340cd262b152`; measured on `darwin-arm64`.
[COMPATIBILITY_CASES.json](COMPATIBILITY_CASES.json) lists every suite-qualified case and its origin selector.
[COMPATIBILITY_MEASUREMENT.json](COMPATIBILITY_MEASUREMENT.json) records the complete suite run and per-log SHA-256.

Case assertions: **43628 / 43628 (100.0000%)**. Direct agreements: **42601 / 42619 (99.9578%)**, with **11 open** and **7 refused** comparisons.
**633 native reference controls** and **376 BlueTS-only owner controls** are listed separately and never inflate direct agreement.

A case is a versioned program/matrix row or an explicit supplemental program/configuration probe, not a Rust test function or a compiler invocation.
Inputs overlap across suites; these are observations, not globally unique programs or a percentage of the TypeScript language.
Rechecking a row's fields, repeating a deterministic compile, or comparing native/BlueTS output directories does not add a case.
Explicit configuration axes are expanded. A passing assertion can confirm a documented gap/refusal; it is not an agreement.
Fixture columns count unique versioned fixture-definition directories (including record files); inline-only programs may have none.
This measurement is Unix-scoped; Windows exclusions are not silently credited. Full parity remains off.

Every row has a closed/open/refused label and evidence pointer in the schema-2 case inventory.
Closed means only the asserted finite properties (or explicitly scoped reference/owner controls); it is not whole-feature parity.
Suite status is open if any case is open, otherwise refused if any case is refused, otherwise closed.

| Suite | Status | Evidence | Case assertions | Direct agreement | Open | Refused | Native / owner controls | Fixture dirs |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `bluets-bluejs/tests/async_generator_targets` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/0) | 1 / 1 | 1 / 1 | 0 | 0 | 0 / 0 | 1 |
| `bluets-bluejs/tests/async_targets` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/1) | 1 / 1 | 1 / 1 | 0 | 0 | 0 / 0 | 1 |
| `bluets-bluejs/tests/decorators_direct` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/2) | 6 / 6 | 6 / 6 | 0 | 0 | 0 / 0 | 0 |
| `bluets-bluejs/tests/emitted_target_editions` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/3) | 601 / 601 | 601 / 601 | 0 | 0 | 0 / 0 | 602 |
| `bluets-bluejs/tests/es5_scope_targets` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/4) | 1 / 1 | 1 / 1 | 0 | 0 | 0 / 0 | 1 |
| `bluets-bluejs/tests/explicit_this_parameters` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/5) | 1 / 1 | 1 / 1 | 0 | 0 | 0 / 0 | 1 |
| `bluets-bluejs/tests/exponentiation_targets` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/6) | 2 / 2 | 2 / 2 | 0 | 0 | 0 / 0 | 1 |
| `bluets-bluejs/tests/jsx_direct` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/7) | 9 / 9 | 9 / 9 | 0 | 0 | 0 / 0 | 0 |
| `bluets-bluejs/tests/logical_assignment_targets` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/8) | 1 / 1 | 1 / 1 | 0 | 0 | 0 / 0 | 1 |
| `bluets-bluejs/tests/namespace_parity` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/9) | 7 / 7 | 7 / 7 | 0 | 0 | 0 / 0 | 0 |
| `bluets-bluejs/tests/optional_targets` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/10) | 1 / 1 | 1 / 1 | 0 | 0 | 0 / 0 | 1 |
| `bluets-bluejs/tests/rest_array_parameters` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/11) | 1 / 1 | 1 / 1 | 0 | 0 | 0 / 0 | 1 |
| `bluets-bluejs/tests/target_syntax_profiles` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/12) | 605 / 605 | 605 / 605 | 0 | 0 | 0 / 0 | 1 |
| `bluets-bluejs/tests/template_suspension_order` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/13) | 2 / 2 | 2 / 2 | 0 | 0 | 0 / 0 | 1 |
| `bluets-bluejs/tests/variable_patterns` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/14) | 1 / 1 | 1 / 1 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ambient_checker_matrix` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/15) | 80 / 80 | 80 / 80 | 0 | 0 | 0 / 0 | 81 |
| `bluets/tests/assertion_results` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/16) | 216 / 216 | 136 / 136 | 0 | 0 | 0 / 80 | 2 |
| `bluets/tests/async_generator_context` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/17) | 6 / 6 | 6 / 6 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/callable_utilities` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/18) | 156 / 156 | 156 / 156 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/catch_flow_context` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/19) | 12 / 12 | 12 / 12 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/class_checker_matrix` | refused | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/20) | 523 / 523 | 522 / 523 | 0 | 1 | 0 / 0 | 508 |
| `bluets/tests/class_downlevel_oracle` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/21) | 30 / 30 | 30 / 30 | 0 | 0 | 0 / 0 | 6 |
| `bluets/tests/class_dynamic_checker_matrix` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/22) | 160 / 160 | 160 / 160 | 0 | 0 | 0 / 0 | 161 |
| `bluets/tests/class_modifiers` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/23) | 12 / 12 | 12 / 12 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/class_modifiers_checker_matrix` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/24) | 95 / 95 | 95 / 95 | 0 | 0 | 0 / 0 | 96 |
| `bluets/tests/class_retirement_checker_matrix` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/25) | 35 / 35 | 35 / 35 | 0 | 0 | 0 / 0 | 36 |
| `bluets/tests/cli_surface` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/26) | 30 / 30 | 30 / 30 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/commonjs_oracle` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/27) | 6 / 6 | 6 / 6 | 0 | 0 | 0 / 0 | 0 |
| `bluets/tests/compatibility_checker_matrix` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/28) | 88 / 88 | 88 / 88 | 0 | 0 | 0 / 0 | 89 |
| `bluets/tests/conditional_inference` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/29) | 396 / 396 | 384 / 384 | 0 | 0 | 0 / 12 | 1 |
| `bluets/tests/contextual_member_results` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/30) | 164 / 164 | 160 / 160 | 0 | 0 | 0 / 4 | 1 |
| `bluets/tests/contextual_type_imports` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/31) | 4 / 4 | 4 / 4 | 0 | 0 | 0 / 0 | 0 |
| `bluets/tests/declaration_inference` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/32) | 84 / 84 | 84 / 84 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/declaration_options` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/33) | 48 / 48 | 48 / 48 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/decorator_residuals` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/34) | 264 / 264 | 264 / 264 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/decorator_targets` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/35) | 880 / 880 | 880 / 880 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/decorator_typing` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/36) | 60 / 60 | 60 / 60 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/decorators_checker_matrix` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/37) | 32 / 32 | 32 / 32 | 0 | 0 | 0 / 0 | 33 |
| `bluets/tests/decorators_oracle` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/38) | 23 / 23 | 23 / 23 | 0 | 0 | 0 / 0 | 0 |
| `bluets/tests/default_generators` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/39) | 8 / 8 | 8 / 8 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/defu_prerequisites` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/40) | 49 / 49 | 49 / 49 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/diagnostic_source_families` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/41) | 97 / 97 | 97 / 97 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/diagnostics_matrix` | refused | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/42) | 3182 / 3182 | 3181 / 3182 | 0 | 1 | 0 / 0 | 3120 |
| `bluets/tests/diagnostics_presentation` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/43) | 22 / 22 | 22 / 22 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/diagnostics_projects` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/44) | 867 / 867 | 867 / 867 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/enum_checker_matrix` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/45) | 57 / 57 | 57 / 57 | 0 | 0 | 0 / 0 | 51 |
| `bluets/tests/enum_oracle` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/46) | 12 / 12 | 12 / 12 | 0 | 0 | 0 / 0 | 3 |
| `bluets/tests/erased_type_regions` | open | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/47) | 136 / 136 | 124 / 136 | 8 | 4 | 0 / 0 | 2 |
| `bluets/tests/explicit_this_context` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/48) | 13 / 13 | 13 / 13 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/gc1_explain_files` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/49) | 5 / 5 | 4 / 4 | 0 | 0 | 0 / 1 | 1 |
| `bluets/tests/gc1_object_generic_methods` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/50) | 56 / 56 | 53 / 53 | 0 | 0 | 0 / 3 | 1 |
| `bluets/tests/gc1_source_diagnostics` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/51) | 27 / 27 | 27 / 27 | 0 | 0 | 0 / 0 | 2 |
| `bluets/tests/gc3_compositions` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/52) | 296 / 296 | 220 / 220 | 0 | 0 | 0 / 76 | 1 |
| `bluets/tests/gc3_decorated_parameter_properties` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/53) | 12 / 12 | 0 / 0 | 0 | 0 | 0 / 12 | 0 |
| `bluets/tests/gd1_declarations` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/54) | 421 / 421 | 416 / 416 | 0 | 0 | 0 / 5 | 1 |
| `bluets/tests/gd2_declaration_maps` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/55) | 398 / 398 | 392 / 392 | 0 | 0 | 0 / 6 | 1 |
| `bluets/tests/ge1_downlevel` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/56) | 582 / 582 | 576 / 576 | 0 | 0 | 0 / 6 | 1 |
| `bluets/tests/ge2_module_helpers` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/57) | 2610 / 2610 | 2586 / 2586 | 0 | 0 | 18 / 6 | 1 |
| `bluets/tests/ge3_decorator_compositions` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/58) | 1006 / 1006 | 924 / 924 | 0 | 0 | 76 / 6 | 1 |
| `bluets/tests/ge4_declaration_options` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/59) | 1542 / 1542 | 1536 / 1536 | 0 | 0 | 0 / 6 | 1 |
| `bluets/tests/ge5_async_arrow_family` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/60) | 27 / 27 | 27 / 27 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_async_arrow_finally_endpoints` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/61) | 363 / 363 | 363 / 363 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_async_arrow_finally_family` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/62) | 363 / 363 | 363 / 363 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_async_class_method_family` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/63) | 51 / 51 | 51 / 51 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_async_generator_family` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/64) | 27 / 27 | 27 / 27 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_async_generator_g2_endpoints` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/65) | 423 / 423 | 423 / 423 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_async_generator_g2_family` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/66) | 363 / 363 | 363 / 363 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_async_generator_operands` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/67) | 27 / 27 | 27 / 27 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_async_generator_runtime` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/68) | 27 / 27 | 27 / 27 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_async_method_family` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/69) | 27 / 27 | 27 / 27 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_async_super_family` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/70) | 51 / 51 | 51 / 51 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_binding_maps` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/71) | 159 / 159 | 159 / 159 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_class_expressions` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/72) | 140 / 140 | 140 / 140 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_class_maps` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/73) | 661 / 661 | 661 / 661 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_class_retained` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/74) | 43 / 43 | 43 / 43 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_decorator_adjacent_observations` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/75) | 1024 / 1024 | 1024 / 1024 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_double_accessor_family` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/76) | 35 / 35 | 35 / 35 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_generator_switch_endpoints` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/77) | 423 / 423 | 423 / 423 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_generator_switch_family` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/78) | 363 / 363 | 363 / 363 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_helper_collision_family` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/79) | 363 / 363 | 363 / 363 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_helper_collision_maps` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/80) | 363 / 363 | 363 / 363 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_helper_provider_globals` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/81) | 12 / 12 | 0 / 0 | 0 | 0 | 0 / 12 | 0 |
| `bluets/tests/ge5_interop_expression_maps` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/82) | 363 / 363 | 363 / 363 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_interop_module_maps` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/83) | 363 / 363 | 363 / 363 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_iteration_maps` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/84) | 339 / 339 | 339 / 339 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_legacy_class_phase` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/85) | 64 / 64 | 64 / 64 | 0 | 0 | 0 / 0 | 0 |
| `bluets/tests/ge5_legacy_decorator_module_maps` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/86) | 363 / 363 | 363 / 363 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_lexical_arrow_driver` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/87) | 51 / 51 | 51 / 51 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_lexical_arrow_family` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/88) | 51 / 51 | 51 / 51 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_literal_accessor_module_maps` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/89) | 67 / 67 | 67 / 67 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_literal_auto_accessor_module_maps` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/90) | 51 / 51 | 51 / 51 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_literal_decorator_module_maps` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/91) | 67 / 67 | 67 / 67 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_literal_method_family` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/92) | 67 / 67 | 67 / 67 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_literal_replacement_module_maps` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/93) | 67 / 67 | 67 / 67 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_metadata_callable` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/94) | 41 / 41 | 41 / 41 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_metadata_class_alias` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/95) | 41 / 41 | 41 / 41 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_metadata_classes` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/96) | 182 / 182 | 182 / 182 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_metadata_import_type` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/97) | 43 / 43 | 43 / 43 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_metadata_inline_type` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/98) | 43 / 43 | 43 / 43 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_metadata_interface` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/99) | 41 / 41 | 41 / 41 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_metadata_local_alias` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/100) | 43 / 43 | 43 / 43 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_metadata_namespace_reexport` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/101) | 43 / 43 | 43 / 43 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_metadata_nullable` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/102) | 41 / 41 | 41 / 41 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_metadata_numeric_enum` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/103) | 43 / 43 | 43 / 43 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_metadata_primitive` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/104) | 41 / 41 | 41 / 41 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_metadata_reexport` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/105) | 43 / 43 | 43 / 43 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_metadata_string_enum` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/106) | 43 / 43 | 43 / 43 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_object_maps` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/107) | 351 / 351 | 351 / 351 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_private_accessor_family` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/108) | 291 / 291 | 291 / 291 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_retained_decorator_maps` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/109) | 28 / 28 | 28 / 28 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_safe_home_object` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/110) | 92 / 92 | 92 / 92 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_source_maps` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/111) | 8407 / 8407 | 8407 / 8407 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_standard_decorator_family` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/112) | 363 / 363 | 363 / 363 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_static_super_complete_family` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/113) | 282 / 282 | 282 / 282 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/ge5_static_super_family` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/114) | 282 / 282 | 282 / 282 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/gm1_resolver_compositions` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/115) | 139 / 139 | 134 / 134 | 0 | 0 | 0 / 5 | 1 |
| `bluets/tests/gm2_build_interop` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/116) | 302 / 302 | 296 / 296 | 0 | 0 | 0 / 6 | 1 |
| `bluets/tests/gm2_incremental_options` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/117) | 30 / 30 | 18 / 18 | 0 | 0 | 0 / 12 | 1 |
| `bluets/tests/gt10_import_types` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/118) | 138 / 138 | 133 / 133 | 0 | 0 | 0 / 5 | 1 |
| `bluets/tests/gt1_declaration_order` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/119) | 123 / 123 | 90 / 90 | 0 | 0 | 33 / 0 | 1 |
| `bluets/tests/gt1_flow` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/120) | 47 / 47 | 45 / 45 | 0 | 0 | 0 / 2 | 1 |
| `bluets/tests/gt2_inference` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/121) | 79 / 79 | 76 / 76 | 0 | 0 | 0 / 3 | 1 |
| `bluets/tests/gt3_operators` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/122) | 104 / 104 | 76 / 76 | 0 | 0 | 22 / 6 | 1 |
| `bluets/tests/gt4_overload_chains` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/123) | 106 / 106 | 102 / 102 | 0 | 0 | 0 / 4 | 2 |
| `bluets/tests/gt5_compositions` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/124) | 91 / 91 | 86 / 86 | 0 | 0 | 0 / 5 | 1 |
| `bluets/tests/gt6_structural` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/125) | 58 / 58 | 56 / 56 | 0 | 0 | 0 / 2 | 1 |
| `bluets/tests/gt7_library_manifest` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/126) | 453 / 453 | 448 / 448 | 0 | 0 | 0 / 5 | 9 |
| `bluets/tests/gt8_return_context` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/127) | 83 / 83 | 80 / 80 | 0 | 0 | 0 / 3 | 1 |
| `bluets/tests/gt9_classes` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/128) | 257 / 257 | 250 / 250 | 0 | 0 | 2 / 5 | 1 |
| `bluets/tests/guards_checker_matrix` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/129) | 75 / 75 | 75 / 75 | 0 | 0 | 0 / 0 | 76 |
| `bluets/tests/higher_order_inference` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/130) | 396 / 396 | 384 / 384 | 0 | 0 | 0 / 12 | 3 |
| `bluets/tests/immutable_checker_matrix` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/131) | 174 / 174 | 174 / 174 | 0 | 0 | 0 / 0 | 174 |
| `bluets/tests/imported_value_checker_matrix` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/132) | 98 / 98 | 98 / 98 | 0 | 0 | 0 / 0 | 82 |
| `bluets/tests/indexed_call_context` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/133) | 6 / 6 | 6 / 6 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/inference_checker_matrix` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/134) | 74 / 74 | 74 / 74 | 0 | 0 | 0 / 0 | 75 |
| `bluets/tests/inferred_return_checker_matrix` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/135) | 147 / 147 | 147 / 147 | 0 | 0 | 0 / 0 | 122 |
| `bluets/tests/json_default_binding` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/136) | 2 / 2 | 2 / 2 | 0 | 0 | 0 / 0 | 0 |
| `bluets/tests/jsx_checker_matrix` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/137) | 53 / 53 | 53 / 53 | 0 | 0 | 0 / 0 | 54 |
| `bluets/tests/jsx_oracle` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/138) | 12 / 12 | 12 / 12 | 0 | 0 | 0 / 0 | 0 |
| `bluets/tests/jsx_runtime_namespace` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/139) | 28 / 28 | 28 / 28 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/jsx_typing_extras` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/140) | 60 / 60 | 60 / 60 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/legacy_decorators_checker_matrix` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/141) | 19 / 19 | 19 / 19 | 0 | 0 | 0 / 0 | 20 |
| `bluets/tests/legacy_decorators_oracle` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/142) | 18 / 18 | 18 / 18 | 0 | 0 | 0 / 0 | 0 |
| `bluets/tests/mapped_inference` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/143) | 416 / 416 | 404 / 404 | 0 | 0 | 0 / 12 | 1 |
| `bluets/tests/module_exports_checker_matrix` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/144) | 74 / 74 | 74 / 74 | 0 | 0 | 0 / 0 | 75 |
| `bluets/tests/module_script_helpers` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/145) | 12 / 12 | 12 / 12 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/module_systems` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/146) | 106 / 106 | 106 / 106 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/module_type_resolution` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/147) | 2 / 2 | 2 / 2 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/module_types_checker_matrix` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/148) | 86 / 86 | 86 / 86 | 0 | 0 | 0 / 0 | 87 |
| `bluets/tests/more_types_checker_matrix` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/149) | 100 / 100 | 100 / 100 | 0 | 0 | 0 / 0 | 101 |
| `bluets/tests/namespace_checker_matrix` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/150) | 76 / 76 | 76 / 76 | 0 | 0 | 0 / 0 | 69 |
| `bluets/tests/namespace_declaration_oracle` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/151) | 6 / 6 | 6 / 6 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/namespace_oracle` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/152) | 94 / 94 | 94 / 94 | 0 | 0 | 0 / 0 | 46 |
| `bluets/tests/narrowing_checker_matrix` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/153) | 123 / 123 | 123 / 123 | 0 | 0 | 0 / 0 | 124 |
| `bluets/tests/noinfer` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/154) | 286 / 286 | 286 / 286 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/nonnullable_awaited` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/155) | 423 / 423 | 402 / 402 | 0 | 0 | 0 / 21 | 1 |
| `bluets/tests/object_method_context` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/156) | 10 / 10 | 10 / 10 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/operators_checker_matrix` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/157) | 82 / 82 | 82 / 82 | 0 | 0 | 0 / 0 | 83 |
| `bluets/tests/option_combinations_oracle` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/158) | 768 / 768 | 768 / 768 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/output_options` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/159) | 176 / 176 | 176 / 176 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/output_validation` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/160) | 18 / 18 | 18 / 18 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/overloads_checker_matrix` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/161) | 74 / 74 | 74 / 74 | 0 | 0 | 0 / 0 | 75 |
| `bluets/tests/package_extras` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/162) | 54 / 54 | 54 / 54 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/path_extras` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/163) | 46 / 46 | 46 / 46 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/project_build_corrupt_state` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/164) | 8 / 8 | 8 / 8 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/project_build_equivalence` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/165) | 25 / 25 | 25 / 25 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/project_build_errors` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/166) | 3 / 3 | 3 / 3 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/project_build_freshness` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/167) | 10 / 10 | 10 / 10 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/project_build_invalidation` | open | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/168) | 7 / 7 | 2 / 5 | 3 | 0 | 2 / 0 | 1 |
| `bluets/tests/project_build_order` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/169) | 5 / 5 | 5 / 5 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/project_build_watch` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/170) | 5 / 5 | 5 / 5 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/project_cache_key` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/171) | 6 / 6 | 6 / 6 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/project_config` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/172) | 71 / 71 | 70 / 70 | 0 | 0 | 0 / 1 | 1 |
| `bluets/tests/project_reference_owner_gate` | refused | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/173) | 2 / 2 | 1 / 2 | 0 | 1 | 0 / 0 | 1 |
| `bluets/tests/project_referenced_declarations` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/174) | 4 / 4 | 4 / 4 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/project_references` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/175) | 9 / 9 | 9 / 9 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/receiver_parameter_boundaries` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/176) | 6 / 6 | 6 / 6 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/receiver_utilities` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/177) | 210 / 210 | 210 / 210 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/rest_array_context` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/178) | 8 / 8 | 8 / 8 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/source_extras` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/179) | 28 / 28 | 28 / 28 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/source_map_publication` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/180) | 44 / 44 | 44 / 44 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/source_map_tokens_oracle` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/181) | 22 / 22 | 22 / 22 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/standard_library_checker_matrix` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/182) | 129 / 129 | 129 / 129 | 0 | 0 | 0 / 0 | 124 |
| `bluets/tests/strictness_controls` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/183) | 39 / 39 | 39 / 39 | 0 | 0 | 0 / 0 | 0 |
| `bluets/tests/strictness_flags` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/184) | 34 / 34 | 34 / 34 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/string_intrinsics` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/185) | 1000 / 1000 | 980 / 980 | 0 | 0 | 0 / 20 | 1 |
| `bluets/tests/symbolic_keys` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/186) | 268 / 268 | 256 / 256 | 0 | 0 | 0 / 12 | 1 |
| `bluets/tests/target_library_options` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/187) | 30 / 30 | 30 / 30 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/target_protocols` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/188) | 22 / 22 | 22 / 22 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/targets_checker_matrix` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/189) | 638 / 638 | 638 / 638 | 0 | 0 | 0 / 0 | 639 |
| `bluets/tests/template_constant_context` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/190) | 10 / 10 | 10 / 10 | 0 | 0 | 0 / 0 | 1 |
| `bluets/tests/typescript_oracle` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/191) | 588 / 588 | 108 / 108 | 0 | 0 | 480 / 0 | 576 |
| `bluets/tests/unknown_name_checker_matrix` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/192) | 109 / 109 | 109 / 109 | 0 | 0 | 0 / 0 | 109 |
| `bluets/tests/variable_pattern_context` | closed | [measurement](COMPATIBILITY_MEASUREMENT.json#/suites/193) | 10 / 10 | 10 / 10 | 0 | 0 | 0 / 0 | 1 |

<!-- END GENERATED K14 CASES -->

### Row accounting maintenance (AC-K14.4)

The two suite tables are views of the same source-matched suite records, not
separate programs. Schema 2 of `COMPATIBILITY_CASES.json` labels every suite
and case `closed`, `open` or `refused`. A case's assertion selector and its
measurement JSON pointer identify the evidence; the referenced suite also
retains the raw log digest. Reference-only and owner-only controls are closed
only within their named control scope and never become direct agreements.
Broad feature rows below stay open even where the measured suite is closed.

The Rust generator owns both generated tables and the case JSON. After its
suite/case regeneration, `tools/account_inventory_rows.py --write` refreshes
the reviewed feature labels, direct-profile label and source-derived refusal
list. Missing/duplicate feature IDs and stale/foreign case evidence are errors.
From the repository root, check all four boundaries without editing data:

```sh
cargo run -p blueice-bluets --example compatibility_inventory -- --check
cargo run -p blueice-bluets --example compatibility_inventory -- --check-cases
python3 development/browser_core/phase-18-bluets/tools/account_inventory_rows.py --check
python3 development/browser_core/phase-18-bluets/tools/check_compatibility_status.py --check
```

## 2. What the supported subset is (summary)

Statements and expressions with a typed core (numbers, strings, booleans, literals, arrays, tuples,
records and interfaces, unions, intersections, bounded generics, function types, async functions,
generators); ES module and CommonJS emit; classes (fields, accessors, visibility, static blocks, private
names, parameter properties, class+interface merging); enums and `const enum`; namespaces (nested, merged
with classes, enums, functions); `.tsx` JSX in every `jsx` mode; standard and legacy decorators; installed
packages through `node10`/`node16`/`bundler` resolution inside owner-authorized roots; pinned remote
declarations. The precise per-feature descriptions, with their recorded gaps, are the `J.x`, `K.1.1`, `K.1.2`, `K.1.3`, `K.1.4` and `K.1.5` sections of
`PLAN.md`.

## 3. Open gaps against `tsc` 5.9.3

Rows retain stable feature IDs with an explicit status and evidence pointer. The remaining open gaps are
**required** for a full-parity claim. None is hidden: each is either refused with a diagnostic (a
section 4 entry) or is a documented divergence or unmeasured composition. A closed row is retained as an audit anchor only for its explicitly compared subset; it does not close broader type-system or library gaps.

### 3.1 Type system

| ID | Status | Gap / measured scope | Evidence |
| --- | --- | --- | --- |
| G-T1 | open | K.4.1 supplies 123 pinned lexical-flow witnesses and K.4.2 adds 75 user-defined guard/assertion and exhaustive-completion witnesses. Property facts retain their owning lexical binding and path. Phase L compares 45 inferred-predicate, exceptional-flow and capture programs: all verdicts/full diagnostics and all 35 accepted declarations agree exactly. Stage two adds 90 exact declarations across target/library profiles, with pinned consumers and unchanged JavaScript. The former raw-order exception is removed; original observations and negative controls remain. Separate graph/guard controls and 33 native allocation-profile controls do not inflate agreement. The [completed mitt follow-up](PROJECT_FOLLOWUP_ACCEPTANCE.md) additionally repairs erased annotation commas, optional named collection assignments and postfix non-null calls while retaining readonly owner data. Broader unmeasured flow/type and declaration compositions remain open; see [Phase L](PLAN.md#phase-l--g-t1-implementation). The [defu repair](DEFU_REPAIR_ACCEPTANCE.md) additionally measures null-first unknown-object guards and assignment/join/shadow invalidation within its 49-control matrix and complete unchanged multi-file project. | [evidence](COMPATIBILITY_CASES.json#/suites/153) |
| G-T2 | open | K.4.3 retains 74 pinned inference/callable/class/interface witnesses. Phase L adds 76 accepted/rejected recursive/operator, contextual callback/body, dependency/default/constraint and directed-candidate observations, 38 exact declarations with bidirectional consumers, four executions and three separate owner budget controls; see the [finite package and evidence](PLAN.md#phase-l--g-t2-implementation). Concrete `Mapper<A,B>` composition is measured, not a new higher-kinded language feature. Remaining: arbitrary recursive/conditional/reverse-mapped forms, quantified/imported contextual compositions beyond the measured matrices and broader variance/flag combinations outside the frozen matrix. Configured-budget exhaustion remains a precise refusal; this broader row stays open. The [completed mitt follow-up](PROJECT_FOLLOWUP_ACCEPTANCE.md) repairs that project boundary: 53 frozen programs cover generic object methods, local aliases, dependent inference and complete diagnostics; three readonly owner families remain separate. The unchanged full project passes exact declarations, consumers and execution. Broader combinations beyond those matrices remain open. The [defu repair](DEFU_REPAIR_ACCEPTANCE.md) adds quantified callback/return/rest contexts, conditional/infer bounds, indexed constraints and recursive record compositions within 49 Native-frozen controls; accepted declarations remain byte-exact and budgets unchanged. Arbitrary combinations beyond these matrices remain open. The [callable utility follow-up](CALLABLE_UTILITY_ACCEPTANCE.md) additionally measures final overload selection, bounded generic operands, receiver/rest/optional tuples, abstract constructor queries and explicit any/never inference, including equivalent owner aliases. Every frozen verdict/diagnostic and accepted declaration is exact; broader dependent/recursive/higher-rank compositions remain open. The [receiver follow-up](RECEIVER_UTILITY_ACCEPTANCE.md) additionally measures explicit/absent receivers, final signatures, bounded generic erasure and preservation of generic signatures with unknown/any receivers, labelled parameter-pack substitution and named constructor results. Mixed/recursive/higher-rank receiver compositions remain open. The [NoInfer follow-up](NOINFER_ACCEPTANCE.md) accepts the frozen candidate-boundary compositions with exact diagnostics/declarations and complete source-bound gates; combinations outside that matrix remain open. | [evidence](COMPATIBILITY_CASES.json#/suites/134) |
| G-T3 | open | K.4.5–K.4.7 retain their measured operator/index/readonly/symbol and structural witnesses. Phase L adds 76 native accepted/rejected compositions with complete diagnostics and exact declarations, 38 bidirectional consumers, three executions, 22 separate native key profiles and six budget/owner controls. It covers nested operators, escaped/repeated/constrained template infer, overloaded queries and primitive/library/shared-symbol keys; see the [finite package and evidence](PLAN.md#phase-l--g-t3-implementation). Remaining: unmeasured recursive/composed operators, query contexts, library augmentation and key/index combinations beyond the frozen matrix. Configured-budget exhaustion stays a precise refusal; this broader row remains open. | [evidence](COMPATIBILITY_CASES.json#/suites/157) |
| G-T4 | open | K.4.4 retains 74 pinned overload/callback/merged-order witnesses and six exact runtime/declaration comparisons. Phase L adds 102 native accepted/rejected observations across call/construct/method, optional/non-null chains, both candidate orders, contextual-callback isolation and variance/nullability flags, with 51 byte-exact declarations, bidirectional consumers and four executions; see the [finite matrix and evidence](PLAN.md#phase-l--g-t4-implementation). Two budget and two readonly/never owner controls remain separate from native agreement. Candidate/operator/variance, imported/computed chains and other positions beyond the frozen matrix remain unmeasured; this broader row stays open. The [NoInfer follow-up](NOINFER_ACCEPTANCE.md) accepts the frozen candidate-boundary compositions with exact diagnostics/declarations and complete source-bound gates; combinations outside that matrix remain open. | [evidence](COMPATIBILITY_CASES.json#/suites/161) |
| G-T5 | open | K.4.6 retains its 100 primitive/container witnesses and six runtime/declaration comparisons. Phase L adds 86 paired computed-symbol/index, optional/rest/named/variadic tuple, const/satisfies and unknown/never observations, 43 exact declarations with native consumers and six executions; see the [finite matrix](PLAN.md#phase-l--g-t5-implementation). Two budget and three readonly/opaque policy controls are separate from TypeScript agreement. Scope/import/class/interface computed-key contexts and broader structural, tuple, assertion, flow and flag combinations beyond the frozen ES2022 matrix remain unmeasured. | [evidence](COMPATIBILITY_CASES.json#/suites/149) |
| G-T6 | open | K.4.7 retains its 88 compatibility witnesses and four exact runtime/declaration comparisons. Phase L adds 56 paired computed-literal/conditional/spread/stale, nested callback/generic/higher-order/method protocol and optional/indexed-flag observations across assignment, argument and return boundaries, with 28 byte-exact declarations, native consumers and two executions; see the [finite matrix](PLAN.md#phase-l--g-t6-implementation). Two owner-budget controls are separate from TypeScript agreement. Non-literal computed keys and expression, generic-variance or library relations beyond the frozen matrix remain unmeasured. The [NoInfer follow-up](NOINFER_ACCEPTANCE.md) accepts the frozen candidate-boundary compositions with exact diagnostics/declarations and complete source-bound gates; combinations outside that matrix remain open. | [evidence](COMPATIBILITY_CASES.json#/suites/28) |
| G-T7 | open | The original v3 library adds a frozen 217-pair manifest for callbacks, Promise adoption/aggregates, collections/computed iteration, primitives/Object/Function/Math/JSON/Symbol/errors, Date/RegExp, Reflect/Intl/BigInt, buffers/DataView, all eleven typed arrays and Atomics. Fourteen native library-edition/ES5-output controls remain independent of runtime authority; five owner controls are separate from native agreement. Exact declarations and consumers are required. Full catalogs and unmeasured compositions in `STANDARD_LIBRARY.md` remain open; DOM/host APIs stay owner supplied. The [callable utility follow-up](CALLABLE_UTILITY_ACCEPTANCE.md) additionally supplies Parameters, ConstructorParameters and InstanceType through general conditional/infer operations: 156 full diagnostic observations across 52 forms and three profiles, 75 byte-exact declarations, 150 isolated consumers, 75 syntax checks and six executions per compiler output. Nine owner/local/runtime checks are separate. Other utility names, higher-rank constructor-pattern binders and unmeasured catalog/composition/flag combinations remain open. The [receiver utility follow-up](RECEIVER_UTILITY_ACCEPTANCE.md) adds ThisParameterType and OmitThisParameter through original static declarations and general conditional/infer matching: 210 complete diagnostic observations, 105 byte-exact declaration inventories, 210 isolated consumers, 105 syntax checks and six executions per actual compiler. Six owner checks and the 44 name-presence witnesses are separate. NonNullable, four string intrinsics, ES5 Awaited and unmeasured compositions remain open. The [NoInfer follow-up](NOINFER_ACCEPTANCE.md) accepts the frozen candidate-boundary compositions with exact diagnostics/declarations and complete source-bound gates; combinations outside that matrix remain open. | [evidence](COMPATIBILITY_CASES.json#/suites/126) |
| G-T8 | open | K.1.5 retains its measured unannotated returns and bounded recursion. The finite [Phase L G-T8 matrix](PLAN.md#phase-l--g-t8-implementation) adds 80 native observations for local/imported freshness, contextual returns, object/class getters and methods, async/generator results and local recursion: 40 declaration graphs / 47 exact files, 80 downstream controls, four executions and three separate owner/budget controls. Remaining: unmeasured nested, imported, recursive, operator, flag and library compositions, broader flow-sensitive inference and declaration precision beyond this frozen matrix. This broader row stays open; full parity is OFF. The [NoInfer follow-up](NOINFER_ACCEPTANCE.md) accepts the frozen candidate-boundary compositions with exact diagnostics/declarations and complete source-bound gates; combinations outside that matrix remain open. | [evidence](COMPATIBILITY_CASES.json#/suites/135) |
| G-T9 | open | K.5.1–K.5.3 retain their measured class modifiers, constructor capabilities, generic heritage, expression stores and member-kind witnesses. The finite [Phase L G-T9 matrix](PLAN.md#phase-l--g-t9-implementation) adds 28 forms / 252 native observations for getter calls/flow/inheritance, generic merged interfaces, named parenthesized/called/indexed/imported heritage, generator and auto-accessor members, suspended keys and parameter properties. Safe outputs pass 124 declaration graphs / 136 exact files, 248 consumers and 124 actual executions; five owner controls stay separate. Assignment-mode branch super matches TS2401. Two native-accepted define-mode outputs throw before super: they remain reference-only and BlueTS refuses publication. Remaining: broader recursive/imported getter and merge compositions, generic computed calls and other lexical constructor contexts, decorated class expressions, and unmeasured target/lib/flag combinations. Low-target and decorator compositions also remain in G-E1/G-E3. This broader row stays open; full parity is OFF. | [evidence](COMPATIBILITY_CASES.json#/suites/128) |
| G-T10 | open | K.1.3 supplies checked value types for the tested named/default/namespace and CommonJS import forms, with inferred variable declarations and module-owned type identities. K.6.1 measures 74 pinned default-expression, anonymous/named default declaration and named/star/namespace re-export programs under ESM/CommonJS, including live aliases, snapshot defaults, cycles, conflict/diamond origins and exact declaration output. Direct execution retains anonymous default names and snapshot versus alias semantics; incremental re-exports refresh dependency types. K.6.2 measures whole and inline type-only imports/exports, qualified static namespaces, imported value type queries, runtime/type-only attributes, UMD namespace declarations and contextual import names in its pinned witnesses. K.6.3 measures 80 pinned named/merged/shorthand ambient, module/global augmentation and path/type/lib directive programs, with declaration-local imports, static re-export aliases/stars/qualified/transitive surfaces and constant/function type queries. Referenced roots retain canonical owner bounds, source/edge/depth budgets and cache invalidation; ordinary imports used solely by the measured value queries are elided. Library directives select the owned ES2020/ES2022 subset; the full library set remains in G-T7 and `STANDARD_LIBRARY.md`. G-T10's frozen matrix adds 133 observations for `import('specifier').Type` / `typeof import('specifier')`, generic and qualified projections, recursive/type-cycle aliases, merged declarations, static declaration-file edges, ordinary/mixed/type-only namespace elision and verbatim retention/diagnostics. It checks 58 exact declaration graphs (118 files), 116 downstream observations and 15 executions, with five separate owner controls. The finite G-T10 package is accepted in TODO/PLAN; this broader row remains open for unmeasured combinations. Remaining: broader declaration merging and unmeasured type/module compositions, including import attributes/resolution modes, private/generic/ambient combinations and decorator-metadata import retention. Anonymous ES2020 default classes with private names remain precisely refused: pinned TypeScript accepts them but its output fails under Node in both module/field modes. | [evidence](COMPATIBILITY_CASES.json#/suites/118) |

### 3.2 Emit

| ID | Status | Gap / measured scope | Evidence |
| --- | --- | --- | --- |
| G-E1 | open | K.7.1 retains its measured eleven-target CommonJS/ESM profiles and versioned helper identity. The finite [Phase L G-E1 matrix](PLAN.md#phase-l--g-e1-implementation) adds 38 forms / 576 native observations: 500 accepted and 76 rejected across six lowering boundaries, both modules, named iteration and class-field modes. It covers switch/fallthrough, conditional/binary/logical/computed suspension, abrupt completion through finally, delegation, called/imported/indexed heritage, computed super calls, constructor spreads, nested/defaulted/parameter bindings, async arrows/methods, nested awaits, templates and helper-name collisions. All 524 byte-exact declarations, 1,000 consumer observations and 500 actual Node executions pass; six owner controls stay separate. The original opaque ES5 generator now executes and passes the BlueJS edition gate; native ES5 super-accessor rejections remain diagnostic agreements. Broader target/lib/flag/class/suspension compositions, including async super writes, remain unmeasured or precisely refused; module/helper ABI is tracked by G-E2 and new map precision by G-E5. This broader row stays open; full parity is OFF. | [evidence](COMPATIBILITY_CASES.json#/suites/56) |
| G-E2 | open | K.7.2 retains its 106 pinned module/helper/script configurations. The finite [Phase L G-E2 matrix](PLAN.md#phase-l--g-e2-implementation) adds 24 forms / 2,604 configurations: Node ESM import-equals, require-mode conditional declarations and owner-verified Node declaration inputs, plus fourteen helper families across nine module/Node-format profiles, five target boundaries and all four helper-option pairs. All 2,527 safe accepted outputs agree on 3,095 byte-exact declarations, 5,054 independent consumer observations, 3,424 actual loader scenarios, imported ABI, suffixes and syntax; rejected configurations retain complete diagnostics. Six owner controls stay separate. Eighteen native System outputs omit required helpers: their errors remain reference-only and BlueTS precisely refuses publication. Versioned helper sources, provider identity and build-state invalidation remain bound to artifacts. Broader unmeasured module/target/library/provider compositions remain; new map precision belongs to G-E5. This broader row stays open; full parity remains OFF. | [evidence](COMPATIBILITY_CASES.json#/suites/57) |
| G-E3 | open | Frozen G-E3 measures 1,000 standard/legacy configurations (803 native accepts / 197 rejects) across literal decorated keys, private-super callables, static/computed super writes, class expressions and imported/aliased metadata. The complete cohort passes 1,158 exact declaration files, 1,606 consumers, 757 direct BlueTSC executions and 46 complete preserved-class ASTs. Seventy-six broken native lowerings remain reference-only and use explicit safe execution authorities; six owner controls remain separate. Suspended logical super assignments, private parameter-initializer super, legacy computed auto-accessors, unresolved metadata and unmeasured compositions retain their precise boundaries. | [evidence](COMPATIBILITY_CASES.json#/suites/58) |
| G-E4 | open | K.7.3 records comment removal, LF/CRLF, BOM, inline source content, source/map roots, declaration documentation/internal stripping and removed-option TS5102 diagnostics in 176 native configurations, plus 18 command/config validation controls. Class, namespace, interface, enum and exported record-alias member witnesses retain exact native declarations. Callable/indexed and empty alias controls reproduce 40 declaration differences before correction; all 176 configurations, 170 actual outputs and exact declarations pass focused verification. Strict helper sites preserve all eight target/newline/BOM controls. The final complete K.0 gate passes format, Clippy, all 1,111 ordinary tests and all 194 ignored oracles; final-source hosted CI passes in the 29-job K.10.3 source run 38106557070. Remaining: nested or inferred declaration-member compositions, `isolatedDeclarations`, field-mode interactions across the full target range (K.7.4), and other unmeasured option compositions. | [evidence](COMPATIBILITY_CASES.json#/suites/159) |
| G-E5 | open | Source maps retain line-level provenance and measured `sourceRoot`, `mapRoot`, relative sources and optional `sourcesContent` metadata. K.8.2 measures exact declaration maps for annotated top-level scalar variables/functions. K.11 measures decoded token/name mappings, helper versus user attribution, relocated decorator spans and bounded retained-map validation for its frozen matrix. The [current source-bound follow-up](RECEIVER_UTILITY_ACCEPTANCE.md) revalidates complete declarations and JavaScript map metadata/bounds for 8,407 configurations with two builds under both actual compiler profiles, plus the existing complete source-role contracts. Deliberate corrections of the 572 recorded Native defects retain their original evidence. Complete JavaScript mapping byte parity for arbitrary constructs and forms beyond the frozen matrices remains unmeasured. | [evidence](COMPATIBILITY_CASES.json#/suites/181) |

### 3.3 Declarations

| ID | Status | Gap / measured scope | Evidence |
| --- | --- | --- | --- |
| G-D1 | open | K.1.3/K.1.5/K.8.1 retain their imported/inferred declarations and 84-configuration baseline. The finite [Phase L G-D1 matrix](PLAN.md#phase-l--g-d1-implementation) adds 28 forms / 416 observations: anonymous/nested unions, literal and enum freshness, const record/rest and contextual inference, overload aliases, merged surfaces and public/private external naming under CommonJS/ESNext, both field modes and exact-optional settings. It compares full diagnostics and UTF-16 locations, 248 exact declaration files, imports, 384 consumer observations and 192 actual executions; five owner controls remain separate. Remaining: unmeasured anonymous, contextual, const-generic, overload, merging and external-name compositions beyond this frozen matrix. This broader row stays open; full parity is OFF. | [evidence](COMPATIBILITY_CASES.json#/suites/54) |
| G-D2 | open | K.8.2 retains its 48-configuration scalar-map/declaration-option baseline. The finite [Phase L G-D2 matrix](PLAN.md#phase-l--g-d2-implementation) adds 31 forms / 392 observations for class, generic, namespace, inferred, merged and imported declarations and 13 isolated-inference boundaries under CommonJS/ESNext, declaration-only/runtime output and isolated on/off. Its comparator covers full primary/related diagnostics and UTF-16 positions, 204 byte-exact declarations, 204 complete decoded declaration maps with all metadata and 4,824 segments, artifact inventories, 392 independent consumer observations and 98 actual executions. Six owner controls remain separate. Remaining: declaration-map and isolated-declaration compositions beyond this frozen matrix, broader nested/inferred `stripInternal` combinations, and JavaScript mapping precision (G-E5). This broader row stays open; full parity is OFF. | [evidence](COMPATIBILITY_CASES.json#/suites/55) |

### 3.4 Modules, packages, projects

| ID | Status | Gap / measured scope | Evidence |
| --- | --- | --- | --- |
| G-M1 | open | Earlier JSON, Node formats, package, mappings and JavaScript controls remain regressions. The finite [Phase L G-M1 matrix](PLAN.md#phase-l--g-m1-implementation) adds 37 forms / 134 native observations for package/mapped JS, CommonJS, `.mjs/.cjs`, JSDoc metadata and directives, declaration/sibling precedence, JS depth, exports/typesVersions/custom conditions, rootDirs/typeRoots and missing-library diagnostics. It verifies 67 byte-exact declaration graphs / 118 files, 134 downstream observations, complete diagnostics/related UTF-16 positions, selected inputs, retained imports and 67 Node executions. Five owner controls cover canonical confinement, terminal authority failures, sibling priority, changed/missing/restored inputs and shared work/runtime bounds; they are separate from native agreement. Paths/rootDirs runtime mappings are frozen owner policy shared by both compilers, without compiler specifier rewrites. Nested runtime-body JSDoc remains explicitly unsupported. Unmeasured declaration, library, target/flag and resolver/source compositions remain open; full parity stays OFF. The [defu state evaluation](DEFU_INTERCHANGE_ACCEPTANCE.md) additionally measures the complete unchanged three-file import graph under selected-root and transitive-import discovery, including implementation/type changes and dependency addition/missing/restoration in both compiler directions. It does not extend resolver or declaration authority. | [evidence](COMPATIBILITY_CASES.json#/suites/115) |
| G-M2 | open | K.2/K.12 retain canonical configuration/discovery, reference graphs, ordered builds, declaration authority, incremental/private-state recovery and bounded watch evidence. The finite [Phase L G-M2 matrix](PLAN.md#phase-l--g-m2-implementation) adds 296 observations: 96 cold/retry/recovery/warm continuation and stop-on-error rows; 160 bidirectional native state rows across four forms, CommonJS/ESNext, runtime/declaration-only output and default/custom state paths; 20 bare-source CLI controls; and 20 actual imported/package polling-watch cycles with explicit declaration input selection and add/delete configuration updates. Full ordered build/current/signature-current/timestamp/blocked/skip events, diagnostics, selected inputs, 506 exact declarations, 556 consumer observations and 408 executions are compared. Native readBuilderProgram and real native no-op/edit consumers verify BlueTS-produced versions/signatures; unverifiable, failed or pending states rebuild without gaining authority. Six owner controls stay separate, and the three recorded owner-current rebuild differences plus owner escape remain intentional. Remaining: unmeasured multi-project build combinations, state/target/option compositions beyond the frozen profile, unlisted-input/package watch combinations, broader CLI options and the full installed library catalog. This broader row stays open; full parity is OFF. The [completed project follow-up](PROJECT_FOLLOWUP_ACCEPTANCE.md) adds explicit incremental configuration at both build entries: 18 frozen configurations and twelve owner families cover state paths, recovery, collisions, publication handoff and warm/edit/clean behavior. Those earlier measurements cover the single-source strict ES2022 profiles. The [defu evaluation](DEFU_INTERCHANGE_ACCEPTANCE.md) separately measures both directions with three admitted source roots and with one root plus transitive imports: 92 required checks and three owner-path controls pass. All admitted roots can retain verified Native artifacts; transitive sources outside the selected roots trigger an owner-current rebuild. Reverse Native consumption rebuilds in both measured profiles. This finite result required no compiler authority extension; Native warm no-op and broader unmeasured profiles remain open. | [evidence](COMPATIBILITY_CASES.json#/suites/116) |
| G-M3 | open | Historical K.13 build/oracle and four-platform hosted records retain their dated source/platform scopes. The activated finite Windows x86_64 G-M3 matrix now passes all 24 original symlink test functions plus the unchanged repointed-symlink oracle row, and all 82 pinned core oracles on the existing pb60g VM; all 14,598 extracted source files match their expected hashes. The test-only `windows-symlink-tests` feature selects these cases using existing file/directory symlink capability. Default Windows binaries omit the frozen 25 cases. The current source report lists those same 25 plus one added Unix-only incremental-state symlink control; that control is measured on darwin-arm64 and adds no Windows pass. The source inventory is separate from execution. [Current evidence](GM3_CURRENT_INTEGRATION_MEASUREMENT.json) retains two initial fixture portability failures, corrected Windows path handling and both raw replay logs. Complete local G-M3 gates and the finite G-M3 acceptance now pass; original failures and exact source/platform limits remain in the accepted record. The [earlier project follow-up](PROJECT_FOLLOWUP_ACCEPTANCE.md) separately revalidates all 25 frozen Windows cases, 82 core oracles and three regression cohorts against its recorded 14,631-file source manifest. This finite Windows profile does not close unmeasured platform/toolchain/option combinations or turn full parity on. The [defu repair](DEFU_REPAIR_ACCEPTANCE.md) revalidates the same 25 Windows cases, all 82 core oracles and four regression cohorts against its 14,647-file manifest with complete canonical backend path selection; both the initial console-CRLF failure and corrected replay remain available. The [callable utility follow-up](CALLABLE_UTILITY_ACCEPTANCE.md) repeats all 25 Windows paths, 82 core oracles and five regression cohorts against its 14,657-file manifest, including all 13,992 canonical backend files. The [receiver follow-up](RECEIVER_UTILITY_ACCEPTANCE.md) repeats all 25 Windows paths, 82 core oracles and six complete regression cohorts against 14,665 verified files, including all 13,998 canonical backend files. | [evidence](COMPATIBILITY_CASES.json#/suites/191) |

### 3.5 Diagnostics and CLI

| ID | Status | Gap / measured scope | Evidence |
| --- | --- | --- | --- |
| G-C1 | open | K.3.1–K.3.3 deliver codes/messages, UTF-16 module positions, related information, contextual plain/pretty rendering and measured exit/emission semantics. Phase L G-C1 repairs all nine formerly divergent source witnesses and adds 18 strict ES2020 controls plus four complete owner-local `--explainFiles` reason/exit fixtures (explicit files, imports, path references and an owned type library), with actual Node execution, Acorn syntax checks and an outside-path non-disclosure control. The finite TODO scope is measured; broader CLI coverage, physical default-library/package tracing and unmeasured diagnostic-recovery compositions remain open. This row does not claim full diagnostics/CLI parity. The [completed project follow-up](PROJECT_FOLLOWUP_ACCEPTANCE.md) fixes the generic-object parse-diagnostic and explicit incremental-option examples, including complete related origins and the unchanged mitt project. These repaired observations remain associated with G-T2/G-M2; unmeasured CLI/recovery compositions keep this broader row open. The [defu repair](DEFU_REPAIR_ACCEPTANCE.md) measures the additional contextual-name/rest-infer parser and CommonJS/default-output boundaries. Its rejected prerequisite controls compare Native verdicts and preserve raw diagnostics without claiming full diagnostic parity. The [callable utility follow-up](CALLABLE_UTILITY_ACCEPTANCE.md) additionally measures complete constraint-signature causes, fixed-tuple versus variadic argument locations and contextual property origins across all 156 frozen observations, including CRLF/non-BMP coordinates. This does not close unmeasured CLI/recovery behavior. The [receiver follow-up](RECEIVER_UTILITY_ACCEPTANCE.md) additionally measures primary/related generic signature causes, callable-union reasons, function-expression locations and boolean/null presentation across its 210 frozen observations. Unmeasured CLI/recovery forms remain open. | [evidence](COMPATIBILITY_CASES.json#/suites/41) |
| G-C2 | closed | Closed for the compared subset by K.2.2: parent `strict`, its nine family flags, unused locals/parameters, implicit returns, switch fallthrough, exact optional properties and unchecked indexed reads are independently selectable through projects and `CheckingOptions`. Thirty-two on/off configurations and 39 boundary controls agree with pinned TypeScript; valid JavaScript stays identical and legacy API defaults remain unchanged. Broader type-system behavior remains in G-T1/G-T2 and the other open rows; full `tsc` parity is not claimed. | [evidence](COMPATIBILITY_CASES.json#/suites/184) |
| G-C3 | open | The finite [G-C3 matrix](GC3_FROZEN_MATRIX.json) retains all 148 original K.10 configurations / 995 unchanged fixture files and adds 296 configurations across 86 forms. All 220 direct comparisons pass complete primary/recursive-related diagnostics and UTF-16 spans, selected inputs, raw declarations, artifact inventories, emitted syntax and actual execution/preserved-JSX outcomes. All 76 host-library/declaration-runtime owner controls remain separate; 64 same-source ES2022 siblings and 20 authored-runtime siblings expose the named language semantics without added runtime authority. All 12 actual Native runtime failures retain their outcomes. JSX overload/union/recursive props, conditional/re-exported/missing providers, imported/global declarations and preserve/native JSX are measured alongside decorator overload/context inference, imported replacements, abstract/generic constraints, customized Symbol.metadata and accessor receivers. Independent pinned consumers match all 118 emitted declaration graphs / 208 declarations per implementation: 108 accept and 10 retain the same Native TS7016 owner-publication diagnostics; 236 physical consumer programs are separately recorded. Twelve parameter-property execution controls are also separate from Native agreement. The complete 179-suite Native replay passes 1,024 functions; the final unfiltered workspace passes 7,824 tests, with current source/case/status and durable artifact audits complete. Remaining: unmeasured source, library, target and option compositions beyond this frozen scope. This broader row stays open; full parity is OFF. | [evidence](COMPATIBILITY_CASES.json#/suites/52) |

G-C1's finite Phase L comparisons now have a complete source-bound measurement.
The [implementation journal](PLAN.md#phase-l--g-c1-implementation) records the
31 comparisons, separate owner control and full regression evidence. The
broader row remains open for the unmeasured CLI/recovery scope above; a scoped
TODO completion is not a full-parity claim.

### 3.6 Direct runtime (BlueJS) profile

**Row status: open.** [evidence](COMPATIBILITY_CASES.json#/suites/3)

The direct profile (`compile_direct_*`) is a deliberately narrower route than emit and is not part of the
`tsc` parity claim, but each prerequisite of what it advertises is recorded: its expression subset
(no arrow functions in the bridge, calls only on identifiers and properties, object keys, optional
chaining forms) is in section 4 (`expression`, `lowering`); CommonJS, installed packages, remote declarations,
legacy decorators, preserved and automatic JSX are refused with a diagnostic naming the `bluetsc build` route.

## 4. Refusals: what BlueTS knows it does not do

Generated by `tools/inventory_refusals.py` from current production source.
Each refused label applies to the condition in its diagnostic, not the entire feature.

230 refusal sites in 11 areas

### bin (1)

- **refused** `backend/bluets/src/bin/bluetsc/native_cli/mod.rs:378` — BlueTSC configuration or an explicit owner policy refused this input.

### checker (24)

- **refused** `backend/bluets/src/checker/module/binding/classes/super_calls.rs:98` — Only public and protected methods of the base class are accessible via the 'super' keyword.
- **refused** `backend/bluets/src/checker/module/binding/classes.rs:232` — Private identifiers are only available when targeting ECMAScript 2015 and higher.
- **refused** `backend/bluets/src/checker/module/binding/classes.rs:247` — Properties with the 'accessor' modifier are only available when targeting ECMAScript 2015 and higher.
- **refused** `backend/bluets/src/checker/module/binding/modules.rs:249` — `export =` cannot be used when the module system is ECMAScript; use `--module commonjs`
- **refused** `backend/bluets/src/checker/module/binding/modules.rs:239` — `import x = require()` cannot be used when the module system is ECMAScript; use `--module commonjs`
- **refused** `backend/bluets/src/checker/module/binding/classes/expressions.rs:198` — a class expression member has no structured runtime representation
- **refused** `backend/bluets/src/checker/module/binding/enums.rs:216` — a computed initializer that refers to the member `{}` must write it \ as `{}.{}`
- **refused** `backend/bluets/src/checker/module/decorators.rs:169` — a decorator can only decorate a method implementation, not an overload
- **refused** `backend/bluets/src/checker/module/binding/classes/fields.rs:335` — a field initializer that refers to a later field inside a nested \ function is not supported yet
- **refused** `backend/bluets/src/checker/module/binding/classes/fields.rs:266` — a static block that refers to a later static field inside a nested \ function is not supported yet
- **refused** `backend/bluets/src/checker/module/binding/classes.rs:267` — an anonymous default class with private names on ES2020 is not supported: the pinned TypeScript 5.9.3 output fails at runtime; use a named default class or ES2022
- **refused** `backend/bluets/src/checker/module/binding.rs:301` — an unstructured class member (a generator or auto-accessor) is not supported yet
- **refused** `backend/bluets/src/checker/module/binding/classes/accessors.rs:158` — cannot infer getter `{}` within the supported body boundary
- **refused** `backend/bluets/src/checker/module/binding/classes/visibility.rs:478` — cannot prove that access to `{}` is permitted for this receiver
- **refused** `backend/bluets/src/checker/module/binding/classes/visibility.rs:559` — cannot prove that access to `{}` is permitted for this receiver
- **refused** `backend/bluets/src/checker/module/binding/classes/fields.rs:119` — class field `{}` needs a type annotation unless its initializer \ or default is a number, string or boolean literal
- **refused** `backend/bluets/src/checker/module/binding/classes.rs:563` — class tuple rest annotation cannot be specialized within the type budget
- **refused** `backend/bluets/src/checker/module/binding/names.rs:264` — cyclic tuple spread cannot be resolved
- **refused** `backend/bluets/src/checker/module/binding/classes/accessors/legacy_decorators.rs:42` — decorators cannot be applied to both the getter and the setter of the same name
- **refused** `backend/bluets/src/checker/module/binding.rs:738` — interface heritage {name} must name an interface declaration
- **refused** `backend/bluets/src/checker/module/binding/classes/expressions.rs:54` — merged interface heritage must resolve to a bounded record of instance members
- **refused** `backend/bluets/src/checker/module/binding/namespaces.rs:845` — namespace `{source}` has no run-time members; import it with `import type`
- **refused** `backend/bluets/src/checker/module/binding/names.rs:268` — tuple spread names an unresolved type
- **refused** `backend/bluets/src/checker/module/binding/names.rs:272` — tuple spread requires one concrete tuple or array type

### compiler (5)

- **refused** `backend/bluets/src/compiler/node_modules.rs:31` — Node16 import assignment cannot require an ECMAScript module
- **refused** `backend/bluets/src/compiler/project_builder/references.rs:71` — library reference `{name}` is not supported by the owned declaration profiles
- **refused** `backend/bluets/src/compiler/node_modules.rs:56` — module declaration is incompatible with the selected Node file format
- **refused** `backend/bluets/src/compiler/project_builder.rs:229` — owner must select ESM or CommonJS for a Node file
- **refused** `backend/bluets/src/compiler.rs:851` — strict-runtime JSON assets require a supported runtime profile

### diagnostic (1)

- **refused** `backend/bluets/src/diagnostic/mapping.rs:123` — BlueTSC deliberately refuses a documented subset boundary.

### emitter (99)

- **refused** `backend/bluets/src/emitter/targets/es5.rs:476` — ES5 lowering: {message}
- **refused** `backend/bluets/src/emitter/targets/es5.rs:478` — ES5 lowering: {message}
- **refused** `backend/bluets/src/emitter/targets/es5/templates.rs:69` — ES5 template expressions exceed the token budget
- **refused** `backend/bluets/src/emitter/system.rs:296` — System class body was not retained
- **refused** `backend/bluets/src/emitter/system.rs:52` — System does not support export assignment
- **refused** `backend/bluets/src/emitter/system.rs:186` — System function body is missing
- **refused** `backend/bluets/src/emitter/system.rs:188` — System function body is unbalanced
- **refused** `backend/bluets/src/emitter/system.rs:75` — System top-level await requires an ES2017 or newer target
- **refused** `backend/bluets/src/emitter/system.rs:204` — System variable binding requires retained names
- **refused** `backend/bluets/src/emitter/system.rs:210` — System variable declarations require retained names
- **refused** `backend/bluets/src/emitter/decorators/class.rs:409` — a constructor of a decorated class needs its `super(...)` call as a top-level statement
- **refused** `backend/bluets/src/emitter/decorators/members.rs:123` — a decorator can only decorate a method implementation, not an overload
- **refused** `backend/bluets/src/emitter/decorators.rs:320` — a decorator expression with a line comment is not lowered
- **refused** `backend/bluets/src/emitter/legacy_decorators.rs:273` — a decorator expression with a line comment is not lowered
- **refused** `backend/bluets/src/emitter/class_lowering.rs:965` — a derived constructor whose class needs statements at its start must have a top-level \ `super(...)` statement to place them after
- **refused** `backend/bluets/src/emitter/class_lowering.rs:244` — a private name in a class inside a namespace is not lowered for this target yet
- **refused** `backend/bluets/src/emitter/class_lowering.rs:974` — a static initializer or block that uses `super` cannot be lowered for this target
- **refused** `backend/bluets/src/emitter/decorators/super_members.rs:298` — a super assignment has no right operand
- **refused** `backend/bluets/src/emitter/decorators/super_members.rs:186` — a super computed key was not retained
- **refused** `backend/bluets/src/emitter/decorators/super_members.rs:166` — a super property has no key
- **refused** `backend/bluets/src/emitter/decorators/super_members.rs:310` — a suspending logical super assignment needs its original evaluation scope
- **refused** `backend/bluets/src/emitter/namespaces.rs:404` — an exported namespace variable with several declarators is not supported yet
- **refused** `backend/bluets/src/emitter/namespaces.rs:419` — an exported namespace variable's name could not be located
- **refused** `backend/bluets/src/emitter/commonjs.rs:425` — an exported variable with several declarators is not supported in CommonJS output yet
- **refused** `backend/bluets/src/emitter/commonjs.rs:443` — an exported variable's name could not be located
- **refused** `backend/bluets/src/emitter/targets/es5/classes/legacy.rs:517` — an owned legacy class lost its final publication
- **refused** `backend/bluets/src/emitter/targets/es5/classes/legacy.rs:502` — an owned legacy initialization phase did not match its original class inventory
- **refused** `backend/bluets/src/emitter/targets/es5/classes/legacy.rs:495` — an owned legacy initialization statement lost its balanced boundary
- **refused** `backend/bluets/src/emitter/targets/es5.rs:120` — arrow body was not retained
- **refused** `backend/bluets/src/emitter/targets/es5.rs:117` — arrow head was not retained
- **refused** `backend/bluets/src/emitter/targets/es5.rs:184` — arrow parameter close was not retained
- **refused** `backend/bluets/src/emitter/targets/es5.rs:168` — arrow parameter list was not retained
- **refused** `backend/bluets/src/emitter/targets/async_generators.rs:68` — async generator suspension scope was not retained
- **refused** `backend/bluets/src/emitter/targets/async_forms/methods.rs:187` — async super invocation closing was not retained
- **refused** `backend/bluets/src/emitter/targets/async_forms/methods.rs:139` — async super key was not retained
- **refused** `backend/bluets/src/emitter/targets/async_forms/methods.rs:160` — async super writes require a retained setter completion
- **refused** `backend/bluets/src/emitter/targets/async_functions.rs:446` — await operand was not retained
- **refused** `backend/bluets/src/emitter/targets/es5/patterns.rs:80` — binding initializer was not retained
- **refused** `backend/bluets/src/emitter/targets/es5/loops.rs:64` — captured loop completion requires a retained completion record
- **refused** `backend/bluets/src/emitter/targets/es5/classes.rs:85` — class body was not retained
- **refused** `backend/bluets/src/emitter/targets/es5/classes.rs:78` — class heritage requires one retained base binding
- **refused** `backend/bluets/src/emitter/targets/es5/classes.rs:165` — class member requires a retained named method
- **refused** `backend/bluets/src/emitter/targets/es5/classes.rs:174` — class method body was not retained
- **refused** `backend/bluets/src/emitter/targets/es5/objects.rs:52` — computed literal prototype/super semantics require retained home objects
- **refused** `backend/bluets/src/emitter/targets/es5/classes.rs:154` — computed member key was not retained
- **refused** `backend/bluets/src/emitter/targets/es5/objects.rs:37` — computed property value was not retained
- **refused** `backend/bluets/src/emitter/targets/es5/spreads.rs:107` — constructor spread requires retained construction semantics
- **refused** `backend/bluets/src/emitter/classes.rs:111` — declaration output for this string literal field needs an annotation
- **refused** `backend/bluets/src/emitter/classes.rs:445` — declaration output requires a class field type
- **refused** `backend/bluets/src/emitter/classes.rs:304` — declaration output requires a parameter property type
- **refused** `backend/bluets/src/emitter/classes.rs:569` — declaration output requires an explicit class method return type
- **refused** `backend/bluets/src/emitter/classes.rs:510` — declaration output requires an explicit getter return type
- **refused** `backend/bluets/src/emitter/declaration_maps.rs:221` — declaration-map provenance for this declaration shape is not implemented
- **refused** `backend/bluets/src/emitter/declaration_maps.rs:223` — declaration-map provenance for this declaration shape is not implemented
- **refused** `backend/bluets/src/emitter/legacy_decorators/metadata.rs:134` — decorator metadata cannot resolve the authorized type `{name}`
- **refused** `backend/bluets/src/emitter/legacy_decorators/metadata.rs:158` — decorator metadata cannot serialize the authorized type `{name}`
- **refused** `backend/bluets/src/emitter/legacy_decorators.rs:689` — decorator metadata needs this accessor's type annotation
- **refused** `backend/bluets/src/emitter/legacy_decorators.rs:618` — decorator metadata needs this field's type
- **refused** `backend/bluets/src/emitter/legacy_decorators.rs:639` — decorator metadata needs this method's return type annotation
- **refused** `backend/bluets/src/emitter/decorators/members.rs:164` — decorators are not valid here
- **refused** `backend/bluets/src/emitter/legacy_decorators.rs:383` — decorators cannot be applied to both the getter and the setter of the same name
- **refused** `backend/bluets/src/emitter/legacy_decorators.rs:366` — decorators on private names are not valid with experimentalDecorators
- **refused** `backend/bluets/src/emitter/commonjs.rs:361` — default export expression has no initializer
- **refused** `backend/bluets/src/emitter/targets/es5/parameters.rs:36` — default parameter head was not retained
- **refused** `backend/bluets/src/emitter/targets/es5/classes.rs:749` — derived constructor returns require a retained constructor completion
- **refused** `backend/bluets/src/emitter/targets/es5/classes.rs:665` — derived constructor super properties require a retained receiver
- **refused** `backend/bluets/src/emitter/targets/es5/suspension.rs:78` — generator declaration was not retained
- **refused** `backend/bluets/src/emitter/helper_selection.rs:122` — helper provider does not export {helper}
- **refused** `backend/bluets/src/emitter/helper_selection.rs:273` — helper selection does not support generated ABI `{name}`
- **refused** `backend/bluets/src/emitter/legacy_decorators/auto_accessors.rs:49` — legacy computed auto-accessor keys need a once-only key binding
- **refused** `backend/bluets/src/emitter/targets.rs:104` — logical assignment has no right operand
- **refused** `backend/bluets/src/emitter/targets/optional.rs:46` — optional receiver is outside the target lowering subset
- **refused** `backend/bluets/src/emitter/system.rs:37` — pinned TypeScript System binding helper emission is incomplete
- **refused** `backend/bluets/src/emitter/targets/es5/spreads.rs:100` — spread callee was not retained
- **refused** `backend/bluets/src/emitter/decorators/private_members.rs:71` — super in a private callable parameter initializer needs its retained home scope
- **refused** `backend/bluets/src/emitter/targets/es5/classes/super_members.rs:47` — super key was not retained
- **refused** `backend/bluets/src/emitter/targets/es5/classes/super_members.rs:67` — super property writes need receiver-aware assignment lowering
- **refused** `backend/bluets/src/emitter/targets/es5/templates/tagged.rs:48` — tagged template expressions exceed the token budget
- **refused** `backend/bluets/src/emitter/targets/exponentiation.rs:36` — target exponentiation lowering requires an update or unary operand
- **refused** `backend/bluets/src/emitter/targets/optional.rs:111` — target nullish lowering requires both operands
- **refused** `backend/bluets/src/emitter/targets/object_spread.rs:69` — target object spread does not yet lower prototype setters or super properties
- **refused** `backend/bluets/src/emitter/targets/object_spread.rs:63` — target object spread requires an operand
- **refused** `backend/bluets/src/emitter/targets/object_rest.rs:36` — target object-rest lowering requires an initializer
- **refused** `backend/bluets/src/emitter/targets/optional.rs:55` — target optional lowering requires a named property
- **refused** `backend/bluets/src/emitter/targets/optional.rs:67` — target optional property lowering requires a terminal value read
- **refused** `backend/bluets/src/emitter/targets/string_literals.rs:75` — target string interpolation exceeds the token budget
- **refused** `backend/bluets/src/emitter/targets/string_literals.rs:96` — target string lowering found an unterminated template
- **refused** `backend/bluets/src/emitter/targets/async_generators.rs:167` — template generator suspension was not retained
- **refused** `backend/bluets/src/emitter/private_lowering.rs:762` — the identifier `{helper}` is reserved for the private-name helpers
- **refused** `backend/bluets/src/emitter/private_lowering.rs:184` — the identifier `{variable}` is needed to lower this class's private names but is already used
- **refused** `backend/bluets/src/emitter/decorators/members.rs:173` — this decorated member shape (computed or literal name, or a form the class parser does not structure) is not lowered
- **refused** `backend/bluets/src/emitter/legacy_decorators.rs:346` — this decorated member shape is not lowered
- **refused** `backend/bluets/src/emitter/decorators/members.rs:116` — this decorated method shape is not lowered
- **refused** `backend/bluets/src/emitter/private_lowering.rs:384` — this private member could not be located in its own text
- **refused** `backend/bluets/src/emitter/private_lowering.rs:376` — this private member has no lowering
- **refused** `backend/bluets/src/emitter/decorators/super_members.rs:205` — this super reference needs a retained property
- **refused** `backend/bluets/src/emitter/targets/es5/classes/super_members.rs:57` — this super reference needs a retained property
- **refused** `backend/bluets/src/emitter/targets/es5/suspension.rs:103` — this suspension control-flow shape cannot be lowered to ES5
- **refused** `backend/bluets/src/emitter/private_lowering.rs:664` — {what} cannot be lowered for a target below ES2022

### expression (22)

- **refused** `backend/bluets-bluejs/src/expression.rs:523` — a unary expression cannot be the unparenthesized base of exponentiation
- **refused** `backend/bluets-bluejs/src/expression.rs:718` — array literals cannot combine holes and spread elements in the v1 direct bridge subset
- **refused** `backend/bluets-bluejs/src/expression.rs:729` — array literals cannot combine holes and spread elements in the v1 direct bridge subset
- **refused** `backend/bluets-bluejs/src/expression/calls.rs:131` — only a direct identifier receiver may use optional dot access
- **refused** `backend/bluets-bluejs/src/expression/calls.rs:144` — only an identifier property is in the first optional dot subset
- **refused** `backend/bluets-bluejs/src/expression/calls.rs:56` — only constructor calls with parentheses are in the v1 direct bridge subset
- **refused** `backend/bluets-bluejs/src/expression/calls.rs:213` — only direct identifier and property calls are in the v1 direct bridge subset
- **refused** `backend/bluets-bluejs/src/expression/writes.rs:78` — only identifier and property assignment targets are in the v1 direct bridge subset
- **refused** `backend/bluets-bluejs/src/expression/writes.rs:142` — only identifier and property update targets are in the v1 direct bridge subset
- **refused** `backend/bluets-bluejs/src/expression/calls.rs:21` — only identifier constructors are in the v1 direct bridge subset
- **refused** `backend/bluets-bluejs/src/expression.rs:847` — only identifier object keys may use shorthand; methods are not in the v1 direct bridge subset
- **refused** `backend/bluets-bluejs/src/expression.rs:823` — only identifier, string, numeric, and computed object property keys are in the v1 direct bridge subset
- **refused** `backend/bluets-bluejs/src/expression.rs:585` — only property delete targets are in the v1 direct bridge subset
- **refused** `backend/bluets-bluejs/src/expression.rs:178` — parentheses are required when mixing `??` with `&&` or `||`
- **refused** `backend/bluets-bluejs/src/expression.rs:186` — parentheses are required when mixing `??` with `&&` or `||`
- **refused** `backend/bluets-bluejs/src/expression/templates.rs:80` — unsupported expression token `?.` in a template substitution
- **refused** `backend/bluets-bluejs/src/expression.rs:72` — unsupported expression token `{}`
- **refused** `backend/bluets-bluejs/src/expression.rs:665` — unsupported keyword `{}` in a runtime expression
- **refused** `backend/bluets-bluejs/src/expression.rs:650` — unsupported numeric literal
- **refused** `backend/bluets-bluejs/src/expression.rs:814` — unsupported numeric object key
- **refused** `backend/bluets-bluejs/src/expression.rs:692` — unsupported runtime expression token `{}`
- **refused** `backend/bluets-bluejs/src/expression.rs:950` — unsupported string escape in the v1 direct bridge subset

### jsx_direct (8)

- **refused** `backend/bluets-bluejs/src/jsx_direct.rs:116` — JSX needs the `jsx` option
- **refused** `backend/bluets-bluejs/src/jsx_direct.rs:329` — a JSX element has fewer embedded expressions than its syntax
- **refused** `backend/bluets-bluejs/src/jsx_direct.rs:138` — a JSX element is missing its expression group
- **refused** `backend/bluets-bluejs/src/jsx_direct.rs:152` — a JSX element is missing its expression group
- **refused** `backend/bluets-bluejs/src/jsx_direct.rs:162` — a JSX element's expression group is unterminated
- **refused** `backend/bluets-bluejs/src/jsx_direct.rs:119` — cannot use JSX unless the `jsx` option is provided
- **refused** `backend/bluets-bluejs/src/jsx_direct.rs:121` — preserved JSX is not executable; choose `jsx: react` for direct execution
- **refused** `backend/bluets-bluejs/src/jsx_direct.rs:127` — the automatic JSX runtime imports a runtime module, which the direct bridge does not link; use the classic mode with an in-program factory

### lib (14)

- **refused** `backend/bluets-bluejs/src/lib.rs:783` — BlueTS did not retain a canonical target for this runtime import
- **refused** `backend/bluets-bluejs/src/lib.rs:349` — BlueTS rejected the direct script with {} diagnostic(s)
- **refused** `backend/bluets-bluejs/src/lib.rs:754` — JSON data cannot be a direct executable module-graph entry
- **refused** `backend/bluets-bluejs/src/lib.rs:876` — a declaration module cannot be executed directly
- **refused** `backend/bluets-bluejs/src/lib.rs:723` — a declaration module cannot be the direct module-graph entry
- **refused** `backend/bluets-bluejs/src/lib.rs:760` — a declaration module cannot be the direct module-graph entry
- **refused** `backend/bluets-bluejs/src/lib.rs:833` — the direct bridge executes ECMAScript modules only; a CommonJS project is run as \ `--module commonjs` emitted output in a realm with a host-provided CommonJS loader
- **refused** `backend/bluets-bluejs/src/lib.rs:824` — the direct bridge executes ECMAScript modules only; a {} project requires emitted output and a host-provided {} loader
- **refused** `backend/bluets-bluejs/src/lib.rs:796` — the direct bridge has no JSON data module runtime profile
- **refused** `backend/bluets-bluejs/src/lib.rs:789` — the direct bridge links no installed packages: a runtime import of a package \ needs the host-provided module loader of the `bluetsc build` route
- **refused** `backend/bluets-bluejs/src/lib.rs:870` — the requested entry was not retained in the checked source graph
- **refused** `backend/bluets-bluejs/src/lib.rs:748` — the requested module-graph entry was not retained in the checked source graph
- **refused** `backend/bluets-bluejs/src/lib.rs:859` — the v1 direct bridge supports exactly one executable source module
- **refused** `backend/bluets-bluejs/src/lib.rs:366` — {}:{}:{} cannot lower to the current BlueJS bridge: {message}

### lowering (30)

- **refused** `backend/bluets-bluejs/src/lowering/classes.rs:131` — BlueJS implements the standard decorators; `experimentalDecorators` programs run as `bluetsc build --experimental-decorators` output
- **refused** `backend/bluets-bluejs/src/lowering.rs:303` — BlueTS did not retain a canonical target for this runtime import
- **refused** `backend/bluets-bluejs/src/lowering.rs:59` — ESM default exports require the module bridge
- **refused** `backend/bluets-bluejs/src/lowering.rs:66` — ESM named exports require the module bridge
- **refused** `backend/bluets-bluejs/src/lowering/classes.rs:490` — a derived constructor needs a top-level super call for the statements that must follow it
- **refused** `backend/bluets-bluejs/src/lowering.rs:502` — a rest parameter must be the final direct function parameter
- **refused** `backend/bluets-bluejs/src/lowering/namespaces.rs:104` — an ambient const enum needs its uses inlined, which the direct bridge does not do
- **refused** `backend/bluets-bluejs/src/lowering.rs:105` — an exported class requires the module bridge
- **refused** `backend/bluets-bluejs/src/lowering.rs:133` — an exported enum requires the module bridge
- **refused** `backend/bluets-bluejs/src/lowering.rs:111` — an exported namespace requires the module bridge
- **refused** `backend/bluets-bluejs/src/lowering.rs:652` — block-local declarations are outside the direct try subset
- **refused** `backend/bluets-bluejs/src/lowering.rs:672` — body syntax is outside the direct try subset
- **refused** `backend/bluets-bluejs/src/lowering.rs:78` — declared or exported variables require a non-script bridge mode
- **refused** `backend/bluets-bluejs/src/lowering.rs:344` — declared or overloaded functions cannot be lowered to a direct module
- **refused** `backend/bluets-bluejs/src/lowering.rs:338` — declared variables cannot be lowered to a direct module
- **refused** `backend/bluets-bluejs/src/lowering.rs:94` — declared, overloaded, or exported functions require a non-script bridge mode
- **refused** `backend/bluets-bluejs/src/lowering/classes.rs:287` — decorators and auto-accessors need class fields to be defined (the default for ES2022)
- **refused** `backend/bluets-bluejs/src/lowering.rs:496` — destructured parameters are not yet in the v1 direct bridge subset
- **refused** `backend/bluets-bluejs/src/lowering.rs:565` — function body syntax is not yet in the v1 direct bridge subset
- **refused** `backend/bluets-bluejs/src/lowering.rs:721` — loop body syntax is outside the direct while subset
- **refused** `backend/bluets-bluejs/src/lowering.rs:699` — loop-local declarations are outside the direct while subset
- **refused** `backend/bluets-bluejs/src/lowering.rs:658` — loops are outside the direct try subset
- **refused** `backend/bluets-bluejs/src/lowering.rs:705` — nested loops are outside the direct while subset
- **refused** `backend/bluets-bluejs/src/lowering.rs:664` — nested try statements are outside the direct try subset
- **refused** `backend/bluets-bluejs/src/lowering.rs:244` — re-exports require a retained module-graph edge
- **refused** `backend/bluets-bluejs/src/lowering.rs:294` — runtime imports require the direct module-graph bridge
- **refused** `backend/bluets-bluejs/src/lowering.rs:72` — runtime imports require the module bridge
- **refused** `backend/bluets-bluejs/src/lowering/classes.rs:321` — this class member has no direct lowering
- **refused** `backend/bluets-bluejs/src/lowering/namespaces.rs:559` — this declaration cannot appear in a namespace body lowered directly
- **refused** `backend/bluets-bluejs/src/lowering.rs:711` — try statements are outside the direct while body subset

### namespace_analysis (1)

- **refused** `backend/bluets/src/namespace_analysis.rs:591` — a template literal that reads an exported namespace variable is not lowered directly yet

### parser (25)

- **refused** `backend/bluets/src/parser/jsdoc.rs:98` — JSDoc annotations inside runtime bodies require a supported nested declaration context
- **refused** `backend/bluets/src/parser/declarations/typed_declarations.rs:41` — The 'intrinsic' keyword can only be used to declare compiler provided intrinsic types.
- **refused** `backend/bluets/src/parser/declarations/erasure_audit.rs:83` — TypeScript annotations on functions nested in expressions are not supported yet
- **refused** `backend/bluets/src/parser/declarations.rs:463` — TypeScript assertions outside a supported declaration are not in the initial BlueTS matrix
- **refused** `backend/bluets/src/parser/declarations.rs:365` — `{}` is not in the initial BlueTS matrix
- **refused** `backend/bluets/src/parser/declarations/class.rs:119` — a computed class heritage expression is not supported yet
- **refused** `backend/bluets/src/parser/declarations.rs:304` — an async enum is not valid
- **refused** `backend/bluets/src/parser/declarations.rs:316` — an async enum is not valid
- **refused** `backend/bluets/src/parser/declarations/typed_declarations.rs:292` — an async generator with a synchronous iterator annotation is not supported yet
- **refused** `backend/bluets/src/parser/declarations.rs:341` — an async namespace is not valid
- **refused** `backend/bluets/src/parser/declarations/enums.rs:53` — an enum member name with an escape sequence is not supported yet
- **refused** `backend/bluets/src/parser/declarations.rs:198` — an import, `export default`, `export =`, `export *` or export list inside a namespace body is not supported
- **refused** `backend/bluets/src/parser/declarations.rs:289` — declared and async classes are not in the first class form
- **refused** `backend/bluets/src/parser/declarations.rs:380` — decorators and TSX/JSX are not in the initial BlueTS matrix
- **refused** `backend/bluets/src/parser/declarations/typed_declarations.rs:157` — exported or ambient variable binding patterns are not supported yet
- **refused** `backend/bluets/src/parser/declarations/typed_declarations.rs:81` — interface heritage supports only named interface types
- **refused** `backend/bluets/src/parser/declarations/imports_exports.rs:297` — only `export = name;` of a local declaration is supported
- **refused** `backend/bluets/src/parser/declarations/imports_exports.rs:98` — only `import name = require("module")` is supported as an `import =` form
- **refused** `backend/bluets/src/parser/declarations/typed_declarations.rs:180` — optional variables are not valid TypeScript declarations
- **refused** `backend/bluets/src/parser/declarations/typed_declarations.rs:518` — optional, defaulted and rest this parameters are not supported
- **refused** `backend/bluets/src/parser/declarations/typed_declarations.rs:453` — this destructuring pattern is not supported yet
- **refused** `backend/bluets/src/parser/declarations/typed_declarations.rs:169` — this variable binding pattern is not supported yet
- **refused** `backend/bluets/src/parser/type_syntax.rs:418` — tuple rest element must have an array or named tuple annotation
- **refused** `backend/bluets/src/parser/declarations/source_edits.rs:126` — typed arrow parameters are not in the initial BlueTS matrix
- **refused** `backend/bluets/src/parser/implementation.rs:69` — unsupported JSDoc type syntax
