#[cfg(test)]
mod tests {
    use starlark_syntax::syntax::ast::{ArgumentP, AssignTargetP, AstExpr, AstStmt, ExprP, StmtP};
    use starlark_syntax::syntax::{AstModule, Dialect};

    fn identifier(expr: &AstExpr) -> Option<&str> {
        match expr.node {
            ExprP::Identifier(ref ident) => Some(ident.node.ident.as_str()),
            _ => None,
        }
    }

    fn top_level(stmt: &AstStmt) -> Vec<&AstStmt> {
        match stmt.node {
            StmtP::Statements(ref items) => items.iter().collect(),
            _ => vec![stmt],
        }
    }

    fn rule_implementation<'ast>(module: &'ast AstModule, rule: &str) -> Option<&'ast str> {
        top_level(module.statement()).into_iter().find_map(|stmt| {
            let StmtP::Assign(ref assign) = stmt.node else {
                return None;
            };
            let ExprP::Call(ref callee, ref args) = assign.rhs.node else {
                return None;
            };
            let declares = matches!(assign.lhs.node, AssignTargetP::Identifier(ref ident) if ident.node.ident == rule)
                && identifier(callee) == Some("repository_rule");
            if !declares {
                return None;
            }
            args.args.iter().find_map(|arg| match arg.node {
                ArgumentP::Named(ref key, ref value) if key.node == "implementation" => {
                    identifier(value)
                }
                _ => None,
            })
        })
    }

    fn returns_reproducible(stmt: &AstStmt) -> bool {
        let StmtP::Return(Some(ref value)) = stmt.node else {
            return false;
        };
        let ExprP::Call(ref callee, ref args) = value.node else {
            return false;
        };
        let ExprP::Dot(_, ref method) = callee.node else {
            return false;
        };
        method.node == "repo_metadata"
            && args.args.iter().any(|arg| {
                matches!(arg.node, ArgumentP::Named(ref key, ref flag)
                    if key.node == "reproducible" && identifier(flag) == Some("True"))
            })
    }

    fn marks_reproducible(source: &str) -> bool {
        let module = AstModule::parse("m4_repository.bzl", source.to_owned(), &Dialect::Standard)
            .unwrap_or_else(|error| panic!("m4_repository.bzl: {error}"));
        let Some(implementation) = rule_implementation(&module, "m4_repository") else {
            return false;
        };
        top_level(module.statement()).into_iter().any(|stmt| {
            matches!(stmt.node, StmtP::Def(ref def)
                if def.name.node.ident == implementation
                    && top_level(&def.body).into_iter().any(returns_reproducible))
        })
    }

    #[test]
    fn m4_repository_is_reproducible() {
        let path = dx_testing::env_file("DX_M4_REPOSITORY_BZL");
        assert!(
            marks_reproducible(&dx_testing::read(&path)),
            "{} must return repo_metadata(reproducible = True) from the m4_repository implementation",
            path.display()
        );
    }

    #[test]
    fn only_the_rule_implementation_returning_reproducible_counts() {
        let rule = "m4_repository = repository_rule(implementation = _impl)\n";
        for (name, body, expected) in [
            (
                "implementation returns it",
                "def _impl(ctx):\n    return ctx.repo_metadata(reproducible = True)\n",
                true,
            ),
            (
                "implementation returns nothing",
                "def _impl(ctx):\n    pass\n",
                false,
            ),
            (
                "implementation is not reproducible",
                "def _impl(ctx):\n    return ctx.repo_metadata(reproducible = False)\n",
                false,
            ),
            (
                "another function returns it",
                "def _impl(ctx):\n    pass\n\ndef _other(ctx):\n    return ctx.repo_metadata(reproducible = True)\n",
                false,
            ),
            (
                "only a comment mentions it",
                "def _impl(ctx):\n    # return ctx.repo_metadata(reproducible = True)\n    pass\n",
                false,
            ),
        ] {
            assert_eq!(
                marks_reproducible(&format!("{body}\n{rule}")),
                expected,
                "{name}"
            );
        }
    }
}
