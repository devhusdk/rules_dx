use alloc::collections::{BTreeMap, BTreeSet};
use std::collections::HashMap;

use starlark_syntax::codemap::Span;
use starlark_syntax::lexer::TokenInt;
use starlark_syntax::syntax::ast::{
    ArgumentP, AssignTargetP, AstExpr, AstLiteral, AstStmt, BinOp, ExprP, StmtP,
};
use starlark_syntax::syntax::{AstModule, Dialect};

use crate::repo_names::RepoNames;
use crate::text::spaces_for_tabs;
use crate::types::{Call, ModuleError, Str, Value};
use crate::{Dicts, ModuleFile};

const fn dialect() -> Dialect {
    Dialect {
        enable_def: false,
        enable_lambda: false,
        enable_load: false,
        ..Dialect::Standard
    }
}

fn error_line(error: &starlark_syntax::Error) -> Option<usize> {
    error.span().map(|span| span.resolve_span().begin.line + 1)
}

pub(crate) fn parse_starlark(source: &str) -> Result<AstModule, ModuleError> {
    AstModule::parse("file.bzl", spaces_for_tabs(source), &Dialect::Extended).map_err(|error| {
        ModuleError::StarlarkSyntax {
            line: error_line(&error),
            message: error.without_diagnostic().to_string(),
        }
    })
}

#[inline]
pub fn loaded_calls(source: &str) -> Result<Vec<(String, String)>, ModuleError> {
    fn walk(expr: &AstExpr, bound: &HashMap<&str, (&str, &str)>, out: &mut Vec<(String, String)>) {
        if let ExprP::Call(ref callee, _) = expr.node
            && let ExprP::Identifier(ref ident) = callee.node
            && let Some(&(module, their)) = bound.get(ident.node.ident.as_str())
        {
            out.push((module.to_owned(), their.to_owned()));
        }
        expr.visit_expr(|child| walk(child, bound, out));
    }
    let ast = parse_starlark(source)?;
    let loads = ast.loads();
    let bound = loads
        .iter()
        .flat_map(|load| {
            load.symbols
                .iter()
                .map(|(&local, &their)| (local, (load.module_id, their)))
        })
        .collect();
    let mut out = Vec::new();
    ast.statement()
        .visit_expr(|expr| walk(expr, &bound, &mut out));
    Ok(out)
}

#[derive(Debug, Eq, PartialEq)]
pub struct BuildLabels {
    pub browsers: BTreeSet<String>,
    pub loads: Vec<String>,
    pub named: Vec<String>,
}

fn loads(ast: &AstModule) -> Vec<String> {
    ast.loads()
        .into_iter()
        .map(|load| load.module_id.to_owned())
        .collect()
}

#[inline]
pub fn load_labels(source: &str) -> Result<Vec<String>, ModuleError> {
    parse_starlark(source).map(|ast| loads(&ast))
}

#[inline]
pub fn build_labels(source: &str) -> Result<BuildLabels, ModuleError> {
    fn walk(expr: &AstExpr, out: &mut Vec<String>, browsers: &mut BTreeSet<String>) {
        match expr.node {
            ExprP::Literal(AstLiteral::String(ref literal))
                if literal.node.starts_with('@') && literal.node.contains("//") =>
            {
                out.push(literal.node.clone());
            }
            ExprP::Call(_, ref args) => {
                for arg in &args.args {
                    if let ArgumentP::Named(ref key, ref value) = arg.node
                        && key.node == "browsers"
                        && let ExprP::List(ref items) = value.node
                    {
                        browsers.extend(items.iter().filter_map(|item| match item.node {
                            ExprP::Literal(AstLiteral::String(ref name)) => Some(name.node.clone()),
                            _ => None,
                        }));
                    }
                }
            }
            _ => {}
        }
        expr.visit_expr(|child| walk(child, out, browsers));
    }
    let ast = parse_starlark(source)?;
    let mut named = Vec::new();
    let mut browsers = BTreeSet::new();
    ast.statement()
        .visit_expr(|expr| walk(expr, &mut named, &mut browsers));
    Ok(BuildLabels {
        browsers,
        loads: loads(&ast),
        named,
    })
}

pub(crate) fn literal<'life_a>(
    call: &'life_a Call,
    tag: &'static str,
    key: &str,
) -> Result<Option<&'life_a str>, ModuleError> {
    match call.arg(key).map(Value::as_str_literal) {
        None if !call.unpacked => Ok(None),
        Some(Some(literal)) => Ok(Some(literal.value.as_str())),
        _ => Err(ModuleError::ComputedHub {
            line: call.line,
            tag,
        }),
    }
}

pub(crate) fn required<'life_a>(
    call: &'life_a Call,
    tag: &'static str,
    key: &str,
) -> Result<&'life_a str, ModuleError> {
    literal(call, tag, key)?.ok_or(ModuleError::ComputedHub {
        line: call.line,
        tag,
    })
}

pub(crate) fn extension_arg<'life_a>(
    call: &'life_a Call,
    index: usize,
    key: &str,
) -> Option<&'life_a str> {
    call.positional
        .get(index)
        .or_else(|| call.arg(key))
        .and_then(Value::as_str_literal)
        .map(|literal| literal.value.as_str())
}

fn string_dict(source: &str, name: &str) -> Option<Vec<(String, String)>> {
    let ast = parse_starlark(source).ok()?;
    let statements = match ast.statement().node {
        StmtP::Statements(ref statements) => statements.iter().collect(),
        _ => vec![ast.statement()],
    };
    let mut found = None;
    for statement in statements {
        let StmtP::Assign(ref assign) = statement.node else {
            continue;
        };
        let AssignTargetP::Identifier(ref ident) = assign.lhs.node else {
            continue;
        };
        if ident.node.ident != name {
            continue;
        }
        if found.is_some() {
            return None;
        }
        let ExprP::Dict(ref entries) = assign.rhs.node else {
            return None;
        };
        found = Some(
            entries
                .iter()
                .map(|entry| Some((string_of(&entry.0)?, string_of(&entry.1)?)))
                .collect::<Option<Vec<_>>>()?,
        );
    }
    found
}

fn string_of(expr: &AstExpr) -> Option<String> {
    match expr.node {
        ExprP::Literal(AstLiteral::String(ref literal)) => Some(literal.node.clone()),
        _ => None,
    }
}

struct Scope<'life_a> {
    dicts: &'life_a Dicts,
    lists: HashMap<&'life_a str, &'life_a AstExpr>,
}

fn top_level_lists(ast: &AstModule) -> HashMap<&str, &AstExpr> {
    let statements = match ast.statement().node {
        StmtP::Statements(ref statements) => statements.iter().collect(),
        _ => vec![ast.statement()],
    };
    let mut assigned: HashMap<&str, Option<&AstExpr>> = HashMap::new();
    for statement in statements {
        if let StmtP::Assign(ref assign) = statement.node
            && let AssignTargetP::Identifier(ref ident) = assign.lhs.node
        {
            let list = matches!(assign.rhs.node, ExprP::List(_)).then_some(&assign.rhs);
            let _prior = assigned
                .entry(ident.node.ident.as_str())
                .and_modify(|bound| *bound = None)
                .or_insert(list);
        }
    }
    assigned
        .into_iter()
        .filter_map(|(name, list)| Some((name, list?)))
        .collect()
}

fn collect_calls(ast: &AstModule, stmt: &AstStmt, scope: &Scope<'_>, calls: &mut Vec<Call>) {
    match stmt.node {
        StmtP::Statements(ref stmts) => {
            for child in stmts {
                collect_calls(ast, child, scope, calls);
            }
        }
        StmtP::Expression(ref expr) => {
            if let Some(call) = read_call(ast, expr, scope, None) {
                calls.push(call);
            }
        }
        StmtP::Assign(ref assign) => {
            let binding = match assign.lhs.node {
                AssignTargetP::Identifier(ref ident) => Some(ident.node.ident.clone()),
                AssignTargetP::Tuple(_) | AssignTargetP::Index(_) | AssignTargetP::Dot(..) => None,
            };
            if let Some(call) = read_call(ast, &assign.rhs, scope, binding) {
                calls.push(call);
            }
        }
        StmtP::Break
        | StmtP::Continue
        | StmtP::Pass
        | StmtP::Return(_)
        | StmtP::AssignModify(..)
        | StmtP::If(..)
        | StmtP::IfElse(..)
        | StmtP::For(_)
        | StmtP::Def(_)
        | StmtP::Load(_) => {}
    }
}

fn read_call(
    ast: &AstModule,
    expr: &AstExpr,
    scope: &Scope<'_>,
    binding: Option<String>,
) -> Option<Call> {
    let ExprP::Call(ref callee, ref args) = expr.node else {
        return None;
    };
    let name = callee_name(callee)?;
    let mut call = Call {
        binding,
        kwargs: Vec::new(),
        line: line_of(ast, expr.span),
        name,
        named: Vec::new(),
        named_spans: Vec::new(),
        positional: Vec::new(),
        span: offset(expr.span.begin().get())..offset(expr.span.end().get()),
        unpacked: false,
    };
    for arg in &args.args {
        match arg.node {
            ArgumentP::Positional(ref value) => call.positional.push(read_value(ast, scope, value)),
            ArgumentP::Named(ref key, ref value) => {
                call.named
                    .push((key.node.clone(), read_named(ast, scope, value)));
                call.named_spans
                    .push(offset(arg.span.begin().get())..offset(arg.span.end().get()));
            }
            ArgumentP::Args(_) => call.unpacked = true,
            ArgumentP::KwArgs(ref value) => {
                call.unpacked = true;
                if let Value::Dict(entries) = read_value(ast, scope, value) {
                    call.kwargs
                        .extend(entries.into_iter().filter_map(|(key, entry)| {
                            Some((key.as_str_literal()?.value.clone(), entry))
                        }));
                }
            }
        }
    }
    Some(call)
}

fn offset<T: TryInto<usize>>(value: T) -> usize {
    value.try_into().unwrap_or(usize::MAX)
}

fn callee_name(expr: &AstExpr) -> Option<String> {
    match expr.node {
        ExprP::Identifier(ref ident) => Some(ident.node.ident.clone()),
        ExprP::Dot(ref object, ref attr) => Some(format!("{}.{}", callee_name(object)?, attr.node)),
        ExprP::Tuple(_)
        | ExprP::Call(..)
        | ExprP::Index(_)
        | ExprP::Index2(_)
        | ExprP::Slice(..)
        | ExprP::Lambda(_)
        | ExprP::Literal(_)
        | ExprP::Not(_)
        | ExprP::Minus(_)
        | ExprP::Plus(_)
        | ExprP::BitNot(_)
        | ExprP::Op(..)
        | ExprP::If(_)
        | ExprP::List(_)
        | ExprP::Dict(_)
        | ExprP::ListComprehension(..)
        | ExprP::DictComprehension(..)
        | ExprP::FString(_) => None,
    }
}

fn read_value(ast: &AstModule, scope: &Scope<'_>, expr: &AstExpr) -> Value {
    match expr.node {
        ExprP::Literal(AstLiteral::String(ref literal)) => Value::Str(Str {
            span: offset(literal.span.begin().get())..offset(literal.span.end().get()),
            value: literal.node.clone(),
        }),
        ExprP::Literal(AstLiteral::Int(ref number)) => match number.node {
            TokenInt::I32(small) => Value::Int(small),
            TokenInt::BigInt(_) => Value::Computed {
                line: line_of(ast, expr.span),
            },
        },
        ExprP::List(ref items) => Value::List(
            items
                .iter()
                .map(|item| read_value(ast, scope, item))
                .collect(),
        ),
        ExprP::Dict(ref entries) => Value::Dict(
            entries
                .iter()
                .map(|entry| {
                    let (key, value) = (&entry.0, &entry.1);
                    (read_value(ast, scope, key), read_value(ast, scope, value))
                })
                .collect(),
        ),
        ExprP::Identifier(ref ident) => scope.lists.get(ident.node.ident.as_str()).map_or_else(
            || Value::Ident(ident.node.ident.clone()),
            |list| {
                let unbound = Scope {
                    dicts: scope.dicts,
                    lists: HashMap::new(),
                };
                read_value(ast, &unbound, list)
            },
        ),
        ExprP::Index(ref pair) => resolve_index(scope.dicts, &pair.0, &pair.1).map_or_else(
            || Value::Computed {
                line: line_of(ast, expr.span),
            },
            |value| {
                Value::Str(Str {
                    span: offset(expr.span.begin().get())..offset(expr.span.end().get()),
                    value,
                })
            },
        ),
        ExprP::Tuple(_)
        | ExprP::Dot(..)
        | ExprP::Call(..)
        | ExprP::Index2(_)
        | ExprP::Slice(..)
        | ExprP::Lambda(_)
        | ExprP::Literal(_)
        | ExprP::Not(_)
        | ExprP::Minus(_)
        | ExprP::Plus(_)
        | ExprP::BitNot(_)
        | ExprP::Op(..)
        | ExprP::If(_)
        | ExprP::ListComprehension(..)
        | ExprP::DictComprehension(..)
        | ExprP::FString(_) => Value::Computed {
            line: line_of(ast, expr.span),
        },
    }
}

fn read_named(ast: &AstModule, scope: &Scope<'_>, expr: &AstExpr) -> Value {
    if let ExprP::Op(ref left, BinOp::Add, ref right) = expr.node
        && let Value::List(mut items) = read_named(ast, scope, left)
        && let Value::List(more) = read_named(ast, scope, right)
    {
        items.extend(more);
        return Value::List(items);
    }
    read_value(ast, scope, expr)
}

fn resolve_index(dicts: &Dicts, base: &AstExpr, key: &AstExpr) -> Option<String> {
    let ExprP::Identifier(ref ident) = base.node else {
        return None;
    };
    let wanted = string_of(key)?;
    dicts
        .get(&ident.node.ident)?
        .iter()
        .find_map(|entry| (entry.0 == wanted).then(|| entry.1.clone()))
}

fn line_of(ast: &AstModule, span: Span) -> usize {
    ast.file_span(span).resolve_span().begin.line + 1
}

fn parse_module(source: &str, dialect: &Dialect) -> Result<AstModule, ModuleError> {
    AstModule::parse("MODULE.bazel", spaces_for_tabs(source), dialect).map_err(|error| {
        ModuleError::Syntax {
            line: error_line(&error),
            message: error.without_diagnostic().to_string(),
        }
    })
}

struct ExtensionUses<'file> {
    ast: &'file AstModule,
    bindings: &'file BTreeSet<&'file str>,
    calls: &'file [Call],
    labels: &'file [String],
    name: &'file str,
}

impl ExtensionUses<'_> {
    fn creates(&self, expr: &AstExpr) -> bool {
        let scope = Scope {
            dicts: &Dicts::new(),
            lists: HashMap::new(),
        };
        let Some(call) =
            read_call(self.ast, expr, &scope, None).filter(|call| call.name == "use_extension")
        else {
            return false;
        };
        let label = extension_arg(&call, 0, "extension_bzl_file");
        let name = extension_arg(&call, 1, "extension_name");
        let ours = label.map(|text| self.labels.iter().any(|own| own == text));
        let named = name.map(|text| text == self.name);
        matches!(
            (ours, named),
            (Some(true), Some(true) | None) | (None, Some(true))
        )
    }

    fn is_read(&self, expr: &AstExpr) -> bool {
        let start = offset(expr.span.begin().get());
        self.calls.iter().any(|call| match call.name.as_str() {
            "use_extension" => {
                call.span.start == start
                    && call
                        .binding
                        .as_deref()
                        .is_some_and(|binding| self.bindings.contains(binding))
            }
            "use_repo" | "override_repo" | "inject_repo" => call.span.contains(&start),
            name => {
                call.span.start == start
                    && name.split_once('.').is_some_and(|(proxy, tag)| {
                        self.bindings.contains(proxy) && !tag.contains('.')
                    })
            }
        })
    }

    fn unread(&self, expr: &AstExpr) -> Option<usize> {
        let used = match expr.node {
            ExprP::Identifier(ref ident) => self.bindings.contains(ident.node.ident.as_str()),
            _ => self.creates(expr),
        };
        if used && !self.is_read(expr) {
            return Some(line_of(self.ast, expr.span));
        }
        let mut unread = None;
        expr.visit_expr(|child| unread = unread.or_else(|| self.unread(child)));
        unread
    }
}

impl ModuleFile {
    #[inline]
    pub fn identifier_reads(&self) -> Result<BTreeMap<String, usize>, ModuleError> {
        fn walk(expr: &AstExpr, reads: &mut BTreeMap<String, usize>) {
            if let ExprP::Identifier(ref ident) = expr.node {
                let count = reads.entry(ident.node.ident.clone()).or_default();
                *count = count.saturating_add(1);
            }
            expr.visit_expr(|child| walk(child, reads));
        }
        let ast = parse_starlark(&self.source)?;
        let mut reads = BTreeMap::new();
        ast.statement().visit_expr(|expr| walk(expr, &mut reads));
        Ok(reads)
    }

    #[inline]
    pub fn unread_extension_use(
        &self,
        labels: &[String],
        name: &str,
    ) -> Result<Option<usize>, ModuleError> {
        let bindings: BTreeSet<&str> = labels
            .iter()
            .flat_map(|label| self.extension_bindings(label, name))
            .map(|(binding, _)| binding)
            .collect();
        let uses = ExtensionUses {
            ast: &parse_module(&self.source, &dialect())?,
            bindings: &bindings,
            calls: &self.calls,
            labels,
            name,
        };
        let mut unread = None;
        uses.ast.statement().visit_expr(|expr| {
            unread = unread.or_else(|| uses.unread(expr));
        });
        Ok(unread)
    }

    #[inline]
    pub fn parse(source: &str) -> Result<Self, ModuleError> {
        Self::parse_with(source, &dialect(), &Dicts::new())
    }

    #[inline]
    pub fn parse_build(source: &str) -> Result<Self, ModuleError> {
        Self::parse_build_resolving(source, &|_| None)
    }

    #[inline]
    pub fn parse_build_resolving(
        source: &str,
        read_bzl: &dyn Fn(&str) -> Option<String>,
    ) -> Result<Self, ModuleError> {
        let build = Dialect {
            enable_load: true,
            ..dialect()
        };
        let mut dicts = Dicts::new();
        if let Ok(ast) = AstModule::parse("BUILD.bazel", spaces_for_tabs(source), &build) {
            for load in ast.loads() {
                let Some(text) = read_bzl(load.module_id) else {
                    continue;
                };
                for (local, symbol) in load.symbols {
                    if let Some(entries) = string_dict(&text, symbol) {
                        let _prior: Option<Vec<(String, String)>> =
                            dicts.insert(local.to_owned(), entries);
                    }
                }
            }
        }
        Self::parse_with(source, &build, &dicts)
    }

    fn parse_with(source: &str, dialect: &Dialect, dicts: &Dicts) -> Result<Self, ModuleError> {
        let ast = parse_module(source, dialect)?;
        let mut calls = Vec::new();
        let scope = Scope {
            dicts,
            lists: top_level_lists(&ast),
        };
        collect_calls(&ast, ast.statement(), &scope, &mut calls);
        Ok(Self {
            repos: RepoNames::of(&calls),
            calls,
            source: source.to_owned(),
        })
    }
}
