use alloc::collections::BTreeSet;

use starlark_syntax::syntax::ast::{
    AssignTargetP, AstAssignTarget, AstExpr, AstLiteral, AstStmt, ExprP, StmtP,
};
use starlark_syntax::syntax::uniplate::Visit;

use crate::Globals;
use crate::parse::parse_starlark;
use crate::types::ModuleError;

const PURE_BUILTINS: &[&str] = &[
    "Label",
    "aspect",
    "depset",
    "module_extension",
    "provider",
    "repository_rule",
    "rule",
    "select",
    "struct",
    "tag_class",
];

const PURE_MODULES: &[&str] = &["attr"];

#[derive(Default)]
struct Calls {
    builtins: BTreeSet<String>,
    other: bool,
}

#[inline]
pub fn globals(source: &str) -> Result<Globals, ModuleError> {
    let ast = parse_starlark(source)?;
    let mut globals = Globals::default();
    for load in ast.loads() {
        for (local, symbol) in load.symbols {
            let _unused1 = globals.loads.insert(
                local.to_owned(),
                (load.module_id.to_owned(), symbol.to_owned()),
            );
        }
    }
    let statements = match ast.statement().node {
        StmtP::Statements(ref statements) => statements.iter().collect(),
        _ => vec![ast.statement()],
    };
    let mut calling = Vec::new();
    for statement in statements {
        let mut reads = BTreeSet::new();
        let mut calls = Calls::default();
        let defines = match statement.node {
            StmtP::Load(_) => continue,
            StmtP::Def(ref def) => {
                statement_names(statement, &mut reads, &mut Calls::default());
                for param in &def.params {
                    param.visit_expr(|expr| expr_names(expr, &mut reads, &mut calls));
                }
                BTreeSet::from([def.name.node.ident.clone()])
            }
            StmtP::Assign(ref assign) if plain_target(&assign.lhs) => {
                let mut defines = BTreeSet::new();
                target_names(&assign.lhs, &mut defines, &mut calls);
                statement.visit_expr(|expr| expr_names(expr, &mut reads, &mut calls));
                defines
            }
            _ => {
                statement_names(statement, &mut reads, &mut calls);
                reads.clone()
            }
        };
        for name in &defines {
            globals
                .reads
                .entry(name.clone())
                .or_default()
                .extend(reads.iter().cloned());
        }
        if calls.other || !calls.builtins.is_empty() {
            reads.extend(defines);
            calling.push((reads, calls));
        }
    }
    let mutations: Vec<BTreeSet<String>> = calling
        .into_iter()
        .filter(|entry| {
            let calls = &entry.1;
            calls.other
                || calls.builtins.iter().any(|name| {
                    globals.loads.contains_key(name) || globals.reads.contains_key(name)
                })
        })
        .map(|(reads, _)| reads)
        .collect();
    loop {
        let mut grew = false;
        for names in &mutations {
            for global in globals.reached(names) {
                let reads = globals.reads.entry(global).or_default();
                let before = reads.len();
                reads.extend(names.iter().cloned());
                grew |= reads.len() > before;
            }
        }
        if !grew {
            return Ok(globals);
        }
    }
}

fn plain_target(target: &AstAssignTarget) -> bool {
    match target.node {
        AssignTargetP::Identifier(_) => true,
        AssignTargetP::Tuple(ref targets) => targets.iter().all(plain_target),
        AssignTargetP::Index(_) | AssignTargetP::Dot(..) => false,
    }
}

fn target_names(target: &AstAssignTarget, names: &mut BTreeSet<String>, calls: &mut Calls) {
    match target.node {
        AssignTargetP::Identifier(ref ident) => {
            let _unused2 = names.insert(ident.node.ident.clone());
        }
        AssignTargetP::Tuple(ref targets) => {
            for child in targets {
                target_names(child, names, calls);
            }
        }
        AssignTargetP::Index(_) | AssignTargetP::Dot(..) => {
            target.visit_expr(|expr| expr_names(expr, names, calls));
        }
    }
}

fn statement_names(statement: &AstStmt, names: &mut BTreeSet<String>, calls: &mut Calls) {
    match statement.node {
        StmtP::Assign(ref assign) => target_names(&assign.lhs, names, calls),
        StmtP::AssignModify(ref target, _, _) => target_names(target, names, calls),
        StmtP::For(ref each) => target_names(&each.var, names, calls),
        StmtP::Def(ref def) => {
            let _unused3 = names.insert(def.name.node.ident.clone());
        }
        StmtP::Statements(_)
        | StmtP::Expression(_)
        | StmtP::If(..)
        | StmtP::IfElse(..)
        | StmtP::Return(_)
        | StmtP::Break
        | StmtP::Continue
        | StmtP::Pass
        | StmtP::Load(_) => {}
    }
    statement.visit_children(|child| match child {
        Visit::Stmt(nested) => statement_names(nested, names, calls),
        Visit::Expr(expr) => expr_names(expr, names, calls),
    });
}

fn pure_builtin(callee: &AstExpr) -> Option<&str> {
    let (name, known) = match callee.node {
        ExprP::Identifier(ref ident) => (ident.node.ident.as_str(), PURE_BUILTINS),
        ExprP::Dot(ref base, _) => match base.node {
            ExprP::Identifier(ref ident) => (ident.node.ident.as_str(), PURE_MODULES),
            _ => return None,
        },
        _ => return None,
    };
    known.contains(&name).then_some(name)
}

fn string_method(callee: &AstExpr) -> bool {
    matches!(&callee.node, ExprP::Dot(base, _) if matches!(base.node, ExprP::Literal(AstLiteral::String(_))))
}

fn expr_names(expr: &AstExpr, names: &mut BTreeSet<String>, calls: &mut Calls) {
    match expr.node {
        ExprP::Identifier(ref ident) => {
            let _unused4 = names.insert(ident.node.ident.clone());
        }
        ExprP::Call(ref callee, _) if string_method(callee) => {}
        ExprP::Call(ref callee, _) => match pure_builtin(callee) {
            Some(name) => {
                let _unused5 = calls.builtins.insert(name.to_owned());
            }
            None => calls.other = true,
        },
        _ => {}
    }
    expr.visit_expr(|child| expr_names(child, names, calls));
}
