// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Public, bounded lookup for debugger-facing generated JavaScript positions.

use blueice_bluets::{
    compile, CompilerOptions, EcmaTarget, MapLoader, ModuleKind, ModuleSource, NewLine,
    SourceMapLookupError, SourceMapOriginalPosition,
};

fn position(text: &str, offset: usize) -> (usize, usize) {
    let (mut line, mut column) = (0, 0);
    let mut characters = text[..offset].chars().peekable();
    while let Some(character) = characters.next() {
        if character == '\n' || (character == '\r' && characters.peek() != Some(&'\n')) {
            line += 1;
            column = 0;
        } else {
            column += character.len_utf16();
        }
    }
    (line, column)
}

fn lookup(
    map: &blueice_bluets::SourceMap,
    javascript: &str,
    offset: usize,
) -> Option<SourceMapOriginalPosition> {
    let (line, column) = position(javascript, offset);
    map.original_position_at(javascript, line, column, 100_000, 16_000_000)
        .unwrap()
}

#[test]
fn public_lookup_retains_relocated_decorator_and_hides_generated_helper_frames() {
    let source = include_str!("fixtures/k11_source_maps/decorated.ts");
    let module = "memory:///main.ts";
    let result = compile(
        module,
        &MapLoader::from([ModuleSource::new(module, source)]),
        CompilerOptions {
            source_map: true,
            inline_sources: true,
            ..CompilerOptions::default()
        },
    );
    assert!(!result.has_errors(), "{:#?}", result.diagnostics);
    let output = result.output.unwrap();
    let artifact = &output.artifacts[module];
    let javascript = &artifact.javascript;
    let map = artifact.source_map.as_ref().unwrap();
    let relocated = javascript.find("_method_decorators = [decoSite]").unwrap()
        + "_method_decorators = [".len();
    let (line, column) = position(source, source.find("@decoSite").unwrap() + 1);
    assert_eq!(
        lookup(map, javascript, relocated),
        Some(SourceMapOriginalPosition {
            source_index: 0,
            line,
            column_utf16: column,
            name_index: None,
        })
    );
    let exact = map
        .original_positions_at_exact(
            javascript,
            &[position(javascript, relocated)],
            100_000,
            16_000_000,
        )
        .unwrap();
    assert_eq!(exact, vec![lookup(map, javascript, relocated)]);
    for generated in ["var __bluetsEsDecorate", "let _instanceExtraInitializers"] {
        assert_eq!(
            map.original_positions_at_exact(
                javascript,
                &[position(javascript, javascript.find(generated).unwrap())],
                100_000,
                16_000_000
            )
            .unwrap(),
            vec![None]
        );
        assert_eq!(
            lookup(map, javascript, javascript.find(generated).unwrap()),
            None,
            "{generated}: synthetic helper/scaffold must not acquire user provenance"
        );
    }
}

#[test]
fn public_lookup_validates_the_whole_stream_and_bounds_work() {
    let module = "memory:///main.ts";
    let source = "const label: string = '😀';\n";
    let result = compile(
        module,
        &MapLoader::from([ModuleSource::new(module, source)]),
        CompilerOptions {
            source_map: true,
            inline_sources: true,
            ..CompilerOptions::default()
        },
    );
    assert!(!result.has_errors(), "{:#?}", result.diagnostics);
    let output = result.output.unwrap();
    let artifact = &output.artifacts[module];
    let javascript = &artifact.javascript;
    let map = artifact.source_map.as_ref().unwrap();
    let string = javascript.find("'😀'").unwrap();
    let (generated_line, generated_column) = position(javascript, string);
    let (source_line, source_column) = position(source, source.find("'😀'").unwrap());
    assert_eq!(
        map.original_position_at(
            javascript,
            generated_line,
            generated_column,
            100_000,
            16_000_000
        )
        .unwrap(),
        Some(SourceMapOriginalPosition {
            source_index: 0,
            line: source_line,
            column_utf16: source_column,
            name_index: None,
        })
    );
    assert_eq!(
        map.original_position_at(javascript, generated_line, generated_column, 0, 16_000_000),
        Err(SourceMapLookupError::SegmentLimit)
    );
    assert_eq!(
        map.original_position_at(javascript, generated_line, generated_column, 100_000, 1),
        Err(SourceMapLookupError::InputLimit)
    );
    let mut many_empty_names = map.clone();
    many_empty_names.names = vec![String::new(); 1024];
    assert_eq!(
        many_empty_names.original_position_at(
            javascript,
            generated_line,
            generated_column,
            100_000,
            100
        ),
        Err(SourceMapLookupError::InputLimit),
        "empty table entries must still consume the input budget"
    );
    assert_eq!(
        map.original_position_at(
            javascript,
            javascript.lines().count() + 1,
            0,
            100_000,
            16_000_000
        ),
        Err(SourceMapLookupError::QueryOutOfBounds)
    );
    let mut malformed = map.clone();
    malformed.mappings.push_str(";!");
    assert_eq!(
        malformed.original_position_at(
            javascript,
            generated_line,
            generated_column,
            100_000,
            16_000_000
        ),
        Err(SourceMapLookupError::MalformedMap),
        "an early lookup cannot ignore a malformed later segment"
    );
    malformed = map.clone();
    malformed.sources_content.clear();
    assert_eq!(
        malformed.original_position_at(
            javascript,
            generated_line,
            generated_column,
            100_000,
            16_000_000
        ),
        Err(SourceMapLookupError::MalformedMap)
    );
    malformed = map.clone();
    malformed
        .mappings
        .push_str(&";".repeat(javascript.lines().count() + 2));
    assert_eq!(
        malformed.original_position_at(
            javascript,
            generated_line,
            generated_column,
            100_000,
            16_000_000
        ),
        Err(SourceMapLookupError::MalformedMap),
        "empty mapping lines beyond generated JavaScript must be rejected"
    );
}

#[test]
fn public_lookup_distinguishes_legacy_metadata_and_parameter_helper_sites() {
    let source = include_str!("fixtures/k11_source_maps/legacy_parameter_metadata.ts");
    let module = "memory:///main.ts";
    let result = compile(
        module,
        &MapLoader::from([ModuleSource::new(module, source)]),
        CompilerOptions {
            experimental_decorators: true,
            emit_decorator_metadata: true,
            source_map: true,
            inline_sources: true,
            ..CompilerOptions::default()
        },
    );
    assert!(!result.has_errors(), "{:#?}", result.diagnostics);
    let output = result.output.unwrap();
    let artifact = &output.artifacts[module];
    let javascript = &artifact.javascript;
    let map = artifact.source_map.as_ref().unwrap();
    for definition in [
        "var __bluetsDecorate",
        "var __bluetsParam",
        "var __bluetsMetadata",
    ] {
        assert_eq!(
            lookup(map, javascript, javascript.find(definition).unwrap()),
            None,
            "{definition} is generated-only"
        );
    }
    let body = javascript.find("class Example").unwrap();
    let call = body + javascript[body..].find("__bluetsDecorate([").unwrap();
    let parameter_call = call + javascript[call..].find("__bluetsParam(0").unwrap();
    let (line, column_utf16) = position(source, source.find("@parameterDecor").unwrap() + 1);
    assert_eq!(
        lookup(map, javascript, parameter_call),
        Some(SourceMapOriginalPosition {
            source_index: 0,
            line,
            column_utf16,
            name_index: None,
        })
    );
    let metadata_call = call + javascript[call..].find("__bluetsMetadata(").unwrap();
    assert_eq!(lookup(map, javascript, metadata_call), None);
}

#[test]
fn public_lookup_keeps_non_decorator_helpers_and_system_scaffolding_unmapped() {
    let module = "memory:///main.ts";
    let spread_source = include_str!("fixtures/k11_source_maps/object_spread_helper.ts");
    let spread = compile(
        module,
        &MapLoader::from([ModuleSource::new(module, spread_source)]),
        CompilerOptions {
            target: EcmaTarget::Es5,
            source_map: true,
            inline_sources: true,
            ..CompilerOptions::default()
        },
    );
    assert!(!spread.has_errors(), "{:#?}", spread.diagnostics);
    let spread_output = spread.output.unwrap();
    let artifact = &spread_output.artifacts[module];
    let javascript = &artifact.javascript;
    let map = artifact.source_map.as_ref().unwrap();
    let definition = javascript
        .find("function __blueice_target_object_properties")
        .unwrap();
    assert_eq!(lookup(map, javascript, definition), None);
    let body = javascript.find("var merged").unwrap();
    let call = body
        + javascript[body..]
            .find("__blueice_target_object_properties_")
            .unwrap();
    let (line, column_utf16) = position(
        spread_source,
        spread_source.find("merged").unwrap() + "merged".len(),
    );
    assert_eq!(
        lookup(map, javascript, call),
        Some(SourceMapOriginalPosition {
            source_index: 0,
            line,
            column_utf16,
            name_index: None,
        })
    );

    let system_source = include_str!("fixtures/k11_source_maps/system_wrapper.ts");
    for new_line in [NewLine::Lf, NewLine::CrLf] {
        let system = compile(
            module,
            &MapLoader::from([ModuleSource::new(module, system_source)]),
            CompilerOptions {
                module_kind: ModuleKind::System,
                source_map: true,
                inline_sources: true,
                new_line,
                ..CompilerOptions::default()
            },
        );
        assert!(!system.has_errors(), "{:#?}", system.diagnostics);
        let system_output = system.output.unwrap();
        let artifact = &system_output.artifacts[module];
        let javascript = &artifact.javascript;
        let map = artifact.source_map.as_ref().unwrap();
        assert_eq!(
            lookup(map, javascript, javascript.find("System.register").unwrap()),
            None,
            "the System wrapper stays unmapped with {new_line:?} output"
        );
        let (line, column_utf16) = position(system_source, system_source.find("console").unwrap());
        assert_eq!(
            lookup(map, javascript, javascript.find("console.log").unwrap()),
            Some(SourceMapOriginalPosition {
                source_index: 0,
                line,
                column_utf16,
                name_index: None,
            })
        );
    }
}

#[test]
fn exact_batch_lookup_keeps_order_duplicates_and_unmapped_gaps() {
    let map = blueice_bluets::SourceMap {
        file: "sample.js".into(),
        sources: vec!["memory:///sample.ts".into()],
        sources_content: vec!["one two;".into()],
        inline_sources: true,
        source_root: String::new(),
        names: Vec::new(),
        mappings: "AAAA,GAAI".into(),
    };
    let javascript = "ab cd;";
    let zero = Some(SourceMapOriginalPosition {
        source_index: 0,
        line: 0,
        column_utf16: 0,
        name_index: None,
    });
    let four = Some(SourceMapOriginalPosition {
        source_index: 0,
        line: 0,
        column_utf16: 4,
        name_index: None,
    });
    let queries = [(0, 3), (0, 1), (0, 0), (0, 4), (0, 3)];
    assert_eq!(
        map.original_positions_at_exact(javascript, &queries, 100, 10_000)
            .unwrap(),
        vec![four, None, zero, None, four]
    );
    assert_eq!(
        map.original_position_at(javascript, 0, 1, 100, 10_000)
            .unwrap(),
        zero
    );
    assert_eq!(
        map.original_positions_at_exact(javascript, &queries, 4, 10_000),
        Err(SourceMapLookupError::SegmentLimit)
    );
    assert_eq!(
        map.original_positions_at_exact(javascript, &queries, 100, 1),
        Err(SourceMapLookupError::InputLimit)
    );
    assert_eq!(
        map.original_positions_at_exact(javascript, &[(0, 7)], 100, 10_000),
        Err(SourceMapLookupError::QueryOutOfBounds)
    );
    let mut malformed = map.clone();
    malformed.mappings.push_str(",!");
    assert_eq!(
        malformed.original_positions_at_exact(javascript, &[(0, 0)], 100, 10_000),
        Err(SourceMapLookupError::MalformedMap)
    );
    assert_eq!(
        malformed.original_positions_at_exact(javascript, &[], 100, 10_000),
        Err(SourceMapLookupError::MalformedMap)
    );
    let mut unmapped = map;
    unmapped.mappings = "AAAA,G".into();
    assert_eq!(
        unmapped
            .original_positions_at_exact(javascript, &[(0, 3), (0, 0)], 100, 10_000)
            .unwrap(),
        vec![None, zero]
    );
}

#[test]
fn exact_lookup_accepts_the_emitters_original_cr_and_unicode_separator_coordinates() {
    let module = "memory:///newline.ts";
    for newline in ["\r", "\r\n", "\u{2028}", "\u{2029}"] {
        let source = format!("const face: string='😀';{newline}throw 'original';");
        let result = compile(
            module,
            &MapLoader::from([ModuleSource::new(module, &source)]),
            CompilerOptions {
                source_map: true,
                inline_sources: true,
                ..CompilerOptions::default()
            },
        );
        assert!(!result.has_errors(), "{:?}", result.diagnostics);
        let output = result.output.unwrap();
        let artifact = &output.artifacts[module];
        let generated = position(
            &artifact.javascript,
            artifact.javascript.find("throw").unwrap(),
        );
        let expected = position(&source, source.find("throw").unwrap());
        let positions = artifact
            .source_map
            .as_ref()
            .unwrap()
            .original_positions_at_exact(&artifact.javascript, &[generated], 100_000, 16_000_000)
            .unwrap();
        let position = positions[0].expect("exact original throw token");
        assert_eq!(
            (position.line, position.column_utf16),
            expected,
            "{source:?}"
        );
    }
}

#[test]
fn diagnostic_maps_certify_copied_pattern_tokens_without_changing_javascript() {
    let module = "memory:///binding.ts";
    for (source, token) in [
        ("const\n {value}: any=null;", "{value}"),
        ("const\n [value]: any=null;", "[value]"),
        (
            "await 0;export default function(){const\n {value}: any=null;}",
            "{value}",
        ),
    ] {
        let loader = MapLoader::from([ModuleSource::new(module, source)]);
        let emit = |diagnostic_source_map| {
            let result = compile(
                module,
                &loader,
                CompilerOptions {
                    source_map: true,
                    diagnostic_source_map,
                    inline_sources: true,
                    ..CompilerOptions::default()
                },
            );
            assert!(!result.has_errors(), "{:?}", result.diagnostics);
            result.output.unwrap().artifacts.remove(module).unwrap()
        };
        let ordinary = emit(false);
        let diagnostic = emit(true);
        assert_eq!(ordinary.javascript, diagnostic.javascript);
        assert_ne!(ordinary.fingerprint, diagnostic.fingerprint);
        let generated = position(
            &diagnostic.javascript,
            diagnostic.javascript.find(token).unwrap(),
        );
        let expected = position(source, source.find(token).unwrap());
        let found = diagnostic
            .source_map
            .as_ref()
            .unwrap()
            .original_positions_at_exact(&diagnostic.javascript, &[generated], 100_000, 16_000_000)
            .unwrap();
        let found = found[0].expect("copied pattern opening has an exact compiler anchor");
        assert_eq!((found.line, found.column_utf16), expected);
        assert_ne!(
            ordinary.source_map.unwrap().mappings,
            diagnostic.source_map.unwrap().mappings
        );
    }
}

#[test]
fn diagnostic_maps_certify_copied_template_interiors_without_changing_javascript() {
    let module = "memory:///template.ts";
    for template in [
        "`prefix:${\n operand}`",
        "`operand:${\r\n /* } */ operand}`",
        "`😀:${ '😀' + operand}`",
        "`escaped \\${operand}: ${\n operand}`",
        "`two:${operand}:${\n operand}`",
        "`quoted:${ '}' + operand}`",
    ] {
        let source = format!("const operand: any=null;const result: any={template};");
        let loader = MapLoader::from([ModuleSource::new(module, &source)]);
        let emit = |diagnostic_source_map| {
            let result = compile(
                module,
                &loader,
                CompilerOptions {
                    source_map: true,
                    diagnostic_source_map,
                    inline_sources: true,
                    ..CompilerOptions::default()
                },
            );
            assert!(!result.has_errors(), "{source:?}: {:?}", result.diagnostics);
            result.output.unwrap().artifacts.remove(module).unwrap()
        };
        let ordinary = emit(false);
        let diagnostic = emit(true);
        assert_eq!(ordinary.javascript, diagnostic.javascript);
        let generated = position(
            &diagnostic.javascript,
            diagnostic.javascript.rfind("operand").unwrap(),
        );
        let expected = position(&source, source.rfind("operand").unwrap());
        let found = diagnostic
            .source_map
            .as_ref()
            .unwrap()
            .original_positions_at_exact(&diagnostic.javascript, &[generated], 100_000, 16_000_000)
            .unwrap()[0]
            .unwrap_or_else(|| panic!("missing template operand: {source:?}"));
        assert_eq!((found.line, found.column_utf16), expected, "{source:?}");
    }
}

#[test]
fn diagnostic_template_interiors_obey_the_existing_segment_limit() {
    let module = "memory:///bounded-template.ts";
    let source = format!("const value: string=`{}${{1}}`;", "x".repeat(128));
    let emit = |diagnostic_source_map| {
        let mut options = CompilerOptions {
            source_map: true,
            diagnostic_source_map,
            ..CompilerOptions::default()
        };
        options.limits.max_source_map_segments = 32;
        compile(
            module,
            &MapLoader::from([ModuleSource::new(module, &source)]),
            options,
        )
    };
    assert!(!emit(false).has_errors());
    let bounded = emit(true);
    assert!(
        bounded.has_errors(),
        "dense copied positions must obey the segment cap"
    );
    assert!(
        bounded.output.is_none(),
        "an over-budget map must not be published"
    );
}

#[test]
fn diagnostic_token_maps_preserve_generated_helper_gaps() {
    let module = "memory:///main.ts";
    let source = include_str!("fixtures/k11_source_maps/decorated.ts");
    let result = compile(
        module,
        &MapLoader::from([ModuleSource::new(module, source)]),
        CompilerOptions {
            source_map: true,
            diagnostic_source_map: true,
            inline_sources: true,
            ..CompilerOptions::default()
        },
    );
    assert!(!result.has_errors(), "{:?}", result.diagnostics);
    let output = result.output.unwrap();
    let artifact = &output.artifacts[module];
    let queries = ["var __bluetsEsDecorate", "let _instanceExtraInitializers"].map(|text| {
        position(
            &artifact.javascript,
            artifact.javascript.find(text).unwrap(),
        )
    });
    let found = artifact
        .source_map
        .as_ref()
        .unwrap()
        .original_positions_at_exact(&artifact.javascript, &queries, 100_000, 16_000_000)
        .unwrap();
    assert_eq!(found, vec![None, None]);
}

#[test]
fn es5_class_method_maps_remain_valid_after_object_spread_helper_insertion() {
    use blueice_bluets::RuntimePolicy;
    let id = "memory:///es5-class-map.ts";
    for operation in ["return 0;", "throw 'authored';"] {
        let source=format!("declare const ProfileProxy: any;class Handler {{ownKeys(): any {{\n  const face: string='😀';  {operation}\n}}}}const input: {{value: number}}=new ProfileProxy({{value:1}},new Handler());const result: any={{...input}};");
        let compilation = compile(
            id,
            &MapLoader::from([ModuleSource::new(id, &source)]),
            CompilerOptions {
                target: EcmaTarget::Es5,
                runtime_policy: RuntimePolicy::Checked,
                source_map: true,
                diagnostic_source_map: true,
                inline_sources: true,
                ..CompilerOptions::default()
            },
        );
        assert!(!compilation.has_errors(), "{:?}", compilation.diagnostics);
        let artifact = compilation.output.unwrap().artifacts.remove(id).unwrap();
        let map = artifact.source_map.unwrap();
        let found =
            map.original_positions_at_exact(&artifact.javascript, &[(0, 0)], 100_000, 16_000_000);
        assert!(found.is_ok(), "{operation}: {found:?}");
        if operation.starts_with("throw") {
            let generated = position(
                &artifact.javascript,
                artifact.javascript.find(operation).unwrap(),
            );
            let expected = position(&source, source.find(operation).unwrap());
            let found = map
                .original_positions_at_exact(
                    &artifact.javascript,
                    &[generated],
                    100_000,
                    16_000_000,
                )
                .unwrap()[0]
                .expect("original method throw");
            assert_eq!((found.line, found.column_utf16), expected);
        }
    }
}

#[test]
fn system_class_assignments_keep_the_original_class_end() {
    let id = "memory:///system-class.ts";
    let source = "export class Item {}";
    let compilation = compile(
        id,
        &MapLoader::from([ModuleSource::new(id, source)]),
        CompilerOptions {
            module_kind: ModuleKind::System,
            source_map: true,
            ..CompilerOptions::default()
        },
    );
    assert!(!compilation.has_errors(), "{:?}", compilation.diagnostics);
    let artifact = compilation.output.unwrap().artifacts.remove(id).unwrap();
    let javascript = &artifact.javascript;
    let start = javascript.find("Item = class Item").unwrap();
    let assignment = &javascript[start..];
    let end = start + assignment.find("};").unwrap() + 2;
    assert!(!javascript[end..].starts_with(';'), "{assignment}");
    let locations = artifact
        .source_map
        .unwrap()
        .original_positions_at_exact(
            javascript,
            &[position(javascript, end)],
            100_000,
            16_000_000,
        )
        .unwrap();
    let original = locations[0].expect("the end of the authored class");
    assert_eq!((original.line, original.column_utf16), (0, source.len()));
}

#[test]
fn exported_class_publication_stays_unmapped_through_module_wrappers() {
    let id = "memory:///exported-class-map.ts";
    let source = "export class Handler {fail(): void {\n const face: string='😀';throw 'authored';\n}}const result: number=1;";
    for module_kind in [ModuleKind::CommonJs, ModuleKind::System] {
        let compilation = compile(
            id,
            &MapLoader::from([ModuleSource::new(id, source)]),
            CompilerOptions {
                module_kind,
                source_map: true,
                diagnostic_source_map: true,
                inline_sources: true,
                ..CompilerOptions::default()
            },
        );
        assert!(!compilation.has_errors(), "{:?}", compilation.diagnostics);
        let artifact = compilation.output.unwrap().artifacts.remove(id).unwrap();
        let map = artifact.source_map.as_ref().unwrap();
        let queries = ["exports.Handler = Handler", "throw 'authored'"].map(|token| {
            position(
                &artifact.javascript,
                artifact.javascript.find(token).unwrap(),
            )
        });
        let positions = map
            .original_positions_at_exact(&artifact.javascript, &queries, 100_000, 16_000_000)
            .unwrap();
        assert_eq!(
            positions[0], None,
            "generated class export in {module_kind:?}"
        );
        let original = positions[1].expect("authored class body");
        assert_eq!(
            (original.line, original.column_utf16),
            position(source, source.find("throw").unwrap())
        );
    }
}

#[test]
fn es5_class_relocations_keep_authored_bodies_parameters_and_keys() {
    let id = "memory:///es5-class-relocations.ts";
    for (class, retained) in [
        ("class Handler {constructor(value: number) {\n const face: string='😀';throw 'constructor';\n}}new Handler(1);", "throw 'constructor';"),
        ("class Base {}class Handler extends Base {constructor(value: number) {super();\n const face: string='😀';throw 'derived';\n}}new Handler(1);", "throw 'derived';"),
        ("class Base {method(): number {return 1;}}class Handler extends Base {method(): number {super.method();\n const face: string='😀';throw 'method';\n}}new Handler().method();", "throw 'method';"),
        ("class Base {method(): number {return 1;}}class Handler extends Base {method(): number {super['method']();\n const face: string='😀';throw 'computed-super';\n}}new Handler().method();", "throw 'computed-super';"),
        ("function key(): string {return 'method';}class Handler {[key()](): any {return 0;}}", "key()"),
        ("class Handler {get value(): number {\n const face: string='😀';throw 'accessor';\n}}new Handler().value;", "throw 'accessor';"),
    ] {
        for newline in ["\n", "\r\n"] {
            let source = format!("{class}const input: {{value: number}}={{value:1}};const result: any={{...input}};").replace('\n', newline);
            let emit = |diagnostic_source_map| compile(id,&MapLoader::from([ModuleSource::new(id,&source)]),CompilerOptions {
                target: EcmaTarget::Es5, source_map: true, diagnostic_source_map,
                inline_sources: true, ..CompilerOptions::default()
            });
            let diagnostic = emit(true);
            assert!(!diagnostic.has_errors(),"{source}: {:?}",diagnostic.diagnostics);
            let artifact = diagnostic.output.unwrap().artifacts.remove(id).unwrap();
            let ordinary = emit(false);
            assert!(!ordinary.has_errors(),"{:?}",ordinary.diagnostics);
            assert_eq!(artifact.javascript,ordinary.output.unwrap().artifacts[id].javascript);
            let map = artifact.source_map.as_ref().unwrap();
            let generated = position(&artifact.javascript,artifact.javascript.rfind(retained).unwrap());
            let expected = position(&source,source.rfind(retained).unwrap());
            let original = map.original_positions_at_exact(&artifact.javascript,&[generated],100_000,16_000_000).unwrap()[0].expect("retained class source");
            assert_eq!((original.line,original.column_utf16),expected,"{source}");
            if let Some(offset) = artifact.javascript.find("Object.defineProperty") {
                assert_eq!(map.original_positions_at_exact(&artifact.javascript,&[position(&artifact.javascript,offset)],100_000,16_000_000).unwrap(),vec![None]);
            }
            if source.contains("constructor(value") {
                let offset = artifact.javascript.find("function Handler(value").unwrap()+"function Handler(".len();
                let original = map.original_positions_at_exact(&artifact.javascript,&[position(&artifact.javascript,offset)],100_000,16_000_000).unwrap()[0].expect("retained parameter");
                assert_eq!((original.line,original.column_utf16),position(&source,source.find("value: number").unwrap()));
            }
        }
    }
}
