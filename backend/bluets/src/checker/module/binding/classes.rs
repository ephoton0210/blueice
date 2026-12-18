// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Bounded class constructor and method checks before runtime admission.

use super::functions::hoist_local_functions;
use super::*;
use crate::parser::{ClassConstructor, ClassDeclaration, ClassMemberKind, ClassMethod, Visibility};

mod accessors;
mod aliases;
mod bodies;
mod computed_keys;
mod constructors;
mod expressions;
mod types;

pub(in crate::checker::module) use types::class_constructor_side_type;
pub(in crate::checker::module) use types::class_is_fully_structured;
use types::*;
mod fields;
mod generics;
mod heritage;
mod merging;
pub(in crate::checker) use heritage::{heritage_substitutions, specialize_constructor};
pub(in crate::checker) use merging::class_with_interface_heritage;
mod implements;
mod indices;
mod modifiers;
mod parameters;
pub(super) use parameters::class_body_this_type;
use parameters::*;
pub(in crate::checker) use parameters::{class_definition_parameters, formal_class_type};
mod overrides;
mod super_calls;
mod visibility;

fn specialize_class_rest_annotation(
    annotation: &Type,
    types: &BTreeMap<String, TypeDefinition>,
    budget: &mut TypeExpansionBudget,
) -> Result<Type, TupleSpreadError> {
    let named = matches!(annotation, Type::Named { .. });
    let mut resolved = annotation.clone();
    let mut visited = HashSet::new();
    while matches!(resolved, Type::Named { .. }) {
        resolved = instantiate_named(&resolved, types, &mut visited, budget, "class rest").ok_or(
            if budget.exhausted {
                TupleSpreadError::Exhausted
            } else {
                TupleSpreadError::Unresolved
            },
        )?;
    }
    match resolved {
        Type::Tuple(elements)
            if named
                || elements.iter().any(|element| {
                    element.rest && !matches!(element.annotation, Type::Array(_))
                }) =>
        {
            Ok(Type::Tuple(expand_concrete_tuple_spreads(
                &elements,
                types,
                &mut HashSet::new(),
                budget,
            )?))
        }
        Type::Tuple(_) | Type::Array(_) => Ok(resolved),
        _ => Err(TupleSpreadError::Unsupported),
    }
}

impl ModuleChecker<'_> {
    pub(in crate::checker::module) fn check_type_only_class_value_uses(
        &mut self,
        tokens: &[Token],
        scope: &BTreeMap<String, Type>,
        span: &SourceSpan,
    ) {
        let mut inspected = 0usize;
        for (index, token) in tokens.iter().enumerate() {
            if token.kind != TokenKind::Identifier
                || !self.type_only_classes.contains(&token.text)
                || scope.contains_key(&token.text)
            {
                continue;
            }
            let previous = index.checked_sub(1).and_then(|index| tokens.get(index));
            let next = tokens.get(index + 1);
            let runtime_use = tokens.len() == 1
                || previous.is_some_and(|previous| previous.is("new"))
                || next.is_some_and(|next| next.is("(") || next.is("."))
                || previous.is_some_and(|previous| {
                    matches!(
                        previous.text.as_str(),
                        "(" | "[" | "{" | "," | "=" | "return" | "throw"
                    )
                }) && !next.is_some_and(|next| next.is(">") || next.is(":"));
            if !runtime_use {
                continue;
            }
            inspected += 1;
            if inspected > self.max_type_expansions {
                self.type_error(
                    span,
                    format!(
                        "type-only class value scan exceeds the {} generic-expansion limit",
                        self.max_type_expansions
                    ),
                    DiagnosticCode::ResourceLimit,
                );
                return;
            }
            let imported_type = self.module.declarations.iter().any(|declaration| {
                matches!(declaration, Declaration::Import(import) if import.bindings.iter().any(|binding| binding.local == token.text && (import.type_only || binding.type_only)))
            });
            let location = SourceSpan::new(&span.module, token.start, token.end);
            let message = format!("type-only class {} cannot be used as a value", token.text);
            if imported_type {
                self.diagnostics.push(
                    Diagnostic::error(DiagnosticCode::UnknownName, location, message)
                        .with_typescript(1361, vec![token.text.clone()]),
                );
            } else {
                self.type_error(&location, message, DiagnosticCode::UnknownName);
            }
        }
    }

    pub(super) fn bind_imported_class(
        &mut self,
        local_name: &str,
        class: &ExportedClass,
        span: &SourceSpan,
    ) {
        if self.types.contains_key(local_name) || self.values.contains_key(local_name) {
            self.duplicate(local_name, span.clone());
            return;
        }
        self.types.insert(
            local_name.to_string(),
            TypeDefinition {
                kind: TypeDefinitionKind::Class,
                parameters: class.type_parameters.clone(),
                value: specialize_imported_class_type(
                    &class.instance_type,
                    &class.source_name,
                    local_name,
                ),
            },
        );
        self.insert_value(
            local_name,
            specialize_imported_class_type(&class.constructor_type, &class.source_name, local_name),
            span.clone(),
            SymbolKind::Import,
            false,
        );
        let signatures = class
            .constructor_binding
            .signatures
            .iter()
            .map(|signature| {
                let mut signature = signature.clone();
                for parameter in &mut signature.parameters {
                    parameter.annotation = parameter.annotation.as_ref().map(|annotation| {
                        specialize_imported_class_type(annotation, &class.source_name, local_name)
                    });
                }
                signature.return_type = specialize_imported_class_type(
                    &signature.return_type,
                    &class.source_name,
                    local_name,
                );
                signature
            })
            .collect();
        self.class_constructors.insert(
            local_name.to_string(),
            ClassConstructorBinding {
                modifiers: class.constructor_binding.modifiers.clone(),
                signatures,
                inherited: class.constructor_binding.inherited,
                visibility: class.constructor_binding.visibility,
            },
        );
    }

    pub(in crate::checker::module) fn is_bound_class_constructor_value(
        &self,
        name: &str,
        scope: &BTreeMap<String, Type>,
    ) -> bool {
        self.class_constructors.contains_key(name)
            && self
                .types
                .get(name)
                .is_some_and(|definition| definition.kind == TypeDefinitionKind::Class)
            && scope
                .get(name)
                .is_some_and(|value| self.values.get(name) == Some(value))
    }

    pub(in crate::checker::module) fn is_bound_class_instance_type(&self, value: &Type) -> bool {
        matches!(value, Type::Named { name, .. } if self.types.get(name).is_some_and(|definition| definition.kind == TypeDefinitionKind::Class))
    }

    pub(in crate::checker::module) fn is_bound_class_static_this(
        &self,
        receiver: &Token,
        scope: &BTreeMap<String, Type>,
    ) -> bool {
        receiver.is("this")
            && matches!(
                scope.get("this").map(Type::object_type),
                Some(Type::Record(_) | Type::CallableRecord { .. })
            )
    }

    pub(super) fn bind_class(&mut self, class: &ClassDeclaration) {
        if self.target < crate::EcmaTarget::Es2015 {
            for key in class
                .members
                .iter()
                .filter(|member| !self.experimental_decorators || member.decorators.is_empty())
                .filter_map(|member| member.key.first())
                .filter(|key| key.kind == TokenKind::Identifier && key.text.starts_with('#'))
            {
                self.diagnostics.push(Diagnostic::error(
                    DiagnosticCode::UnsupportedSyntax,
                    key.span(&self.module.id),
                    "Private identifiers are only available when targeting ECMAScript 2015 and higher.",
                ).with_typescript(18028, Vec::new()));
            }
        }
        if self.target < crate::EcmaTarget::Es2015 {
            for member in &class.members {
                if member
                    .field
                    .as_ref()
                    .is_some_and(|field| field.accessor && !field.name.starts_with('#'))
                {
                    if let Some(key) = member.key.first() {
                        self.diagnostics.push(Diagnostic::error(
                            DiagnosticCode::UnsupportedSyntax,
                            key.span(&self.module.id),
                            "Properties with the 'accessor' modifier are only available when targeting ECMAScript 2015 and higher.",
                        ).with_typescript(18045, Vec::new()));
                    }
                }
            }
        }
        self.check_es5_super_properties(class);
        if class.default_export
            && class.anonymous
            && self.target == crate::EcmaTarget::Es2020
            && class.members.iter().any(|member| {
                member
                    .name
                    .as_ref()
                    .is_some_and(|name| name.starts_with('#'))
            })
        {
            self.diagnostics.push(Diagnostic::error(
                DiagnosticCode::UnsupportedSyntax,
                class.span.clone(),
                "an anonymous default class with private names on ES2020 is not supported: the pinned TypeScript 5.9.3 output fails at runtime; use a named default class or ES2022",
            ));
            return;
        }
        let existing_type = self
            .types
            .get(&class.name)
            .map(|definition| definition.kind);
        if self.values.contains_key(&class.name)
            || matches!(
                existing_type,
                Some(TypeDefinitionKind::Alias | TypeDefinitionKind::Class)
            )
        {
            self.duplicate(&class.name, class.name_span.clone());
            return;
        }

        // TypeScript permits an interface with the same name as a class.
        // Retain the prior interface surface until declaration merging is
        // checked later.
        if existing_type.is_none() {
            self.types.insert(
                class.name.clone(),
                TypeDefinition {
                    kind: TypeDefinitionKind::Class,
                    parameters: class_definition_parameters(class),
                    value: class_instance_type(class),
                },
            );
        }
        self.values
            .insert(class.name.clone(), class_constructor_side_type(class));
        self.class_constructors.insert(
            class.name.clone(),
            ClassConstructorBinding {
                modifiers: ClassModifierSurface::declared(class),
                signatures: class_constructor_signatures(class),
                inherited: class.extends_name.is_some() && !class_declares_constructor(class),
                visibility: class_constructor_visibility(class),
            },
        );
    }

    pub(super) fn validate_class_heritage_name(&mut self, class: &ClassDeclaration) {
        let (Some(base_name), Some(span)) = (&class.extends_name, &class.extends_span) else {
            return;
        };
        // Cycle diagnostics are checked separately, including the direct
        // self-reference. Do not report it as an unknown or forward base.
        if base_name == &class.name {
            return;
        }
        if self.class_constructors.contains_key(base_name) {
            let declared_later = self.module.declarations.iter().any(|declaration| {
                matches!(declaration, Declaration::Class(base)
                    if &base.name == base_name && base.name_span.start > class.name_span.start)
            });
            if declared_later {
                self.type_error(
                    span,
                    format!("TS2449: class {base_name} is used before its declaration"),
                    DiagnosticCode::UsedBeforeDeclaration,
                );
            }
            return;
        }
        match self.values.get(base_name) {
            None => {
                let message = format!("unknown class heritage name {base_name}");
                if let Some((namespace, member)) = base_name
                    .rsplit_once('.')
                    .filter(|(namespace, _)| self.values.contains_key(*namespace))
                {
                    self.typescript_type_error(
                        span,
                        message,
                        DiagnosticCode::UnknownName,
                        2339,
                        vec![member.into(), format!("typeof {namespace}")],
                    );
                } else {
                    self.typescript_type_error(
                        span,
                        message,
                        DiagnosticCode::UnknownName,
                        2304,
                        vec![base_name.clone()],
                    );
                }
            }
            Some(Type::Any | Type::Unknown) => {}
            Some(_) if self.functions.contains_key(base_name) => {}
            Some(value) => self.typescript_type_error(
                span,
                format!("class heritage {base_name} is not a constructor"),
                DiagnosticCode::TypeMismatch,
                2507,
                vec![crate::diagnostic::type_text::render_in(value, self.project)],
            ),
        }
    }

    pub(super) fn validate_class_heritage_cycles(&mut self) {
        let classes = self
            .module
            .declarations
            .iter()
            .filter_map(|declaration| match declaration {
                Declaration::Class(class) => Some((class.name.as_str(), class)),
                _ => None,
            })
            .collect::<BTreeMap<_, _>>();
        let mut failures = Vec::new();
        for class in classes.values() {
            let mut current = *class;
            let mut visited = BTreeSet::new();
            let mut edges = 0usize;
            while let Some(base_name) = current.extends_name.as_deref() {
                if edges >= self.max_type_expansions {
                    failures.push((
                        class.name_span.clone(),
                        DiagnosticCode::ResourceLimit,
                        format!(
                            "class heritage scan exceeds the {} generic-expansion limit",
                            self.max_type_expansions
                        ),
                    ));
                    break;
                }
                edges += 1;
                if base_name == class.name {
                    failures.push((
                        class.name_span.clone(),
                        DiagnosticCode::TypeMismatch,
                        format!("class {} has a cyclic base expression", class.name),
                    ));
                    break;
                }
                if !visited.insert(base_name) {
                    break;
                }
                let Some(base) = classes.get(base_name) else {
                    break;
                };
                current = base;
            }
        }
        for (span, code, message) in failures {
            self.type_error(&span, message, code);
        }
    }

    pub(super) fn validate_class_constructor_group(&mut self, class: &ClassDeclaration) {
        if crate::compiler::is_declaration_module(&self.module.id) {
            return;
        }
        let constructors = class
            .members
            .iter()
            .enumerate()
            .filter_map(|(index, member)| member.constructor.as_ref().map(|value| (index, value)))
            .collect::<Vec<_>>();
        let implementations = constructors
            .iter()
            .filter(|(_, constructor)| constructor.body.is_some())
            .collect::<Vec<_>>();

        for (_, constructor) in &constructors {
            self.validate_class_parameters(
                &constructor.parameters,
                constructor.body.is_some(),
                "constructor",
            );
        }

        if implementations.len() > 1 {
            for (_, constructor) in implementations {
                self.type_error(
                    &constructor.span,
                    "multiple constructor implementations are not allowed".to_string(),
                    DiagnosticCode::DuplicateDeclaration,
                );
            }
            return;
        }

        let Some(&(implementation_index, implementation)) = implementations.first() else {
            if let Some((_, signature)) = constructors.last() {
                self.type_error(
                    &signature.span,
                    "constructor implementation is missing".to_string(),
                    DiagnosticCode::TypeMismatch,
                );
            }
            return;
        };

        for &(signature_index, signature) in &constructors {
            if signature.body.is_some() {
                continue;
            }
            if signature_index >= *implementation_index
                || class.members[signature_index + 1..*implementation_index]
                    .iter()
                    .any(|member| member.constructor.is_none())
            {
                self.type_error(
                    &signature.span,
                    "constructor overload requires an immediately following implementation"
                        .to_string(),
                    DiagnosticCode::TypeMismatch,
                );
                continue;
            }
            if signature
                .parameters
                .iter()
                .any(|parameter| parameter.default.is_some())
            {
                continue;
            }
            match class_constructor_overload_is_compatible(
                signature,
                implementation,
                &self.types,
                self.max_type_expansions,
            ) {
                Ok(true) => {}
                Ok(false) => self.type_error(
                    &signature.span,
                    "constructor overload is incompatible with its implementation".to_string(),
                    DiagnosticCode::TypeMismatch,
                ),
                Err(()) => self.type_error(
                    &signature.span,
                    format!(
                        "constructor overload compatibility exceeds the {} generic-expansion limit",
                        self.max_type_expansions
                    ),
                    DiagnosticCode::ResourceLimit,
                ),
            }
        }
    }

    fn validate_class_parameters(&mut self, parameters: &[Parameter], has_body: bool, kind: &str) {
        let mut scope = self.values.clone();
        for (index, parameter) in parameters.iter().enumerate() {
            if parameter.rest && index + 1 != parameters.len() {
                self.type_error(
                    &parameter.span,
                    "a rest parameter must be last".to_string(),
                    DiagnosticCode::TypeMismatch,
                );
            }
            if parameter.rest && parameter.optional {
                self.typescript_type_error(
                    &parameter.span,
                    "a rest parameter cannot be optional or have a default initializer".to_string(),
                    DiagnosticCode::TypeMismatch,
                    if parameter.default.is_some() {
                        1048
                    } else {
                        2370
                    },
                    Vec::new(),
                );
            }
            if parameter.rest
                && parameter.annotation.as_ref().is_some_and(|annotation| {
                    !matches!(
                        annotation,
                        Type::Array(_) | Type::Tuple(_) | Type::Named { .. }
                    )
                })
            {
                self.type_error(
                    &parameter.span,
                    "a rest parameter requires an array or tuple annotation".to_string(),
                    DiagnosticCode::TypeMismatch,
                );
            }
            if parameter.rest {
                if let Some(annotation @ (Type::Tuple(_) | Type::Named { .. })) =
                    parameter.annotation.as_ref()
                {
                    let mut budget = TypeExpansionBudget::new(self.max_type_expansions);
                    if let Err(error) =
                        specialize_class_rest_annotation(annotation, &self.types, &mut budget)
                    {
                        let code = if error == TupleSpreadError::Exhausted {
                            DiagnosticCode::ResourceLimit
                        } else {
                            DiagnosticCode::UnsupportedSyntax
                        };
                        self.type_error(
                            &parameter.span,
                            "class tuple rest annotation cannot be specialized within the type budget"
                                .to_string(),
                            code,
                        );
                    }
                }
            }
            if let Some(annotation) = &parameter.annotation {
                self.check_type(annotation, &parameter.span);
            }
            if let Some(default) = &parameter.default {
                if !has_body {
                    self.type_error(
                        &parameter.span,
                        format!("a {kind} overload signature cannot have a default initializer"),
                        DiagnosticCode::TypeMismatch,
                    );
                } else {
                    self.check_direct_runtime_expression(default, &scope, &parameter.span);
                    let actual = self.infer_expression(default, &scope);
                    let expected = parameter.annotation.clone().unwrap_or(Type::Unknown);
                    if !self.is_assignable_bounded(&actual, &expected, &parameter.span) {
                        self.type_error(
                            &parameter.span,
                            format!(
                                "default initializer has type `{}`, which is not assignable to parameter `{}` of type `{}`",
                                type_label(&actual),
                                parameter.name,
                                type_label(&expected)
                            ),
                            DiagnosticCode::TypeMismatch,
                        );
                    }
                }
            }
            scope.insert(
                parameter.name.clone(),
                parameter.annotation.clone().unwrap_or(Type::Unknown),
            );
        }
    }

    pub(super) fn validate_class_method_groups(&mut self, class: &ClassDeclaration) {
        if crate::compiler::is_declaration_module(&self.module.id) {
            return;
        }
        let mut implementations: BTreeMap<(bool, &str), usize> = BTreeMap::new();
        for group in &class.method_groups {
            if group.implementation_member_index.is_some() {
                *implementations
                    .entry((group.is_static, &group.name))
                    .or_default() += 1;
            }
        }

        for group in &class.method_groups {
            if implementations
                .get(&(group.is_static, group.name.as_str()))
                .copied()
                .unwrap_or(0)
                > 1
            {
                for index in group
                    .signature_member_indices
                    .iter()
                    .copied()
                    .chain(group.implementation_member_index)
                {
                    self.type_error(
                        &class.members[index].span,
                        format!("duplicate implementation of class method `{}`", group.name),
                        DiagnosticCode::DuplicateDeclaration,
                    );
                }
                continue;
            }

            let Some(implementation_index) = group.implementation_member_index else {
                if group
                    .signature_member_indices
                    .iter()
                    .all(|&index| class.members[index].abstract_modifier.is_some())
                {
                    continue;
                }
                if let Some(&last_signature) = group.signature_member_indices.last() {
                    self.type_error(
                        &class.members[last_signature].span,
                        format!(
                            "overload signature for class method `{}` requires an immediately following implementation",
                            group.name
                        ),
                        DiagnosticCode::TypeMismatch,
                    );
                }
                continue;
            };
            let implementation = class.members[implementation_index]
                .method
                .as_ref()
                .expect("method group implementation is parsed");
            for &signature_index in &group.signature_member_indices {
                let signature = class.members[signature_index]
                    .method
                    .as_ref()
                    .expect("method group signature is parsed");
                if signature
                    .parameters
                    .iter()
                    .any(|parameter| parameter.default.is_some())
                {
                    continue;
                }
                match class_method_overload_is_compatible(
                    signature,
                    implementation,
                    &self.types,
                    self.max_type_expansions,
                ) {
                    Ok(true) => {}
                    Ok(false) => self.type_error(
                        &signature.span,
                        format!(
                            "overload signature for class method `{}` is incompatible with its implementation",
                            group.name
                        ),
                        DiagnosticCode::TypeMismatch,
                    ),
                    Err(()) => self.type_error(
                        &signature.span,
                        format!(
                            "class method overload compatibility exceeds the {} generic-expansion limit",
                            self.max_type_expansions
                        ),
                        DiagnosticCode::ResourceLimit,
                    ),
                }
            }
        }
    }

    fn check_class_construction(
        &mut self,
        tokens: &[Token],
        scope: &BTreeMap<String, Type>,
        span: &SourceSpan,
    ) {
        let Some(call) = constructor_call_parts(tokens) else {
            return;
        };
        let root = call
            .callee
            .text
            .split('.')
            .next()
            .unwrap_or(&call.callee.text);
        if self.require_declared_global_calls && !scope.contains_key(root) {
            self.type_error(
                span,
                format!("constructor {root} is not declared by this page profile"),
                DiagnosticCode::UnknownName,
            );
            return;
        }
        if call
            .receiver
            .is_some_and(|receiver| scope.get(&receiver.text) != self.values.get(&receiver.text))
        {
            return;
        }
        if self.reject_abstract_construction(tokens, &call.callee.text, scope) {
            return;
        }
        if self.reject_inaccessible_aliased_constructor(tokens, &call.callee.text, scope) {
            return;
        }
        if let Some(signatures) = self.function_value_signatures(&call.callee.text, scope, true) {
            let Some(arguments) = self.call_arguments(call.arguments) else {
                return;
            };
            let explicit = call
                .generic
                .then(|| self.module.generic_call_type_arguments[&call.callee.start].as_slice());
            let Ok(actuals) =
                self.explicit_call_argument_types(&arguments, scope, &signatures, explicit)
            else {
                return;
            };
            match self.select_function_signature(&signatures, &actuals, explicit) {
                Ok(Some(_)) => {}
                Ok(None) => {
                    self.rejected_call_error(
                        span,
                        format!(
                            "no constructor of value {} accepts the supplied argument types",
                            call.callee.text
                        ),
                        &signatures,
                        &actuals,
                        false,
                    );
                    self.present_library_constructor(&call.callee.text, &actuals);
                    let arity_error = self
                        .diagnostics
                        .last()
                        .and_then(|d| d.typescript.as_ref())
                        .is_some_and(|d| d.code == 2554);
                    if arity_error {
                        if let Some(extra) = arguments.get(
                            signatures
                                .iter()
                                .map(|signature| signature.parameters.len())
                                .max()
                                .unwrap_or(0),
                        ) {
                            self.point_last_typescript(extra);
                        } else {
                            self.point_last_typescript(tokens);
                        }
                        if arguments.is_empty() && self.library_values.contains(&call.callee.text) {
                            if let Some(parameter) = signatures
                                .first()
                                .and_then(|signature| signature.parameters.get(actuals.len()))
                            {
                                let key = format!("{}.new.0.{}", call.callee.text, parameter.name);
                                if let Some(related) = crate::diagnostic::related::library_context(
                                    &key,
                                    6210,
                                    vec![parameter.name.clone()],
                                ) {
                                    if let Some(counterpart) = self
                                        .diagnostics
                                        .last_mut()
                                        .and_then(|d| d.typescript.as_mut())
                                    {
                                        counterpart.related_information.push(related);
                                    }
                                }
                            }
                        }
                    } else if let Some(argument) = arguments.first() {
                        self.point_last_typescript(argument);
                    }
                }
                Err(()) => self.type_error(
                    span,
                    "construct signature selection exceeds its expansion limit".into(),
                    DiagnosticCode::ResourceLimit,
                ),
            }
            return;
        }
        if !self.is_bound_class_constructor_value(&call.callee.text, scope) {
            let imported = self
                .symbols
                .iter()
                .any(|symbol| symbol.kind == SymbolKind::Import && symbol.name == call.callee.text);
            let mut value = scope.get(&call.callee.text).cloned();
            let mut budget = TypeExpansionBudget::new(self.max_type_expansions);
            let mut visited = HashSet::new();
            while let Some(expanded) = value.as_ref().and_then(|value| {
                instantiate_named(value, &self.types, &mut visited, &mut budget, "constructor")
            }) {
                value = Some(expanded);
            }
            if budget.exhausted {
                self.type_error(
                    span,
                    "host constructor lookup exceeds the type-expansion limit".into(),
                    DiagnosticCode::ResourceLimit,
                );
                return;
            }
            // A known record without construct signatures cannot become a
            // constructor merely because it came from an ambient declaration
            // or a local alias rather than an import.
            let record_without_constructor = self.require_declared_global_calls
                && value.as_ref().is_some_and(|value| {
                    matches!(
                        value.object_type(),
                        Type::Record(_) | Type::CallableRecord { .. }
                    )
                });
            if (imported || record_without_constructor)
                && scope
                    .get(&call.callee.text)
                    .is_some_and(|value| !matches!(value, Type::Any | Type::Unknown))
            {
                let callable = self.functions.contains_key(&call.callee.text)
                    || matches!(scope.get(&call.callee.text), Some(Type::Function { .. }));
                self.typescript_type_error(
                    &call.callee.span(&span.module),
                    format!(
                        "{} `{}` has no construct signature",
                        if imported { "imported value" } else { "value" },
                        call.callee.text
                    ),
                    DiagnosticCode::TypeMismatch,
                    if callable { 7009 } else { 2351 },
                    Vec::new(),
                );
                if !callable {
                    if let (Some(value), Some(counterpart)) = (
                        scope.get(&call.callee.text),
                        self.diagnostics
                            .last_mut()
                            .and_then(|diagnostic| diagnostic.typescript.as_mut()),
                    ) {
                        let value = match value {
                            Type::Number => "Number".into(),
                            Type::String => "String".into(),
                            Type::Boolean => "Boolean".into(),
                            _ => crate::diagnostic::type_text::render(value),
                        };
                        counterpart
                            .message
                            .push_str(&format!("\n  Type '{value}' has no construct signatures."));
                    }
                }
            }
            return;
        }
        let Some(binding) = self.class_constructors.get(&call.callee.text) else {
            return;
        };
        let call_span = SourceSpan::new(
            span.module.clone(),
            tokens.first().expect("constructor call has new").start,
            tokens
                .last()
                .expect("constructor call has closing paren")
                .end,
        );
        let constructor_visibility = binding.visibility;
        if !self.constructor_is_accessible(&call.callee.text, constructor_visibility) {
            self.type_error(
                &call_span,
                format!(
                    "constructor of class {} is {} and is not accessible here",
                    call.callee.text,
                    constructor_visibility.keyword()
                ),
                DiagnosticCode::TypeMismatch,
            );
        }
        let Some(binding) = self.class_constructors.get(&call.callee.text) else {
            return;
        };
        if binding.inherited {
            // Keep the unresolved base and its refusal. TypeScript diagnoses
            // arguments against the omitted constructor's zero-argument
            // recovery signature; this metadata cannot admit the class.
            let arguments = self
                .call_arguments(call.arguments)
                .expect("constructor call has a balanced argument list");
            if !arguments.is_empty() {
                self.typescript_type_error(
                    &call_span,
                    format!(
                        "no constructor of class {} accepts the supplied argument types",
                        call.callee.text
                    ),
                    DiagnosticCode::TypeMismatch,
                    2554,
                    vec!["0".into(), arguments.len().to_string()],
                );
            }
            return;
        }
        let arguments = self
            .call_arguments(call.arguments)
            .expect("constructor call has a balanced argument list");
        if let Some(alternatives) = self.optional_spread_scopes(&arguments, scope) {
            let before = self.diagnostics.len();
            for alternative in &alternatives {
                self.check_class_construction(tokens, alternative, span);
            }
            self.dedupe_diagnostics_since(before);
            return;
        }
        let signatures = binding.signatures.clone();
        let Ok(actuals) = self.expanded_call_argument_types_for(&arguments, scope, &signatures)
        else {
            self.type_error(
                &call_span,
                "a class constructor spread must have a fixed-length tuple type".to_string(),
                DiagnosticCode::TypeMismatch,
            );
            return;
        };
        let explicit = call
            .generic
            .then(|| {
                self.module
                    .generic_call_type_arguments
                    .get(&call.callee.start)
                    .map(Vec::as_slice)
            })
            .flatten();
        if let Some(arguments) = explicit {
            if let Some(signature) = signatures.first() {
                if self
                    .check_explicit_function_type_arguments(
                        signature,
                        arguments,
                        &call_span,
                        call.callee.start,
                    )
                    .is_none()
                {
                    return;
                }
            }
        }
        let presented = explicit.and_then(|arguments| {
            let signature = signatures.first()?;
            let completed = complete_type_arguments(&signature.type_parameters, arguments)?;
            let substitutions = type_parameter_substitutions(&signature.type_parameters, completed);
            Some(
                signatures
                    .iter()
                    .map(|signature| FunctionSignature {
                        parameters: signature
                            .parameters
                            .iter()
                            .map(|p| Parameter {
                                annotation: p
                                    .annotation
                                    .as_ref()
                                    .map(|ty| substitute_type(ty, &substitutions)),
                                ..p.clone()
                            })
                            .collect(),
                        type_parameters: Vec::new(),
                        return_type: substitute_type(&signature.return_type, &substitutions),
                    })
                    .collect::<Vec<_>>(),
            )
        });
        match self.select_function_signature(&signatures, &actuals, explicit) {
            Ok(Some(_)) => {}
            Ok(None) => self.rejected_call_error(
                &call_span,
                format!(
                    "no constructor of class {} accepts the supplied argument types",
                    call.callee.text
                ),
                presented.as_deref().unwrap_or(&signatures),
                &actuals,
                self.library_values.contains(&call.callee.text)
                    && crate::diagnostic::templates::constructor_overloads(&call.callee.text) > 1,
            ),
            Err(()) => self.type_error(
                &call_span,
                format!(
                    "class constructor selection exceeds the {} generic-expansion limit",
                    self.max_type_expansions
                ),
                DiagnosticCode::ResourceLimit,
            ),
        }
        self.present_hidden_implementation(&call.callee.text, &actuals, true);
        if self.library_values.contains(&call.callee.text) {
            self.present_library_overloads(
                &format!("new {}", call.callee.text),
                &actuals,
                &BTreeMap::new(),
            );
        }
    }

    pub(in crate::checker::module) fn check_class_constructions_in_expression(
        &mut self,
        tokens: &[Token],
        scope: &BTreeMap<String, Type>,
        span: &SourceSpan,
    ) {
        if !tokens.iter().any(|token| token.is("new")) {
            return;
        }
        let mut openings = Vec::new();
        let mut closes = vec![None; tokens.len()];
        for (index, token) in tokens.iter().enumerate() {
            if token.is("(") {
                openings.push(index);
            } else if token.is(")") {
                if let Some(opening) = openings.pop() {
                    closes[opening] = Some(index);
                }
            }
        }
        let mut checked = 0usize;
        for start in 0..tokens.len().saturating_sub(2) {
            if !tokens[start].is("new") || tokens[start + 1].kind != TokenKind::Identifier {
                continue;
            }
            let mut opening = start + 2;
            while tokens.get(opening).is_some_and(|token| token.is("."))
                && tokens
                    .get(opening + 1)
                    .is_some_and(|token| token.kind == TokenKind::Identifier)
            {
                opening += 2;
            }
            if tokens.get(opening).is_some_and(|token| token.is("<")) {
                let Some(close) = explicit_generic_call_close(tokens, opening - 1) else {
                    continue;
                };
                opening = close + 1;
            }
            if !tokens.get(opening).is_some_and(|token| token.is("(")) {
                continue;
            }
            let Some(end) = closes[opening] else {
                continue;
            };
            checked += 1;
            if checked > self.max_type_expansions {
                self.type_error(
                    span,
                    format!(
                        "class construction exceeds the {} generic-expansion limit",
                        self.max_type_expansions
                    ),
                    DiagnosticCode::ResourceLimit,
                );
                return;
            }
            self.check_class_construction(&tokens[start..=end], scope, span);
        }
    }

    pub(in crate::checker::module) fn check_bound_class_calls_in_expression(
        &mut self,
        tokens: &[Token],
        scope: &BTreeMap<String, Type>,
        span: &SourceSpan,
    ) {
        if !tokens.iter().any(|token| token.is("(")) {
            return;
        }
        let mut openings = Vec::new();
        let mut closes = vec![None; tokens.len()];
        for (index, token) in tokens.iter().enumerate() {
            if token.is("(") {
                openings.push(index);
            } else if token.is(")") {
                if let Some(opening) = openings.pop() {
                    closes[opening] = Some(index);
                }
            }
        }
        let mut inspected = 0usize;
        for start in 0..tokens.len().saturating_sub(1) {
            let callee = &tokens[start];
            if callee.kind != TokenKind::Identifier
                || !tokens[start + 1].is("(")
                || start > 0 && (tokens[start - 1].is("new") || tokens[start - 1].is("."))
                || !self.is_bound_class_constructor_value(&callee.text, scope)
            {
                continue;
            }
            let Some(end) = closes[start + 1] else {
                continue;
            };
            inspected += 1;
            if inspected > self.max_type_expansions {
                self.type_error(
                    span,
                    format!(
                        "class call scan exceeds the {} generic-expansion limit",
                        self.max_type_expansions
                    ),
                    DiagnosticCode::ResourceLimit,
                );
                return;
            }
            self.type_error(
                &SourceSpan::new(&span.module, callee.start, tokens[end].end),
                format!("class {} cannot be called without `new`", callee.text),
                DiagnosticCode::TypeMismatch,
            );
        }
    }
}

pub(in crate::checker) fn class_export(class: &ClassDeclaration) -> ExportedClass {
    ExportedClass {
        source_name: class.name.clone(),
        type_parameters: class_definition_parameters(class),
        instance_type: indices::class_indexed_type(class, false, class_instance_type(class)),
        constructor_type: indices::class_indexed_type(
            class,
            true,
            class_constructor_side_type(class),
        ),
        constructor_binding: ClassConstructorBinding {
            modifiers: ClassModifierSurface::declared(class),
            signatures: class_constructor_signatures(class),
            inherited: class.extends_name.is_some() && !class_declares_constructor(class),
            visibility: class_constructor_visibility(class),
        },
        value_exported: class.exported,
        heritage_depth: 0,
    }
}

pub(in crate::checker) fn class_instance_type(class: &ClassDeclaration) -> Type {
    formal_class_type(class, &Type::Record(class_method_fields(class, false)))
}
