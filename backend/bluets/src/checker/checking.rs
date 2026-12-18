// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Dependency-ordered and incremental publication of checked module surfaces.

use super::*;

/// Rechecks the requested modules while retaining checker output for modules
/// that the incremental project graph proved unaffected. The caller must only
/// supply a previous project checked under the same compiler policy and must
/// include every reverse dependency of a changed module in `rechecked`.
pub(crate) fn check_incremental(
    project: &Project,
    policy: module::CheckerPolicy,
    previous: Option<&CheckedProject>,
    rechecked: &BTreeSet<String>,
    max_type_expansions: usize,
) -> (CheckedProject, Vec<Diagnostic>) {
    let mut diagnostics =
        project::declaration_module_diagnostics(project, &policy, max_type_expansions);
    let mut exports = ProjectExports {
        values: BTreeMap::new(),
        types: project::exported_types(project),
        classes: project::exported_classes(project, max_type_expansions),
        enums: project::exported_enums(project),
        exported_names: reexports::exported_names(project),
    };
    let origins = reexports::origins(project);
    exports.types = reexports::forward(&origins, &exports.types);
    exports.classes = reexports::forward(&origins, &exports.classes);
    exports.enums = reexports::forward(&origins, &exports.enums);
    let static_values = ambient::seed_module_types(
        project,
        &mut exports,
        &mut diagnostics,
        policy.enforce_types,
        max_type_expansions,
    );
    ambient::merge_module_types(
        project,
        &mut exports,
        &mut diagnostics,
        policy.enforce_types,
        max_type_expansions,
    );
    project::forward_type_exports(project, &mut exports.types);
    exports.types = reexports::forward(&origins, &exports.types);
    let (mut ambient, mut ambient_diagnostics) =
        ambient_declarations(project, &exports, policy.enforce_types, max_type_expansions);
    if policy.library_target.is_none() {
        for name in [
            "Array",
            "Boolean",
            "Function",
            "IArguments",
            "Number",
            "Object",
            "RegExp",
            "String",
        ] {
            let declared_here = project.modules.get(&project.entry).is_some_and(|module| {
                !project.is_external_module(module)
                    && module
                        .declarations
                        .iter()
                        .any(|declaration| match declaration {
                            Declaration::Interface(interface) => interface.name == name,
                            Declaration::TypeAlias(alias) => alias.name == name,
                            Declaration::Class(class) => class.name == name,
                            _ => false,
                        })
            });
            if !ambient.types.contains_key(name) && !declared_here {
                diagnostics.push(
                    Diagnostic::error(
                        DiagnosticCode::UnknownType,
                        SourceSpan::new(&project.entry, 0, 0),
                        format!("cannot find global type `{name}`"),
                    )
                    .with_typescript(2318, vec![name.to_string()]),
                );
            }
        }
    }
    diagnostics.append(&mut ambient_diagnostics);
    let empty_namespaces = BTreeMap::new();
    exports.values = project
        .modules
        .iter()
        .map(|(id, module)| {
            let mut checker = module::ModuleChecker::new(
                project,
                module,
                &exports,
                Some(&ambient),
                &empty_namespaces,
                policy.clone(),
                max_type_expansions,
            );
            {
                let _timer = crate::performance::timer(crate::performance::Stage::Bind);
                checker.bind();
            }
            (id.clone(), checker.exported_values(true))
        })
        .collect();
    ambient::seed_module_values(&mut exports, &ambient, static_values);
    exports.values = reexports::forward(&origins, &exports.values);
    reexports::forward_type_values(project, &mut exports.values);
    ambient::resolve_value_queries(
        project,
        &exports,
        &mut ambient,
        &mut diagnostics,
        &policy,
        max_type_expansions,
    );
    let value_query_types = ambient
        .private_types
        .iter()
        .filter(|(name, _)| name.contains("\0typeof "))
        .map(|(name, definition)| (name.clone(), definition.value.clone()))
        .collect::<BTreeMap<_, _>>();
    let mut checked_modules: BTreeMap<String, CheckedModule> = BTreeMap::new();
    // What each checked module exports as a namespace, for the modules that
    // import it; modules are checked after the modules they import.
    let mut namespace_exports: NamespaceExports = BTreeMap::new();

    for module_id in dependency_order(project) {
        let module = &project.modules[&module_id];
        let module_id = &module_id;
        if !rechecked.contains(module_id) {
            if let Some(previous) = previous.and_then(|previous| previous.modules.get(module_id)) {
                namespace_exports.insert(module_id.clone(), previous.namespace_exports.clone());
                namespace_exports = reexports::forward(&origins, &namespace_exports);
                exports
                    .values
                    .insert(module_id.clone(), previous.value_exports.clone());
                exports.values = reexports::forward(&origins, &exports.values);
                reexports::forward_type_values(project, &mut exports.values);
                checked_modules.insert(module_id.clone(), previous.clone());
                continue;
            }
        }
        let mut checker = module::ModuleChecker::new(
            project,
            module,
            &exports,
            Some(&ambient),
            &namespace_exports,
            policy.clone(),
            max_type_expansions,
        );
        {
            let _timer = crate::performance::timer(crate::performance::Stage::Bind);
            checker.bind();
        }
        if checker.enforce_types {
            checker.check_names();
            checker.check_types();
            checker.dedupe_name_diagnostics();
        } else if module.id.ends_with(".js") && policy.check_javascript == Some(false) {
            // Unchecked JavaScript still publishes inferred declaration surfaces.
            checker.check_types();
        }
        let exported_namespaces = checker.exported_namespaces();
        let value_exports = checker.exported_values(false);
        let fresh_variables = checker.inferred_fresh_variables();
        let inferred_returns = checker.inferred_return_types();
        let inferred_parameters = checker.inferred_parameter_types();
        let inferred_fields = checker.inferred_field_types();
        let class_expression_surfaces = checker.class_expression_surfaces();
        let global_overload_implementations = if project.is_external_module(module) {
            BTreeSet::new()
        } else {
            module
                .declarations
                .iter()
                .filter_map(|declaration| {
                    let Declaration::Function(function) = declaration else {
                        return None;
                    };
                    (!function.overload
                        && !function.declared
                        && ambient
                            .function_groups
                            .get(&function.name)
                            .is_some_and(|group| group.has_overloads))
                    .then_some(function.span.start)
                })
                .collect()
        };
        diagnostics.extend(checker.diagnostics);
        let mut symbols = checker.symbols;
        for symbol in &mut symbols {
            symbol.value_type = symbol.value_type.as_ref().map(Type::semantic_clone);
        }
        namespace_exports.insert(module_id.clone(), exported_namespaces.clone());
        namespace_exports = reexports::forward(&origins, &namespace_exports);
        exports
            .values
            .insert(module_id.clone(), value_exports.clone());
        exports.values = reexports::forward(&origins, &exports.values);
        reexports::forward_type_values(project, &mut exports.values);
        checked_modules.insert(
            module_id.clone(),
            CheckedModule {
                checking: policy
                    .checking
                    .unwrap_or_else(crate::CheckingOptions::legacy),
                module: module.clone(),
                symbols,
                inferred_returns,
                inferred_parameters,
                inferred_fields,
                fresh_variables,
                class_expression_surfaces,
                global_overload_implementations,
                namespace_exports: exported_namespaces,
                value_exports,
                value_query_types: value_query_types.clone(),
            },
        );
    }
    (
        CheckedProject {
            modules: checked_modules,
        },
        diagnostics,
    )
}

/// The modules of a project with every module after the ones it imports (a
/// cycle is broken where it is first entered).
pub(super) fn dependency_order(project: &Project) -> Vec<String> {
    fn visit(project: &Project, id: &str, seen: &mut BTreeSet<String>, order: &mut Vec<String>) {
        if !project.modules.contains_key(id) || !seen.insert(id.to_string()) {
            return;
        }
        for (from, resolved) in project.resolution_edges() {
            if from == id {
                visit(project, resolved, seen, order);
            }
        }
        order.push(id.to_string());
    }
    let mut order = Vec::new();
    let mut seen = BTreeSet::new();
    for id in project.program_roots.iter().chain(project.modules.keys()) {
        visit(project, id, &mut seen, &mut order);
    }
    order
}
