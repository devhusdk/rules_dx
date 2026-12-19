use std::collections::{BTreeMap, BTreeSet};

use starlark_syntax::syntax::ast::{
    ArgumentP, AssignTargetP, AstAssignTarget, AstExpr, AstLiteral, AstStmt, ExprP, StmtP,
};

use crate::{ModuleError, parse_starlark};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Binding {
    Alias(String),
    Call {
        callee: String,
        implementation: Option<String>,
    },
    Def,
    Load {
        module: String,
        symbol: String,
    },
    Other,
    Str(String),
}

#[inline]
pub fn bindings(source: &str) -> Result<BTreeMap<String, Binding>, ModuleError> {
    let ast = parse_starlark(source)?;
    let mut out = BTreeMap::new();
    for load in ast.loads() {
        for (local, symbol) in load.symbols {
            let _unused1 = out.insert(
                local.to_owned(),
                Binding::Load {
                    module: load.module_id.to_owned(),
                    symbol: symbol.to_owned(),
                },
            );
        }
    }
    for statement in top_statements(ast.statement()) {
        match statement.node {
            StmtP::Def(ref def) => {
                bind(&mut out, &def.name.node.ident, &Binding::Def);
            }
            StmtP::Assign(ref assign) => match assign.lhs.node {
                AssignTargetP::Identifier(ref ident) => {
                    bind(&mut out, &ident.node.ident, &binding_of(&assign.rhs));
                }
                AssignTargetP::Tuple(_) | AssignTargetP::Index(_) | AssignTargetP::Dot(..) => {
                    let mut names = BTreeSet::new();
                    roots(&assign.lhs, &mut names);
                    for name in names {
                        bind(&mut out, &name, &Binding::Other);
                    }
                }
            },
            StmtP::AssignModify(ref target, _, _) => {
                let mut names = BTreeSet::new();
                roots(target, &mut names);
                for name in names {
                    let _unused2 = out.insert(name, Binding::Other);
                }
            }
            StmtP::Break
            | StmtP::Continue
            | StmtP::Pass
            | StmtP::Return(_)
            | StmtP::Expression(_)
            | StmtP::Statements(_)
            | StmtP::If(..)
            | StmtP::IfElse(..)
            | StmtP::For(_)
            | StmtP::Load(_) => {}
        }
    }
    Ok(out)
}

fn bind(out: &mut BTreeMap<String, Binding>, name: &str, binding: &Binding) {
    let entry = out
        .entry(name.to_owned())
        .or_insert_with(|| binding.clone());
    if *entry != *binding {
        *entry = Binding::Other;
    }
}

fn binding_of(expr: &AstExpr) -> Binding {
    match expr.node {
        ExprP::Literal(AstLiteral::String(ref literal)) => Binding::Str(literal.node.clone()),
        ExprP::Identifier(ref ident) => Binding::Alias(ident.node.ident.clone()),
        ExprP::Call(ref callee, ref args) => match callee.node {
            ExprP::Identifier(ref ident) => Binding::Call {
                callee: ident.node.ident.clone(),
                implementation: args.args.iter().find_map(|arg| match arg.node {
                    ArgumentP::Named(ref name, ref value) if name.node == "implementation" => {
                        match value.node {
                            ExprP::Identifier(ref implementation) => {
                                Some(implementation.node.ident.clone())
                            }
                            _ => None,
                        }
                    }
                    _ => None,
                }),
            },
            _ => Binding::Other,
        },
        _ => Binding::Other,
    }
}

fn top_statements(statement: &AstStmt) -> Vec<&AstStmt> {
    match statement.node {
        StmtP::Statements(ref statements) => statements.iter().collect(),
        _ => vec![statement],
    }
}

fn roots(target: &AstAssignTarget, out: &mut BTreeSet<String>) {
    match target.node {
        AssignTargetP::Identifier(ref ident) => {
            let _unused7 = out.insert(ident.node.ident.clone());
        }
        AssignTargetP::Tuple(ref targets) => {
            for child in targets {
                roots(child, out);
            }
        }
        AssignTargetP::Index(ref pair) => root_names(&pair.0, out),
        AssignTargetP::Dot(ref base, _) => root_names(base, out),
    }
}

fn root_names(expr: &AstExpr, out: &mut BTreeSet<String>) {
    match expr.node {
        ExprP::Identifier(ref ident) => {
            let _unused8 = out.insert(ident.node.ident.clone());
        }
        ExprP::Dot(ref base, _) => root_names(base, out),
        ExprP::Index(ref pair) => root_names(&pair.0, out),
        _ => names(expr, out),
    }
}

fn names(expr: &AstExpr, out: &mut BTreeSet<String>) {
    if let ExprP::Identifier(ref ident) = expr.node {
        let _unused9 = out.insert(ident.node.ident.clone());
    }
    expr.visit_expr(|child| names(child, out));
}
