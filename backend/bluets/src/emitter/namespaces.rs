// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Namespace emit.
//!
//! A namespace becomes the function-and-object form TypeScript builds, so that
//! blocks of one name merge and each runs in its own scope:
//!
//! ```js
//! var N;
//! (function (N) {
//!     N.a = 1;
//!     function f() { return N.a; }
//!     N.f = f;
//! })(N || (N = {}));
//! ```
//!
//! The text between the braces stays where it was. Only the header and the
//! closing brace are replaced, an exported variable's `export const x` becomes
//! `N.x`, an exported function or class loses `export` and gains `N.f = f;`
//! after it, an enum or inner namespace is rebuilt in place, and every
//! reference to an exported variable inside the body is rewritten to `N.x`, as
//! it reads the property, not a local. Everything keeps its line, so source
//! lines and maps do not move. A body with nothing at run time, and an ambient
//! one, is removed.
//!
//! Reference edits resolve lexical binding identities, so local declarations
//! and parameters keep their own values even when they share an export's name.

use std::collections::{BTreeMap, BTreeSet};

use super::enums::{enum_statement, spread_lines, template_substitutions, EnumPlacement};
use super::inferred_declarations;
use super::{Module, TextEdit};
use crate::compiler::CompilerOptions;
use crate::diagnostic::{Diagnostic, DiagnosticCode, SourceSpan};
use crate::enum_eval::evaluate_enums_in;
use crate::namespace_analysis::{
    has_runtime_values, in_object_literal, join, BodyInput, NamespaceExports,
};
use crate::parser::{Declaration, NamespaceDeclaration};
use crate::{Token, TokenKind};

/// Where a namespace's variable is declared, and what its function receives.
enum Scope {
    Module,
    Namespace { parent: String },
}

struct Walk<'a> {
    module: &'a Module,
    project: &'a crate::Project,
    tokens: &'a [Token],
    exports: &'a NamespaceExports,
    edits: &'a mut Vec<TextEdit>,
    inline_const_enums: bool,
    preserve_const_enums: bool,
    commonjs: bool,
    options: &'a CompilerOptions,
}

pub(super) fn lower_namespaces(
    module: &Module,
    project: &crate::Project,
    options: &CompilerOptions,
    edits: &mut Vec<TextEdit>,
) -> Result<(), Diagnostic> {
    if !module
        .declarations
        .iter()
        .any(|declaration| matches!(declaration, Declaration::Namespace(_)))
    {
        return Ok(());
    }
    let Ok(tokens) = crate::lex(&module.id, &module.source) else {
        return Ok(());
    };
    let exports = NamespaceExports::of(module);
    let exported_by_name: BTreeSet<&str> = module
        .declarations
        .iter()
        .filter_map(|declaration| match declaration {
            Declaration::ValueExport(export) => Some(export.bindings.iter()),
            _ => None,
        })
        .flatten()
        .map(|binding| binding.local.as_str())
        .collect();
    let mut walk = Walk {
        module,
        project,
        tokens: &tokens,
        exports: &exports,
        edits,
        inline_const_enums: options.inlines_const_enums(),
        preserve_const_enums: options.preserve_const_enums,
        commonjs: options.module_kind == crate::compiler::ModuleKind::CommonJs,
        options,
    };
    // The names a module-level namespace may merge into.
    let mut declared: BTreeSet<String> = BTreeSet::new();
    for declaration in &module.declarations {
        match declaration {
            Declaration::Function(function) if !function.declared && !function.overload => {
                declared.insert(function.name.clone());
            }
            Declaration::Class(class) => {
                declared.insert(class.name.clone());
            }
            Declaration::Enum(enum_declaration) => {
                let erased = enum_declaration.declared
                    || (enum_declaration.is_const
                        && walk.inline_const_enums
                        && !walk.preserve_const_enums
                        && !enum_declaration.exported
                        && !exported_by_name.contains(enum_declaration.name.as_str()));
                if !erased {
                    declared.insert(enum_declaration.name.clone());
                }
            }
            Declaration::Namespace(namespace) => {
                walk.namespace(
                    namespace,
                    &Scope::Module,
                    &mut declared,
                    "",
                    &BTreeMap::new(),
                )?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn unsupported(span: SourceSpan, message: impl Into<String>) -> Diagnostic {
    Diagnostic::error(DiagnosticCode::UnsupportedSyntax, span, message)
}

impl Walk<'_> {
    fn edit(&mut self, start: usize, end: usize, replacement: impl Into<String>) {
        self.edits.push(TextEdit {
            start,
            end,
            replacement: replacement.into(),
        });
    }

    fn anchor(&self, offset: usize) -> String {
        if self.options.source_map {
            super::relocations::source_anchor(offset)
        } else {
            String::new()
        }
    }

    fn lines_in(&self, start: usize, end: usize) -> usize {
        self.module.source[start..end].matches('\n').count()
    }

    /// The index of the first token at or after `offset`.
    fn token_at(&self, offset: usize) -> usize {
        self.tokens.partition_point(|token| token.start < offset)
    }

    /// Replaces `start..end` with `text`, followed by the line breaks it held.
    fn replace_keeping_lines(&mut self, start: usize, end: usize, text: String) {
        let lines = self.lines_in(start, end);
        self.edit(start, end, format!("{text}{}", "\n".repeat(lines)));
    }

    fn namespace(
        &mut self,
        namespace: &NamespaceDeclaration,
        scope: &Scope,
        declared: &mut BTreeSet<String>,
        parent_path: &str,
        outer: &BTreeMap<String, String>,
    ) -> Result<(), Diagnostic> {
        if namespace.declared || !has_runtime_values(&namespace.body) {
            self.edit(namespace.span.start, namespace.span.end, "");
            return Ok(());
        }
        let mut chain = vec![namespace];
        while let [Declaration::Namespace(inner)] = chain[chain.len() - 1].body.as_slice() {
            if !inner.implicit {
                break;
            }
            chain.push(inner);
        }
        let innermost = chain[chain.len() - 1];
        let first = declared.insert(namespace.name.clone());

        // The header opens one function per segment of the dotted name.
        let mut header = String::new();
        let mut closing: Vec<String> = Vec::new();
        for (index, segment) in chain.iter().enumerate() {
            let name = &segment.name;
            let start = self.anchor(segment.span.start);
            let named = format!(
                "{}{name}{}",
                self.anchor(segment.name_span.start),
                self.anchor(segment.name_span.end)
            );
            let member = |parent: &str| {
                format!(
                    "{}{parent}.{name}{}",
                    self.anchor(segment.name_span.start),
                    self.anchor(segment.name_span.end)
                )
            };
            let argument = if index == 0 {
                match scope {
                    Scope::Namespace { parent } if namespace.exported => {
                        format!(
                            "{named} = {} || ({} = {{}})",
                            member(parent),
                            member(parent)
                        )
                    }
                    Scope::Module if namespace.exported && self.commonjs => {
                        format!("{named} || (exports.{name} = {named} = {{}})")
                    }
                    _ => format!("{named} || ({named} = {{}})"),
                }
            } else {
                let parent = &chain[index - 1].name;
                format!(
                    "{named} = {} || ({} = {{}})",
                    member(parent),
                    member(parent)
                )
            };
            if index == 0 {
                if first {
                    let keyword = match scope {
                        Scope::Module => "var",
                        Scope::Namespace { .. } => "let",
                    };
                    if matches!(scope, Scope::Module) && namespace.exported && !self.commonjs {
                        let export = self.tokens[self.token_at(segment.span.start)
                            ..self.token_at(segment.name_span.start)]
                            .iter()
                            .find(|token| token.is("export"));
                        header.push_str(&format!(
                            "{start}export{} {keyword} {named};{} ",
                            self.anchor(export.map_or(segment.span.start, |token| token.end)),
                            self.anchor(segment.span.end)
                        ));
                    } else {
                        header.push_str(&format!(
                            "{start}{keyword} {named};{} ",
                            self.anchor(segment.span.end)
                        ));
                    }
                }
            } else {
                header.push_str(&format!(
                    "{start}var {named};{} ",
                    self.anchor(segment.span.end)
                ));
            }
            header.push_str(&format!(
                "{start}(function ({named}) {{{} ",
                self.anchor(segment.name_span.end)
            ));
            closing.push(format!(
                "{}}}{})({argument});{}",
                self.anchor(segment.closing_span.start),
                self.anchor(segment.closing_span.end),
                self.anchor(segment.closing_span.end)
            ));
        }
        closing.reverse();
        let header = header.trim_end().to_string();
        self.replace_keeping_lines(
            namespace.header_span.start,
            namespace.header_span.end,
            header,
        );
        self.replace_keeping_lines(
            namespace.closing_span.start,
            namespace.closing_span.end,
            closing.join(" "),
        );

        let param = innermost.name.clone();
        let own_path = chain.iter().fold(parent_path.to_string(), |path, segment| {
            join(&path, &segment.name)
        });
        let range = (innermost.header_span.end, innermost.closing_span.start);
        let body = &innermost.body;

        let references = self.exports.references_lexical(
            self.module,
            self.tokens,
            &BodyInput {
                own_path: &own_path,
                param: &param,
                namespace,
                innermost,
                outer,
            },
        )?;
        let evaluations = evaluate_enums_in(body);
        let mut evaluations = evaluations.iter();
        let mut declared_here: BTreeSet<String> = BTreeSet::new();
        let mut nested: Vec<(usize, usize)> = Vec::new();
        for declaration in body {
            match declaration {
                Declaration::Variable(variable) if variable.exported && !variable.declared => {
                    self.exported_variable(variable, &param)?;
                }
                Declaration::Function(function) if !function.declared && !function.overload => {
                    declared_here.insert(function.name.clone());
                    if function.exported {
                        self.exported_member(&function.span, &function.name, &param);
                    }
                }
                Declaration::Class(class) => {
                    declared_here.insert(class.name.clone());
                    let owns_decorators = if self.options.experimental_decorators {
                        super::legacy_decorators::lowers_class(class)
                    } else {
                        super::decorators::lowers_class(class, self.options)
                    };
                    if class.exported && !owns_decorators {
                        self.exported_member(&class.span, &class.name, &param);
                    }
                }
                Declaration::Enum(enum_declaration) => {
                    let evaluation = evaluations.next().expect("every enum was evaluated");
                    let text = if enum_declaration.declared {
                        String::new()
                    } else {
                        let first = declared_here.insert(enum_declaration.name.clone());
                        let placement = EnumPlacement {
                            keyword: "let",
                            export_modifier: false,
                            commonjs_export: false,
                            namespace: Some((&param, enum_declaration.exported)),
                            source_map: self.options.source_map,
                        };
                        enum_statement(
                            self.module,
                            enum_declaration,
                            evaluation,
                            first,
                            &placement,
                            self.edits,
                        )
                    };
                    let lines =
                        self.lines_in(enum_declaration.span.start, enum_declaration.span.end);
                    self.edits.retain(|edit| {
                        !(edit.start >= enum_declaration.span.start
                            && edit.end <= enum_declaration.span.end)
                    });
                    self.edit(
                        enum_declaration.span.start,
                        enum_declaration.span.end,
                        spread_lines(text, lines),
                    );
                    nested.push((enum_declaration.span.start, enum_declaration.span.end));
                }
                Declaration::Namespace(inner) => {
                    nested.push((inner.span.start, inner.span.end));
                    self.namespace(
                        inner,
                        &Scope::Namespace {
                            parent: param.clone(),
                        },
                        &mut declared_here,
                        &own_path,
                        &references,
                    )?;
                }
                _ => {}
            }
        }
        if !references.is_empty() {
            self.rewrite_references(range, &nested, &references, body);
        }
        Ok(())
    }

    /// `export const x = v;` becomes `N.x = v;`; with no value it is removed.
    fn exported_variable(
        &mut self,
        variable: &crate::parser::VariableDeclaration,
        param: &str,
    ) -> Result<(), Diagnostic> {
        if variable.initializer.is_empty() {
            self.edit(variable.span.start, variable.span.end, "");
            return Ok(());
        }
        let mut depth = 0usize;
        for token in &variable.initializer {
            match token.text.as_str() {
                "(" | "[" | "{" => depth += 1,
                ")" | "]" | "}" => depth = depth.saturating_sub(1),
                "," if depth == 0 => {
                    return Err(unsupported(
                        variable.span.clone(),
                        "an exported namespace variable with several declarators is not supported yet",
                    ));
                }
                _ => {}
            }
        }
        let from = self.token_at(variable.span.start);
        let name_token = self.tokens[from..]
            .iter()
            .take_while(|token| token.start < variable.span.end)
            .find(|token| token.kind == TokenKind::Identifier && token.text == variable.name)
            .cloned();
        let Some(name_token) = name_token else {
            return Err(unsupported(
                variable.span.clone(),
                "an exported namespace variable's name could not be located",
            ));
        };
        self.edit(
            variable.span.start,
            name_token.end,
            format!("{}{param}.{}", self.anchor(name_token.start), variable.name),
        );
        Ok(())
    }

    /// An exported function or class keeps its declaration, loses `export`, and
    /// is stored on the namespace right after it.
    fn exported_member(&mut self, span: &SourceSpan, name: &str, param: &str) {
        let range = self.token_at(span.start)..self.token_at(span.end);
        if let Some(from) = range
            .into_iter()
            .find(|index| self.tokens[*index].is("export"))
        {
            if let (Some(export), Some(next)) = (self.tokens.get(from), self.tokens.get(from + 1)) {
                let (start, end) = (export.start, next.start);
                self.edit(start, end, "");
            }
        }
        let first = self.token_at(span.start);
        let last = self.token_at(span.end);
        let header = &self.tokens[first..last];
        let keyword = header
            .iter()
            .position(|token| token.is("function") || token.is("class"));
        let name_span = keyword
            .and_then(|index| header[index + 1..].iter().find(|token| token.text == name))
            .map(|token| (token.start, token.end));
        let assignment = if let Some((start, end)) = name_span {
            format!(
                "{} {}{param}.{name}{} = {name}{};{}",
                self.anchor(span.end),
                self.anchor(start),
                self.anchor(end),
                self.anchor(span.end),
                self.anchor(span.end)
            )
        } else {
            format!(
                "{} {param}.{name} = {name};",
                super::relocations::unmapped()
            )
        };
        self.edit(span.end, span.end, assignment);
    }

    /// Rewrites each reference to an exported variable in `range`, outside the
    /// text that is erased or replaced, to a property of its namespace.
    fn rewrite_references(
        &mut self,
        range: (usize, usize),
        nested: &[(usize, usize)],
        references: &BTreeMap<String, String>,
        body: &[Declaration],
    ) {
        let mut covered: Vec<(usize, usize)> = self
            .edits
            .iter()
            .filter(|edit| edit.end > edit.start)
            .map(|edit| (edit.start, edit.end))
            .collect();
        covered.extend_from_slice(nested);
        covered.extend(crate::checker::non_namespace_value_ranges(
            self.project,
            self.module,
            &references.keys().cloned().collect(),
            self.options.limits.max_type_expansions,
        ));
        let members = class_member_names(self.module, body);
        let start = self.token_at(range.0);
        let end = self.token_at(range.1);
        let replacements: BTreeMap<String, Replacement> = references
            .iter()
            .map(|(name, parent)| {
                (
                    name.clone(),
                    Replacement {
                        text: format!("{parent}.{name}"),
                        wrap_calls: false,
                        anchor_call_target: false,
                        anchor_each_token: false,
                    },
                )
            })
            .collect();
        let mut pending: Vec<TextEdit> = Vec::new();
        scan(
            self.module,
            &self.tokens[start..end],
            0,
            &replacements,
            &covered,
            &members,
            &mut pending,
        );
        self.edits.extend(pending);
    }
}

/// The offsets of the identifier tokens that name a class member.
pub(super) fn class_member_names(module: &Module, body: &[Declaration]) -> BTreeSet<usize> {
    let mut offsets = BTreeSet::new();
    let Ok(tokens) = crate::lex(&module.id, &module.source) else {
        return offsets;
    };
    for declaration in body {
        let Declaration::Class(class) = declaration else {
            continue;
        };
        for member in &class.members {
            let Some(name) = &member.name else {
                continue;
            };
            let from = tokens.partition_point(|token| token.start < member.span.start);
            if let Some(token) = tokens[from..]
                .iter()
                .take_while(|token| token.start < member.span.end)
                .find(|token| token.text == *name)
            {
                offsets.insert(token.start);
            }
        }
    }
    offsets
}

/// What a reference to a name is written as instead.
pub(super) struct Replacement {
    pub(super) text: String,
    /// A call `name(..)` becomes `(0, text)(..)`, as TypeScript writes a call
    /// of an imported function so it does not bind `this` to the module.
    pub(super) wrap_calls: bool,
    /// The lowered call's module receiver still starts at the original callee.
    pub(super) anchor_call_target: bool,
    /// A generated System export-object access represents one original
    /// binding token; its punctuation and property name share that site.
    pub(super) anchor_each_token: bool,
}

fn anchor_generated_tokens(text: &str, source_start: usize) -> String {
    let Ok(tokens) = crate::lex("<generated-reference>", text) else {
        return text.to_string();
    };
    let mut anchored = String::new();
    let mut cursor = 0;
    for token in tokens.iter().filter(|token| token.kind != TokenKind::Eof) {
        anchored.push_str(&text[cursor..token.start]);
        anchored.push_str(&super::relocations::source_anchor(source_start));
        anchored.push_str(&text[token.start..token.end]);
        cursor = token.end;
    }
    anchored.push_str(&text[cursor..]);
    anchored
}

pub(super) fn scan(
    module: &Module,
    tokens: &[Token],
    base: usize,
    references: &BTreeMap<String, Replacement>,
    covered: &[(usize, usize)],
    members: &BTreeSet<usize>,
    edits: &mut Vec<TextEdit>,
) {
    for (index, token) in tokens.iter().enumerate() {
        let start = base + token.start;
        if covered
            .iter()
            .any(|(from, to)| *from <= start && start < *to)
        {
            continue;
        }
        if token.kind == TokenKind::Template && token.text.contains("${") {
            for (from, to) in template_substitutions(&token.text) {
                if let Ok(inner) = crate::lex(&module.id, &token.text[from..to]) {
                    scan(
                        module,
                        &inner,
                        start + from,
                        references,
                        covered,
                        &BTreeSet::new(),
                        edits,
                    );
                }
            }
            continue;
        }
        let Some(target) = references
            .get(&token.text)
            .filter(|_| token.kind == TokenKind::Identifier || token.is("type"))
        else {
            continue;
        };
        let before = index
            .checked_sub(1)
            .map(|before| tokens[before].text.as_str());
        let after = tokens.get(index + 1).map(|after| after.text.as_str());
        if matches!(before, Some("." | "?.")) || members.contains(&start) {
            continue;
        }
        let mut replacement = if target.wrap_calls && after == Some("(") && before != Some("new") {
            format!(
                "(0, {}{}{})",
                if target.anchor_call_target {
                    super::relocations::source_anchor(start)
                } else {
                    String::new()
                },
                target.text,
                super::relocations::source_anchor(base + token.end)
            )
        } else {
            target.text.clone()
        };
        if matches!(before, Some("{" | ",")) && in_object_literal(tokens, index) {
            match after {
                Some(":" | "(") => continue,
                Some("," | "}") => {
                    // ES5 preparation may already preserve this source key.
                    // This replacement owns both the key and rewritten value.
                    let prefix = format!("{}: ", token.text);
                    let anchored = super::targets::es5::shorthand_prefix(start, &token.text);
                    edits.retain(|edit| {
                        !(edit.start == start
                            && edit.end == start
                            && (edit.replacement == prefix || edit.replacement == anchored))
                    });
                    replacement = format!("{prefix}{replacement}");
                }
                _ => {}
            }
        } else if before == Some("{") && after == Some(":") {
            // A label.
            continue;
        }
        if target.anchor_each_token {
            replacement = anchor_generated_tokens(&replacement, start);
        }
        edits.push(TextEdit {
            start,
            end: base + token.end,
            replacement,
        });
    }
}

/// The declaration file text of a namespace: `declare namespace N { .. }` with
/// the members it exports, plus the types they mention that it does not.
///
/// Members are printed as a module's exports are, then stripped of `export
/// declare`, because inside an ambient namespace every member is exported
/// unless the namespace says otherwise. TypeScript says otherwise (an explicit
/// `export` on each exported member and a closing `export {};`) exactly when a
/// member that is not exported has to be printed because an exported one names
/// it, so that is when this does.
pub(super) fn emit_namespace_declaration(
    module: &Module,
    namespace: &NamespaceDeclaration,
    prefix: &str,
    symbols: &[crate::checker::Symbol],
    inferred: Option<&inferred_declarations::Context<'_>>,
    options: &CompilerOptions,
) -> Result<String, Diagnostic> {
    // `A.B.C` is one declaration with a dotted name.
    let mut name = namespace.name.clone();
    let mut current = namespace;
    while let [Declaration::Namespace(inner)] = current.body.as_slice() {
        if !inner.implicit {
            break;
        }
        name.push('.');
        name.push_str(&inner.name);
        current = inner;
    }
    let body = render_namespace_body(module, current, symbols, inferred, options)?;
    let mut output = format!("{prefix}namespace {name} {{");
    if let Some(first) = current.body.first() {
        let prefix = &module.source[current.span.start..first.span().start];
        if let Ok(tokens) = crate::syntax::lex(&module.id, prefix) {
            if let Some(open) = tokens.iter().find(|token| token.is("{")) {
                super::output_options::trailing_comments(
                    &module.source,
                    current.span.start + open.end,
                    &mut output,
                    options,
                );
            }
        }
    }
    if body.is_empty() {
        output.push_str(" }\n");
    } else {
        output.push('\n');
        output.push_str(&body);
        output.push_str("}\n");
    }
    Ok(output)
}

fn is_exported_member(namespace: &NamespaceDeclaration, declaration: &Declaration) -> bool {
    let explicit = match declaration {
        Declaration::Variable(item) => item.exported,
        Declaration::Function(item) => item.exported,
        Declaration::Class(item) => item.exported,
        Declaration::Enum(item) => item.exported,
        Declaration::Interface(item) => item.exported,
        Declaration::TypeAlias(item) => item.exported,
        Declaration::Namespace(item) => item.exported,
        _ => false,
    };
    explicit || (namespace.exports_every_member() && declared_name(declaration).is_some())
}

fn declared_name(declaration: &Declaration) -> Option<&str> {
    match declaration {
        Declaration::Variable(item) => Some(&item.name),
        Declaration::Function(item) => Some(&item.name),
        Declaration::Class(item) => Some(&item.name),
        Declaration::Enum(item) => Some(&item.name),
        Declaration::Interface(item) => Some(&item.name),
        Declaration::TypeAlias(item) => Some(&item.name),
        Declaration::Namespace(item) => Some(&item.name),
        _ => None,
    }
}

/// A member as a module-level export, so the declaration printer prints it.
fn as_export(declaration: &Declaration) -> Declaration {
    let mut declaration = declaration.clone();
    match &mut declaration {
        Declaration::Variable(item) => {
            item.exported = true;
            item.declared = false;
        }
        Declaration::Function(item) => {
            item.exported = true;
            item.declared = false;
        }
        Declaration::Class(item) => item.exported = true,
        Declaration::Enum(item) => {
            item.exported = true;
        }
        Declaration::Interface(item) => item.exported = true,
        Declaration::TypeAlias(item) => item.exported = true,
        _ => {}
    }
    declaration
}

/// The identifier-like words of some text.
fn words(text: &str) -> BTreeSet<String> {
    text.split(|character: char| !(character.is_alphanumeric() || matches!(character, '_' | '$')))
        .filter(|word| !word.is_empty())
        .map(str::to_string)
        .collect()
}

pub(super) fn render_namespace_body(
    module: &Module,
    namespace: &NamespaceDeclaration,
    symbols: &[crate::checker::Symbol],
    inferred: Option<&inferred_declarations::Context<'_>>,
    options: &CompilerOptions,
) -> Result<String, Diagnostic> {
    let body = &namespace.body;
    let mut included: Vec<bool> = body
        .iter()
        .map(|declaration| is_exported_member(namespace, declaration))
        .collect();
    let mut hidden: BTreeSet<usize> = BTreeSet::new();
    // A member that is not exported is printed when a printed member names it.
    loop {
        let text = render_members(
            module,
            namespace,
            &included,
            &hidden,
            false,
            (symbols, inferred),
            options,
        )?;
        let mentioned = words(&text);
        let mut changed = false;
        for (index, declaration) in body.iter().enumerate() {
            if included[index] {
                continue;
            }
            let typelike = matches!(
                declaration,
                Declaration::Interface(_)
                    | Declaration::TypeAlias(_)
                    | Declaration::Class(_)
                    | Declaration::Enum(_)
                    | Declaration::Namespace(_)
            );
            let named = declared_name(declaration).is_some_and(|name| mentioned.contains(name));
            if typelike && named {
                included[index] = true;
                hidden.insert(index);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    let explicit = !hidden.is_empty();
    let mut text = render_members(
        module,
        namespace,
        &included,
        &hidden,
        explicit,
        (symbols, inferred),
        options,
    )?;
    if explicit {
        text.push_str("    export {};\n");
    }
    Ok(text)
}

/// The printed members, indented one level. In `explicit` mode each exported
/// member keeps its `export`; otherwise none shows it.
fn render_members(
    module: &Module,
    namespace: &NamespaceDeclaration,
    included: &[bool],
    hidden: &BTreeSet<usize>,
    explicit: bool,
    facts: (
        &[crate::checker::Symbol],
        Option<&inferred_declarations::Context<'_>>,
    ),
    options: &CompilerOptions,
) -> Result<String, Diagnostic> {
    let mut output = String::new();
    let mut chunk: Vec<(usize, Declaration)> = Vec::new();
    let flush =
        |chunk: &mut Vec<(usize, Declaration)>, output: &mut String| -> Result<(), Diagnostic> {
            if chunk.is_empty() {
                return Ok(());
            }
            let synthetic = Module {
                id: module.id.clone(),
                source: module.source.clone(),
                declarations: chunk
                    .iter()
                    .map(|(_, declaration)| declaration.clone())
                    .collect(),
                edits: Vec::new(),
                generic_call_type_arguments: BTreeMap::new(),
                generic_call_type_argument_spans: Vec::new(),
                nested_functions: BTreeMap::new(),
                class_expressions: BTreeMap::new(),
                type_references: Vec::new(),
                import_types: Vec::new(),
                expression_variable_types: BTreeMap::new(),
                type_assertions: BTreeMap::new(),
                object_shorthands: BTreeMap::new(),
            };
            let text = super::emit_declaration(&synthetic, facts.0, facts.1, options)?;
            let hidden_names: BTreeSet<&str> = chunk
                .iter()
                .filter(|(index, _)| hidden.contains(index))
                .filter_map(|(_, declaration)| declared_name(declaration))
                .collect();
            for line in text.lines() {
                let mut line = line.to_string();
                if !line.starts_with(' ') && !line.starts_with('}') {
                    let stripped = line
                        .strip_prefix("export declare ")
                        .or_else(|| line.strip_prefix("export "))
                        .unwrap_or(&line)
                        .to_string();
                    let name = [
                        "const enum ",
                        "enum ",
                        "const ",
                        "let ",
                        "var ",
                        "function ",
                        "class ",
                        "interface ",
                        "type ",
                    ]
                    .iter()
                    .find_map(|keyword| stripped.strip_prefix(keyword))
                    .map(|rest| {
                        rest.split(|character: char| {
                            !(character.is_alphanumeric() || matches!(character, '_' | '$'))
                        })
                        .next()
                        .unwrap_or("")
                        .to_string()
                    })
                    .unwrap_or_default();
                    let keep_export = explicit && !hidden_names.contains(name.as_str());
                    line = format!("{}{stripped}", if keep_export { "export " } else { "" });
                }
                output.push_str(&format!("    {line}\n"));
            }
            chunk.clear();
            Ok(())
        };
    for (index, declaration) in namespace.body.iter().enumerate() {
        if !included[index] {
            continue;
        }
        match declaration {
            Declaration::Namespace(inner) => {
                flush(&mut chunk, &mut output)?;
                let prefix = if explicit && !hidden.contains(&index) {
                    "export "
                } else {
                    ""
                };
                let text =
                    emit_namespace_declaration(module, inner, prefix, facts.0, facts.1, options)?;
                for line in text.lines() {
                    output.push_str(&format!("    {line}\n"));
                }
            }
            other => chunk.push((index, as_export(other))),
        }
    }
    flush(&mut chunk, &mut output)?;
    Ok(output)
}
