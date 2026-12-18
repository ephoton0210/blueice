// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! AST-derived script capabilities for the gatekeeper and MCP.
//!
//! This is intentionally an auditable *syntactic* summary, not a claim to
//! prove runtime behaviour. A dynamically-computed callee is recorded as an
//! `UnknownDynamicCall`; the Phase 7 gatekeeper can therefore fail closed or
//! request review instead of receiving a falsely precise capability answer.

use crate::ast::*;
use crate::parser::{parse, ParseError};

/// The exact operation families BlueJS exposes to safety policy. `DomRead`
/// and `DomWrite` are separate because the latter changes the rendered page;
/// network/storage/dynamic code are separately named even though Phase 2
/// defers those host APIs, so their use can be blocked before an API is added.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ScriptCapability {
    DomRead,
    DomWrite,
    EventRegistration,
    Timer,
    Network,
    Storage,
    DynamicCode,
    UnknownDynamicCall,
}

impl ScriptCapability {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DomRead => "dom_read",
            Self::DomWrite => "dom_write",
            Self::EventRegistration => "event_registration",
            Self::Timer => "timer",
            Self::Network => "network",
            Self::Storage => "storage",
            Self::DynamicCode => "dynamic_code",
            Self::UnknownDynamicCall => "unknown_dynamic_call",
        }
    }
}

/// One concrete AST call site. `callee` is canonical dotted text for a static
/// member chain; dynamic access uses `"<dynamic>"` rather than guessing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapabilityUse {
    pub capability: ScriptCapability,
    pub callee: String,
}

/// Stable machine-readable summary: callers can inspect the raw AST-derived
/// sites, while `capabilities` gives a deduplicated approval surface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapabilitySummary {
    pub capabilities: Vec<ScriptCapability>,
    pub uses: Vec<CapabilityUse>,
}

/// Parses then summarizes a script without executing it.
pub fn analyze(source: &str) -> Result<CapabilitySummary, ParseError> {
    Ok(analyze_program(&parse(source)?))
}

pub fn analyze_program(program: &Program) -> CapabilitySummary {
    let mut uses = Vec::new();
    for statement in &program.body {
        visit_statement(statement, &mut uses);
    }
    let mut capabilities = uses.iter().map(|use_| use_.capability).collect::<Vec<_>>();
    capabilities.sort();
    capabilities.dedup();
    CapabilitySummary { capabilities, uses }
}

/// The execution-time gatekeeper contract. Core/BlueJS integration invokes
/// `before_host_call` immediately before a host binding crosses script IPC;
/// preflight uses [`CapabilitySummary`], while this hook covers data-dependent
/// call paths that static analysis cannot prove.
pub trait ScriptGatekeeperHook {
    type Error;

    fn before_host_call(
        &mut self,
        capability: ScriptCapability,
        callee: &str,
    ) -> Result<(), Self::Error>;
}

fn visit_statement(statement: &Stmt, uses: &mut Vec<CapabilityUse>) {
    match statement {
        Stmt::Empty
        | Stmt::Break(_)
        | Stmt::Continue(_)
        | Stmt::ClassPrivateBrand(_)
        | Stmt::ClassExtraInitializers(_) => {}
        Stmt::Expr(expression) | Stmt::Throw(expression) => visit_expression(expression, uses),
        Stmt::Block(statements) => visit_statements(statements, uses),
        Stmt::VarDecl(_, declarations) => visit_declarations(declarations, uses),
        Stmt::If {
            test,
            consequent,
            alternate,
        } => {
            visit_expression(test, uses);
            visit_statement(consequent, uses);
            if let Some(alternate) = alternate {
                visit_statement(alternate, uses);
            }
        }
        Stmt::For {
            init,
            test,
            update,
            body,
        } => {
            if let Some(init) = init {
                match init {
                    ForInit::VarDecl(_, declarations) => visit_declarations(declarations, uses),
                    ForInit::Expr(expression) => visit_expression(expression, uses),
                }
            }
            if let Some(test) = test {
                visit_expression(test, uses);
            }
            if let Some(update) = update {
                visit_expression(update, uses);
            }
            visit_statement(body, uses);
        }
        Stmt::ForIn { left, right, body }
        | Stmt::ForOf {
            left, right, body, ..
        } => {
            match left {
                ForHead::Decl(_, pattern) => visit_pattern(pattern, uses),
                ForHead::AnnexBVarInit(pattern, initializer) => {
                    visit_pattern(pattern, uses);
                    visit_expression(initializer, uses);
                }
                ForHead::Assignment(pattern) => visit_assignment_pattern(pattern, uses),
                ForHead::Expr(expression) => visit_expression(expression, uses),
            }
            visit_expression(right, uses);
            visit_statement(body, uses);
        }
        Stmt::While { test, body } | Stmt::DoWhile { body, test } => {
            visit_expression(test, uses);
            visit_statement(body, uses);
        }
        Stmt::Switch {
            discriminant,
            cases,
        } => {
            visit_expression(discriminant, uses);
            for case in cases {
                if let Some(test) = &case.test {
                    visit_expression(test, uses);
                }
                visit_statements(&case.consequent, uses);
            }
        }
        Stmt::Return(expression) => {
            if let Some(expression) = expression {
                visit_expression(expression, uses);
            }
        }
        Stmt::Try {
            block,
            handler,
            finalizer,
        } => {
            visit_statements(block, uses);
            if let Some(handler) = handler {
                if let Some(pattern) = &handler.param {
                    visit_pattern(pattern, uses);
                }
                visit_statements(&handler.body, uses);
            }
            if let Some(finalizer) = finalizer {
                visit_statements(finalizer, uses);
            }
        }
        Stmt::Labelled { item, .. }
        | Stmt::ClassField(item)
        | Stmt::ClassDecoratedField { field: item, .. } => visit_statement(item, uses),
        Stmt::With { object, body } => {
            visit_expression(object, uses);
            visit_statement(body, uses);
        }
        Stmt::FunctionDecl(function) | Stmt::ModuleDefaultFunction { function, .. } => {
            visit_function(function, uses)
        }
        Stmt::ClassDecl(class) => visit_class(class, uses),
    }
}

fn visit_statements(statements: &[Stmt], uses: &mut Vec<CapabilityUse>) {
    for statement in statements {
        visit_statement(statement, uses);
    }
}

fn visit_declarations(declarations: &[VarDeclarator], uses: &mut Vec<CapabilityUse>) {
    for declaration in declarations {
        visit_pattern(&declaration.pattern, uses);
        if let Some(initializer) = &declaration.init {
            visit_expression(initializer, uses);
        }
    }
}

fn visit_parameters(parameters: &[Param], uses: &mut Vec<CapabilityUse>) {
    for parameter in parameters {
        visit_pattern(&parameter.pattern, uses);
        if let Some(default) = &parameter.default {
            visit_expression(default, uses);
        }
    }
}

fn visit_function(function: &Function, uses: &mut Vec<CapabilityUse>) {
    visit_parameters(&function.params, uses);
    visit_statements(&function.body, uses);
}

fn visit_class(class: &Class, uses: &mut Vec<CapabilityUse>) {
    for decorator in &class.decorators {
        visit_expression(decorator, uses);
    }
    if let Some(extends) = &class.extends {
        visit_expression(extends, uses);
    }
    for element in &class.elements {
        match element {
            ClassElement::Method {
                key,
                function,
                decorators,
                ..
            }
            | ClassElement::Accessor {
                key,
                function,
                decorators,
                ..
            } => {
                for decorator in decorators {
                    visit_expression(decorator, uses);
                }
                visit_property_key(key, uses);
                visit_function(function, uses);
            }
            ClassElement::Field {
                key,
                initializer,
                decorators,
                ..
            } => {
                for decorator in decorators {
                    visit_expression(decorator, uses);
                }
                visit_property_key(key, uses);
                if let Some(initializer) = initializer {
                    visit_expression(initializer, uses);
                }
            }
            ClassElement::StaticBlock(statements) => visit_statements(statements, uses),
        }
    }
}

fn visit_pattern(pattern: &Pattern, uses: &mut Vec<CapabilityUse>) {
    match pattern {
        Pattern::Identifier(_) => {}
        Pattern::Array(elements) => {
            for element in elements.iter().flatten() {
                visit_pattern(&element.pattern, uses);
                if let Some(default) = &element.default {
                    visit_expression(default, uses);
                }
            }
        }
        Pattern::Object(properties) => {
            for property in properties {
                match property {
                    ObjectPatternProp::KeyValue {
                        key,
                        value,
                        default,
                    } => {
                        visit_property_key(key, uses);
                        visit_pattern(value, uses);
                        if let Some(default) = default {
                            visit_expression(default, uses);
                        }
                    }
                    ObjectPatternProp::Rest(pattern) => visit_pattern(pattern, uses),
                }
            }
        }
    }
}

fn visit_assignment_pattern(pattern: &AssignmentPattern, uses: &mut Vec<CapabilityUse>) {
    match pattern {
        AssignmentPattern::Target(target) => visit_expression(target, uses),
        AssignmentPattern::Array(elements) => {
            for element in elements.iter().flatten() {
                visit_assignment_pattern(&element.pattern, uses);
                if let Some(default) = &element.default {
                    visit_expression(default, uses);
                }
            }
        }
        AssignmentPattern::Object(properties) => {
            for property in properties {
                match property {
                    AssignmentPatternProp::KeyValue {
                        key,
                        value,
                        default,
                    } => {
                        visit_property_key(key, uses);
                        visit_assignment_pattern(value, uses);
                        if let Some(default) = default {
                            visit_expression(default, uses);
                        }
                    }
                    AssignmentPatternProp::Rest(pattern) => visit_assignment_pattern(pattern, uses),
                }
            }
        }
    }
}

fn visit_expression(expression: &Expr, uses: &mut Vec<CapabilityUse>) {
    match expression {
        Expr::Call { callee, args }
        | Expr::OptionalCall { callee, args }
        | Expr::New { callee, args } => {
            record_call(callee, uses);
            visit_expression(callee, uses);
            for argument in args {
                match argument {
                    Argument::Normal(expression) | Argument::Spread(expression) => {
                        visit_expression(expression, uses)
                    }
                }
            }
        }
        Expr::Array(elements) => elements.iter().flatten().for_each(|element| match element {
            ArrayElement::Normal(expression) | ArrayElement::Spread(expression) => {
                visit_expression(expression, uses)
            }
        }),
        Expr::Object(properties) => properties.iter().for_each(|property| match property {
            ObjectProp::KeyValue { key, value, .. } => {
                visit_property_key(key, uses);
                visit_expression(value, uses);
            }
            ObjectProp::Spread(expression) => visit_expression(expression, uses),
            ObjectProp::Method { key, function } | ObjectProp::Accessor { key, function, .. } => {
                visit_property_key(key, uses);
                visit_function(function, uses);
            }
        }),
        Expr::Function(function) => visit_function(function, uses),
        Expr::Class(class) => visit_class(class, uses),
        Expr::Arrow { params, body, .. } => {
            visit_parameters(params, uses);
            match body {
                ArrowBody::Expr(expression) => visit_expression(expression, uses),
                ArrowBody::Block(statements) => visit_statements(statements, uses),
            }
        }
        Expr::Unary { arg, .. }
        | Expr::Update { arg, .. }
        | Expr::Parenthesized(arg)
        | Expr::Await(arg)
        | Expr::PrivateIn { object: arg, .. } => visit_expression(arg, uses),
        Expr::Binary { left, right, .. }
        | Expr::Logical { left, right, .. }
        | Expr::Assign {
            target: left,
            value: right,
            ..
        } => {
            visit_expression(left, uses);
            visit_expression(right, uses);
        }
        Expr::DestructureAssign { pattern, value } => {
            visit_assignment_pattern(pattern, uses);
            visit_expression(value, uses);
        }
        Expr::Conditional {
            test,
            consequent,
            alternate,
        } => {
            visit_expression(test, uses);
            visit_expression(consequent, uses);
            visit_expression(alternate, uses);
        }
        Expr::Member {
            object, property, ..
        }
        | Expr::OptionalMember {
            object, property, ..
        } => {
            visit_expression(object, uses);
            visit_expression(property, uses);
        }
        Expr::Template { expressions, .. } | Expr::Sequence(expressions) => expressions
            .iter()
            .for_each(|expression| visit_expression(expression, uses)),
        Expr::TaggedTemplate {
            tag, expressions, ..
        } => {
            record_call(tag, uses);
            visit_expression(tag, uses);
            for expression in expressions {
                visit_expression(expression, uses);
            }
        }
        Expr::Yield { value, .. } => {
            if let Some(value) = value {
                visit_expression(value, uses);
            }
        }
        Expr::DynamicImport {
            specifier, options, ..
        } => {
            uses.push(CapabilityUse {
                capability: ScriptCapability::Network,
                callee: "import".to_string(),
            });
            visit_expression(specifier, uses);
            if let Some(options) = options {
                visit_expression(options, uses);
            }
        }
        Expr::Number(_)
        | Expr::BigInt(_)
        | Expr::String(_)
        | Expr::Bool(_)
        | Expr::Null
        | Expr::This
        | Expr::Super
        | Expr::NewTarget
        | Expr::ImportMeta
        | Expr::RegExp { .. }
        | Expr::Identifier(_) => {}
    }
}

fn visit_property_key(key: &PropertyKey, uses: &mut Vec<CapabilityUse>) {
    if let PropertyKey::Computed(expression) = key {
        visit_expression(expression, uses);
    }
}

fn record_call(callee: &Expr, uses: &mut Vec<CapabilityUse>) {
    let Some(callee) = static_callee(callee) else {
        uses.push(CapabilityUse {
            capability: ScriptCapability::UnknownDynamicCall,
            callee: "<dynamic>".to_string(),
        });
        return;
    };
    let capability = match callee.as_str() {
        "document.getElementById"
        | "document.querySelector"
        | "document.querySelectorAll"
        | "node.getAttribute"
        | "node.classList.contains" => Some(ScriptCapability::DomRead),
        "document.createElement"
        | "document.createTextNode"
        | "node.appendChild"
        | "node.removeChild"
        | "node.insertBefore"
        | "node.remove"
        | "node.setAttribute"
        | "node.removeAttribute"
        | "node.classList.add"
        | "node.classList.remove"
        | "node.classList.toggle" => Some(ScriptCapability::DomWrite),
        "node.addEventListener" | "node.removeEventListener" => {
            Some(ScriptCapability::EventRegistration)
        }
        "window.setTimeout" | "window.clearTimeout" | "setTimeout" | "clearTimeout" => {
            Some(ScriptCapability::Timer)
        }
        "fetch" | "XMLHttpRequest" | "WebSocket" => Some(ScriptCapability::Network),
        "localStorage.getItem"
        | "localStorage.setItem"
        | "sessionStorage.getItem"
        | "sessionStorage.setItem" => Some(ScriptCapability::Storage),
        "eval" | "Function" => Some(ScriptCapability::DynamicCode),
        _ => None,
    };
    if let Some(capability) = capability {
        uses.push(CapabilityUse { capability, callee });
    }
}

fn static_callee(expression: &Expr) -> Option<String> {
    match expression {
        Expr::Identifier(name) => Some(name.clone()),
        Expr::Parenthesized(expression) => static_callee(expression),
        Expr::Member {
            object,
            property,
            computed: false,
        }
        | Expr::OptionalMember {
            object,
            property,
            computed: false,
        } => {
            let object = static_callee(object)?;
            let Expr::Identifier(property) = property.as_ref() else {
                return None;
            };
            Some(format!("{object}.{property}"))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_distinguishes_dom_read_write_timer_and_dynamic_calls() {
        let summary = analyze("let node = document.getElementById('target'); node.setAttribute('hidden', ''); setTimeout(() => node.remove(), 1); target[method]();").unwrap();

        assert_eq!(
            summary.capabilities,
            vec![
                ScriptCapability::DomRead,
                ScriptCapability::DomWrite,
                ScriptCapability::Timer,
                ScriptCapability::UnknownDynamicCall
            ]
        );
        assert!(summary
            .uses
            .iter()
            .any(|use_| use_.callee == "document.getElementById"));
        assert!(summary.uses.iter().any(|use_| use_.callee == "<dynamic>"));
    }

    #[test]
    fn unrecognised_static_calls_do_not_claim_a_capability() {
        let summary = analyze("console.log('safe');").unwrap();

        assert!(summary.capabilities.is_empty());
        assert!(summary.uses.is_empty());
    }

    #[test]
    fn modern_syntax_does_not_hide_capabilities_in_nested_expressions() {
        let summary = analyze(
            "class Example { field = document?.getElementById('target'); }
             const render = ({ value = fetch('/data') }) => eval?.(value);
             const view = { get content() { return setTimeout(() => 0, 1); } };",
        )
        .unwrap();
        assert_eq!(
            summary.capabilities,
            vec![
                ScriptCapability::DomRead,
                ScriptCapability::Timer,
                ScriptCapability::Network,
                ScriptCapability::DynamicCode,
            ]
        );
    }
}
