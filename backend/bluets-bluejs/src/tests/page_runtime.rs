// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Shared fixtures for direct BlueTS page-realm regressions.

use super::*;
use blueice_bluets::{AuthorizedModule, AuthorizedModuleLoader, AuthorizedModuleResolution};
use std::collections::{BTreeMap, BTreeSet};

const CALLBACK_METHOD_SOURCE: &str = "interface Visitor { visit(kind: 'text', callback: (value: string) => void): void; visit(kind: 'count', callback: (value: number) => void): void; } let observed: number = 0; function onText(value: string): void { if (value === 'A') { observed += 1; } } function onCount(value: number): void { observed += value; } function dispatch(kind: string, listener: any): void { if (kind === 'text') { listener('A'); } else { listener(2); } } const visitor: Visitor = { visit: dispatch }; visitor.visit('text', onText); visitor.visit('count', onCount); observed;";

#[test]
fn direct_page_failures_retain_exact_original_statement_origins() {
    for (source, line, column) in [
        ("function fail(): void {\n throw 'direct';\n}fail();", 2, 2),
        ("function fail(): void {if(true){\n throw 'direct';\n}}fail();", 2, 2),
        ("function first(): void {throw 'same';}function second(): void {\n throw 'same';\n}second();", 2, 2),
        ("async function fail(): Promise<void> {await 0;\n throw 'direct';\n}fail();", 2, 2),
        ("let observed: number=0;function fail(): void {try {\n throw 'direct';\n}finally{observed=1;}}fail();", 2, 2),
        ("class C {get value(): number {\n throw 'direct';\n}}new C().value;",2,2),
        ("class C {method(): void {\n throw 'direct';\n}}new C().method();",2,2),
        ("class C {static {\n throw 'direct';\n}}",2,2),
        ("function outer(): void {function fail(): void {\n throw 'direct';\n}fail();}outer();",2,2),
        ("let calls: number=0;function fail(): void {while(calls===0){calls++;\n throw 'direct';\n}}fail();",2,2),
        ("class C {constructor(public value: number) {\n throw 'direct';\n}}new C(1);",2,2),
        ("function fail(value: number): void {if(value===1){throw 'first';}else if(value===2){\n throw 'direct';\n}}fail(2);",2,2),
    ] {
        let artifact=compile_direct_script(ENTRY,&MapLoader::from([ModuleSource::new(ENTRY,source)]),CompilerOptions::default()).unwrap();
        let mut runtime=bluejs::BlueJsPageRuntime::default();
        runtime.open_realm(7,origin()).unwrap();
        runtime.configure_realm_bindings(7,|host| {
            host.install_web_file_api()?;
            host.install_window_aliases()?;
            host.install_host_console()?;
            host.install_host_error_reporting()?;
            host.install_host_rejection_tracking()
        }).unwrap();
        let attachment=artifact.attach_in_page_realm(&mut runtime,7,&origin()).unwrap();
        let _result=runtime.execute_program(7,attachment.handle);
        runtime.run_microtask_checkpoint(7).unwrap();
        runtime.run_task_turn(7,0,64).unwrap();
        let messages=runtime.drain_console(7).unwrap();
        assert_eq!(messages.records.len(),1,"{source}: {messages:?}");
        let location=messages.records[0].source.as_ref().unwrap_or_else(||panic!("missing original source: {source}: {messages:?}"));
        assert_eq!((location.filename.as_str(),location.line,location.column),(ENTRY,line,column),"{source}");
    }
}

#[test]
fn direct_diagnostic_certificates_reject_changed_artifacts_and_charge_installation() {
    for corruption in ["source", "ast", "budget"] {
        let mut artifact = artifact();
        let mut config = bluejs::BlueJsPageRuntimeConfig::default();
        match corruption {
            "source" => artifact
                .sources
                .iter_mut()
                .find(|source| !source.module.ends_with(".d.ts"))
                .unwrap()
                .content_hash
                .push('x'),
            "ast" => {
                let bluejs::BlueJsProgramV1::Script(program) = &mut artifact.program else {
                    unreachable!()
                };
                let bluejs::Stmt::VarDecl(_, declarations) = &mut program.body[0] else {
                    unreachable!()
                };
                declarations[0].init = Some(bluejs::Expr::Binary {
                    op: bluejs::BinaryOp::Add,
                    left: Box::new(bluejs::Expr::Number(41.0)),
                    right: Box::new(bluejs::Expr::Number(2.0)),
                });
                artifact.bytecode = artifact.program.compile().unwrap();
            }
            "budget" => config.max_bytecode_bytes_per_realm = artifact.bytecode.bytes().len(),
            _ => unreachable!(),
        }
        let mut runtime = bluejs::BlueJsPageRuntime::new(config).unwrap();
        runtime.open_realm(7, origin()).unwrap();
        assert!(
            artifact
                .attach_in_page_realm(&mut runtime, 7, &origin())
                .is_err(),
            "{corruption}"
        );
        assert!(
            runtime.program_handles(7).unwrap().is_empty(),
            "{corruption}"
        );
        assert_eq!(
            runtime.realm_stats(7).unwrap().bytecode_bytes,
            0,
            "{corruption}"
        );
    }
}

#[test]
fn direct_module_default_snapshot_retains_a_complete_statement_inventory() {
    let artifact = compile_direct_module(
        MODULE_ENTRY,
        &MapLoader::from([ModuleSource::new(
            MODULE_ENTRY,
            "const value: number=1;export default value;value;",
        )]),
        CompilerOptions::default(),
    )
    .unwrap();
    let bluejs::BlueJsProgramV1::Module(module) = &artifact.program else {
        unreachable!()
    };
    assert_eq!(artifact.provenance.len(), module.body.len());
    let mut registry = bluejs::BlueJsProgramRegistry::default();
    artifact.attach_in(&mut registry).unwrap();
}

fn diagnostic_runtime() -> bluejs::BlueJsPageRuntime {
    let mut runtime = bluejs::BlueJsPageRuntime::default();
    runtime.open_realm(7, origin()).unwrap();
    runtime
        .configure_realm_bindings(7, |host| {
            host.install_web_file_api()?;
            host.install_window_aliases()?;
            host.install_host_console()?;
            host.install_host_error_reporting()?;
            host.install_host_rejection_tracking()
        })
        .unwrap();
    runtime
}

#[test]
fn direct_expression_failures_use_their_own_original_token_positions() {
    let mut failures = Vec::new();
    for (name, source, line, column) in [
        (
            "binary operand",
            "const absent: any=null;const value: any=1 + (\n absent.field);",
            2,
            2,
        ),
        (
            "call argument",
            "function read(value: any): void {}const absent: any=null;read(\n absent.field);",
            2,
            2,
        ),
        (
            "computed key",
            "const key: any=null;const container: any={};container[\n key.field];",
            2,
            2,
        ),
        (
            "prefix reference",
            "const absent: any=null;++\n absent.field;",
            2,
            2,
        ),
        (
            "assignment reference",
            "const absent: any=null;\n absent.field=1;",
            2,
            2,
        ),
        (
            "constructor application",
            "const C: any=0;\nnew\n C();",
            2,
            1,
        ),
        (
            "constructor with repeated identifier",
            "const C: any=0;\nnew\n C(C);",
            2,
            1,
        ),
        (
            "array element",
            "const absent: any=null;const values: any=[\n absent.field];",
            2,
            2,
        ),
        (
            "object value",
            "const absent: any=null;const value: any={field:\n absent.field};",
            2,
            2,
        ),
        (
            "conditional branch",
            "const absent: any=null;const value: any=true ?\n absent.field : 1;",
            2,
            2,
        ),
        (
            "logical operand",
            "const absent: any=null;const value: any=1 &&\n absent.field;",
            2,
            2,
        ),
        (
            "erased assertion",
            "const absent: any=null;const value: any=1 + (\n (absent as any).field);",
            2,
            2,
        ),
        (
            "member intermediates",
            "const absent: any=null;const value: any=0 +(\n absent.field.deep);",
            2,
            2,
        ),
        (
            "object computed key",
            "const absent: any=null;const value: any={[\n absent.field]:1};",
            2,
            2,
        ),
        (
            "later operand in repeated binary tier",
            "const absent: any=null;const value: any=1 + 2 + (\n absent.field);",
            2,
            2,
        ),
        (
            "earlier operand in repeated binary tier",
            "const absent: any=null;const value: any=1 + (\n absent.field) + 2;",
            2,
            2,
        ),
        (
            "nullish operand",
            "const absent: any=null;const value: any=null ?? (\n absent.field);",
            2,
            2,
        ),
        (
            "nested unary operand",
            "const absent: any=null;const value: any=!!\n absent.field;",
            2,
            2,
        ),
        (
            "postfix reference",
            "const absent: any=null;const value: any=0 + (\n absent.field++);",
            2,
            2,
        ),
        (
            "assignment value",
            "const absent: any=null;let value: any=0;value=\n absent.field;",
            2,
            2,
        ),
        (
            "default parameter",
            "const absent: any=null;function read(value: any=\n absent.field): void {}read();",
            2,
            2,
        ),
        (
            "postfix assertion",
            "const absent: any=null;const value: any=1 + (\n absent!.field);",
            2,
            2,
        ),
    ] {
        let artifact = compile_direct_script(
            ENTRY,
            &MapLoader::from([ModuleSource::new(ENTRY, source)]),
            CompilerOptions::default(),
        )
        .unwrap_or_else(|error| panic!("{name}: {error:?}"));
        let mut runtime = diagnostic_runtime();
        let attachment = artifact
            .attach_in_page_realm(&mut runtime, 7, &origin())
            .unwrap();
        assert!(
            runtime.execute_program(7, attachment.handle).is_err(),
            "{name}"
        );
        let messages = runtime.drain_console(7).unwrap();
        assert_eq!(messages.records.len(), 1, "{name}: {messages:?}");
        let actual = messages.records[0]
            .source
            .as_ref()
            .map(|source| (source.filename.as_str(), source.line, source.column));
        if actual != Some((ENTRY, line, column)) {
            failures.push((
                name,
                actual.map(|(file, line, column)| (file.to_owned(), line, column)),
            ));
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}

#[test]
fn direct_source_coordinates_preserve_original_unicode_and_line_terminators() {
    for newline in ["\r", "\r\n", "\u{2028}", "\u{2029}"] {
        let source=format!("const face: string='😀';{newline}function fail(): void {{{newline} throw 'direct';{newline}}}fail();");
        let artifact = compile_direct_script(
            ENTRY,
            &MapLoader::from([ModuleSource::new(ENTRY, &source)]),
            CompilerOptions::default(),
        )
        .unwrap();
        let mut runtime = diagnostic_runtime();
        let attachment = artifact
            .attach_in_page_realm(&mut runtime, 7, &origin())
            .unwrap();
        assert!(runtime.execute_program(7, attachment.handle).is_err());
        let messages = runtime.drain_console(7).unwrap();
        assert_eq!(messages.records.len(), 1);
        let location = messages.records[0].source.as_ref().unwrap();
        assert_eq!(
            (location.filename.as_str(), location.line, location.column),
            (ENTRY, 3, 2),
            "{source:?}"
        );
    }
}

#[test]
fn direct_module_dependency_failures_keep_original_origins_before_and_after_await() {
    for (awaited, kind) in [false, true]
        .into_iter()
        .flat_map(|awaited| ["throw", "operand", "template", "class"].map(|kind| (awaited, kind)))
    {
        let prefix = if awaited { "await 0;\n" } else { "" };
        let source = match kind {
            "operand" => format!("export const absent: any=null;\n{prefix}export const value: any=0 + (\n absent.field);"),
            "template" => format!("export const absent: any=null;\n{prefix}export const value: any=`value:${{\n absent.field}}`;"),
            "class" => format!("export const marker: number=0;\n{prefix}const C=class {{go(): void {{\n throw 'dependency-class';}}}};new C().go();"),
            _ => format!("export const marker: number=0;\n{prefix}function fail(): void {{\n throw 'dependency';\n}}fail();"),
        };
        let graph = compile_direct_module_graph(
            GRAPH_ENTRY,
            &MapLoader::from([
                ModuleSource::new(GRAPH_ENTRY, "import './dep.ts';"),
                ModuleSource::new("graph/dep.ts", &source),
            ]),
            CompilerOptions::default(),
        )
        .unwrap();
        let mut runtime = diagnostic_runtime();
        let attachment = graph
            .attach_in_page_realm(&mut runtime, 7, &origin())
            .unwrap();
        assert!(attachment.execute_in_page_realm(&mut runtime, 7).is_err());
        runtime.run_microtask_checkpoint(7).unwrap();
        let messages = runtime.drain_console(7).unwrap();
        assert_eq!(messages.records.len(), 1, "{messages:?}");
        let location = messages.records[0].source.as_ref().unwrap();
        assert_eq!(
            (location.filename.as_str(), location.line, location.column),
            ("graph/dep.ts", if awaited { 4 } else { 3 }, 2)
        );
    }
}

#[test]
fn direct_mapped_callers_cannot_supply_dynamic_function_body_origins() {
    for call in [
        "dynamic();",
        "const value: any=`${dynamic()}`;",
        "const C=class {go(): void {dynamic();}};new C().go();",
    ] {
        let source = format!("const dynamic: any=Function(\"throw 'dynamic'\");{call}");
        let artifact = compile_direct_script(
            ENTRY,
            &MapLoader::from([ModuleSource::new(ENTRY, &source)]),
            CompilerOptions {
                ambient_declaration_modules: vec![ModuleSource::new(
                    "memory:///owner.d.ts",
                    "declare function Function(source: string): any;",
                )],
                ..CompilerOptions::default()
            },
        )
        .unwrap();
        let mut runtime = diagnostic_runtime();
        let attachment = artifact
            .attach_in_page_realm(&mut runtime, 7, &origin())
            .unwrap();
        assert!(runtime.execute_program(7, attachment.handle).is_err());
        let messages = runtime.drain_console(7).unwrap();
        assert_eq!(messages.records.len(), 1, "{messages:?}");
        assert!(messages.records[0].source.is_none(), "{messages:?}");
    }
}

#[test]
fn direct_templates_and_class_expressions_use_their_descendants_original_sources() {
    let mut failures = Vec::new();
    for (name, source, line, column) in [
        ("template operand", "const absent: any=null;const value: any=`value:${\n absent.field}`;", 2, 2),
        ("later substitution", "const absent: any=null;const value: any=`${0}\n${\n absent.field}`;", 3, 2),
        ("template array element", "const absent: any=null;const value: any=[`inner:${\n absent.field}`];", 2, 2),
        ("template argument", "function read(value: any): void {}const absent: any=null;const value: any=`${read(\n absent.field)}`;", 2, 2),
        ("class method", "const C=class {fail(): void {\n throw 'method';}};new C().fail();", 2, 2),
        ("class getter", "const C=class {get value(): number {\n throw 'getter';}};new C().value;", 2, 2),
        ("class constructor", "const C=class {constructor() {\n throw 'constructor';}};new C();", 2, 2),
        ("class field", "const absent: any=null;const C=class {value: any=0 + (\n absent.field);};new C();", 2, 2),
        ("class static block", "const C=class {static {\n throw 'static';}};", 2, 2),
        ("class template field", "const absent: any=null;const C=class {value: any=`${\n absent.field}`;};new C();", 2, 2),
        ("class default parameter", "const absent: any=null;const C=class {fail(value: any=\n absent.field): void {}};new C().fail();", 2, 2),
        ("class constructor prologue", "const C=class {constructor(public value: number) {\n throw 'prologue';}};new C(0);", 2, 2),
        ("derived class prologue", "class B {}const C=class extends B {constructor(public value: number) {super();\n throw 'derived';}};new C(0);", 2, 2),
        ("nested class expression", "const Outer=class {fail(): void {const Inner=class {go(): void {\n throw 'nested';}};new Inner().go();}};new Outer().fail();", 2, 2),
        ("class method template", "const absent: any=null;const C=class {fail(): void {const value: any=`value:${\n absent.field}`;}};new C().fail();", 2, 2),
    ] {
        let artifact = compile_direct_script(ENTRY, &MapLoader::from([ModuleSource::new(ENTRY,source)]),CompilerOptions::default())
            .unwrap_or_else(|error| panic!("{name}: {error:?}"));
        let mut runtime = diagnostic_runtime();
        let attachment = artifact.attach_in_page_realm(&mut runtime,7,&origin()).unwrap();
        assert!(runtime.execute_program(7,attachment.handle).is_err(),"{name}");
        let messages = runtime.drain_console(7).unwrap();
        assert_eq!(messages.records.len(),1,"{name}: {messages:?}");
        let actual = messages.records[0].source.as_ref().map(|source|(source.filename.as_str(),source.line,source.column));
        if actual!=Some((ENTRY,line,column)) {failures.push((name,actual.map(|(file,line,column)|(file.to_owned(),line,column))));}
    }
    assert!(failures.is_empty(), "{failures:?}");
}

#[test]
fn class_expression_nested_capture_refusal_cannot_be_overwritten_by_its_parent() {
    let source = format!(
        "const C=class {{fail(x: any): void {{const value: any=`{}`;}}}};",
        "${x}".repeat(50_000)
    );
    let result = compile_direct_script(
        ENTRY,
        &MapLoader::from([ModuleSource::new(ENTRY, &source)]),
        CompilerOptions::default(),
    );
    assert!(
        matches!(result,Err(BridgeError::ProvenanceAttachment(message)) if message.contains("byte budget"))
    );
}

#[test]
fn embedded_direct_sources_preserve_utf16_columns_and_original_line_terminators() {
    for newline in ["", "\r", "\r\n", "\u{2028}", "\u{2029}"] {
        for (source, marker) in [
            (format!("const absent: any=null;const face: string='😀';const value: any=`🧊${{{newline} absent.field}}`;"), "absent.field"),
            (format!("const face: string='😀';const C=class {{go(): void {{{newline} throw 'class';}}}};new C().go();"), "throw"),
        ] {
            let offset=source.rfind(marker).unwrap();
            let expected=if newline.is_empty() {(1,source[..offset].encode_utf16().count() as u32 + 1)}else{(2,2)};
            let artifact=compile_direct_script(ENTRY,&MapLoader::from([ModuleSource::new(ENTRY,&source)]),CompilerOptions::default()).unwrap();
            let mut runtime=diagnostic_runtime();
            let attachment=artifact.attach_in_page_realm(&mut runtime,7,&origin()).unwrap();
            assert!(runtime.execute_program(7,attachment.handle).is_err());
            let messages=runtime.drain_console(7).unwrap();
            assert_eq!(messages.records.len(),1,"{source}: {messages:?}");
            let location=messages.records[0].source.as_ref().unwrap();
            assert_eq!((location.filename.as_str(),location.line,location.column),(ENTRY,expected.0,expected.1),"{source}");
        }
    }
}

#[test]
fn assignment_field_class_expression_descendants_keep_original_sources() {
    let source = "const C=class {get value(): number {\n throw 'unmapped';}};new C().value;";
    let artifact = compile_direct_script(
        ENTRY,
        &MapLoader::from([ModuleSource::new(ENTRY, source)]),
        CompilerOptions {
            use_define_for_class_fields: Some(false),
            ..CompilerOptions::default()
        },
    )
    .unwrap();
    let mut runtime = diagnostic_runtime();
    let attachment = artifact
        .attach_in_page_realm(&mut runtime, 7, &origin())
        .unwrap();
    assert!(runtime.execute_program(7, attachment.handle).is_err());
    let messages = runtime.drain_console(7).unwrap();
    assert_eq!(messages.records.len(), 1, "{messages:?}");
    let location = messages.records[0].source.as_ref().unwrap();
    assert_eq!(
        (location.filename.as_str(), location.line, location.column),
        (ENTRY, 2, 2)
    );
}

fn artifact() -> DirectScript {
    compile_direct_script(
        ENTRY,
        &MapLoader::from([ModuleSource::new(
            ENTRY,
            "const answer: number = 40 + 2; answer;",
        )]),
        CompilerOptions::default(),
    )
    .unwrap()
}

#[test]
fn checked_finalization_registry_callbacks_run_in_page_browser_turns() {
    let artifact = compile_direct_script(
        ENTRY,
        &MapLoader::from([ModuleSource::new(ENTRY, "function cleanup(held: string): void { record(held); } const registry = new FinalizationRegistry<string>(cleanup); async function pressure() { return 'x'.repeat(400000); } function poll(): void { registry.register({}, 'cleanup'); pressure(); pressure(); pressure(); } poll();")]),
        CompilerOptions {
            require_declared_global_calls: true,
            ambient_declaration_modules: vec![ModuleSource::new("memory:///owner.d.ts", "declare const FinalizationRegistry: FinalizationRegistryConstructor; declare function record(value: string): void;")],
            ..CompilerOptions::default()
        },
    ).unwrap();
    let log = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let output = log.clone();
    let mut runtime = bluejs::BlueJsPageRuntime::default();
    runtime.open_realm(7, origin()).unwrap();
    runtime
        .configure_realm_bindings(7, |host| {
            host.install_global_function("record", 1, move |args: &[bluejs::HostValue]| {
                output.borrow_mut().push(args[0].clone());
                Ok(bluejs::HostValue::Undefined)
            })
        })
        .unwrap();
    let mut debug = DirectDebugRegistry::default();
    let attachment = artifact
        .attach_debug_in_page_realm(&mut runtime, 7, &origin(), &mut debug)
        .unwrap();
    runtime.execute_program(7, attachment.handle).unwrap();
    runtime.run_microtask_checkpoint(7).unwrap();
    assert!(log.borrow().is_empty());
    runtime.flush_drag_tasks(7).unwrap();
    assert_eq!(*log.borrow(), [bluejs::HostValue::String("cleanup".into())]);
}

#[test]
fn checked_native_event_callbacks_finish_microtasks_before_the_next_listener() {
    let artifact = compile_direct_script(
        ENTRY,
        &MapLoader::from([ModuleSource::new(ENTRY, "let ready: boolean = false; function publish(): void { ready = true; record('micro'); } function first(): void { record('first'); queueMicrotask(publish); } function second(): void { record(ready ? 'second:ready' : 'second:early'); } node().addEventListener('click', first); node().addEventListener('click', second);")]),
        CompilerOptions {
            require_declared_global_calls: true,
            ambient_declaration_modules: vec![ModuleSource::new("memory:///owner.d.ts", "declare function node(): { addEventListener(type: string, callback: () => void): void }; declare function queueMicrotask(callback: () => void): void; declare function record(value: string): void;")],
            ..CompilerOptions::default()
        },
    ).unwrap();
    let log = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let output = log.clone();
    let mut runtime = bluejs::BlueJsPageRuntime::default();
    runtime.open_realm(7, origin()).unwrap();
    let key = bluejs::HostObjectKey::new(7, 1, 2);
    let mut family = None;
    runtime
        .configure_realm_bindings(7, |host| {
            host.install_web_file_api()?;
            host.install_host_timers()?;
            let nodes = host.create_host_object_family()?;
            host.install_host_node_event_methods(nodes, |key| Ok(vec![key]))?;
            host.install_global_object_factory(
                "node",
                0,
                nodes,
                move |_: &[bluejs::HostValue]| Ok(Some(key)),
            )?;
            host.install_global_function("record", 1, move |args: &[bluejs::HostValue]| {
                output.borrow_mut().push(args[0].clone());
                Ok(bluejs::HostValue::Undefined)
            })?;
            family = Some(nodes);
            Ok(())
        })
        .unwrap();
    let mut debug = DirectDebugRegistry::default();
    let attachment = artifact
        .attach_debug_in_page_realm(&mut runtime, 7, &origin(), &mut debug)
        .unwrap();
    runtime.execute_program(7, attachment.handle).unwrap();
    runtime
        .dispatch_host_click(7, family.unwrap(), key)
        .unwrap();
    assert_eq!(
        *log.borrow(),
        ["first", "micro", "second:ready"].map(|value| bluejs::HostValue::String(value.into()))
    );
}

fn origin() -> bluejs::BlueJsPageOrigin {
    bluejs::BlueJsPageOrigin::new("https://example.test").unwrap()
}

fn module_graph() -> DirectModuleGraph {
    let entry = "page:///app/main.ts";
    let dependency = "page:///app/dependency.ts";
    compile_direct_module_graph(
        entry,
        &AuthorizedModuleLoader::new(
            [
                AuthorizedModule::new(
                    entry,
                    "import { value } from './dependency'; \
                     export const answer: number = value + 1; answer;",
                ),
                AuthorizedModule::new(dependency, "export const value: number = 41;"),
            ],
            [AuthorizedModuleResolution::new(
                entry,
                "./dependency",
                dependency,
            )],
        )
        .unwrap(),
        CompilerOptions {
            resolver_fingerprint: "page-authorized-resolver-v1".to_string(),
            ..CompilerOptions::default()
        },
    )
    .unwrap()
}

fn class_options() -> CompilerOptions {
    CompilerOptions::default()
}

fn run_direct_page_script(source: &str) -> bluejs::Value {
    let artifact = compile_direct_script(
        ENTRY,
        &MapLoader::from([ModuleSource::new(ENTRY, source)]),
        class_options(),
    )
    .unwrap();
    let mut owner = DirectPageRealmOwner::default();
    owner.open_realm(7, origin()).unwrap();
    let attachment = owner.attach_script(&artifact, 7, &origin()).unwrap();
    owner.execute_program(7, &attachment).unwrap()
}

mod classes;
mod control_flow;
mod debugger;
mod declarations;
mod lifecycle;
mod module_graph;
