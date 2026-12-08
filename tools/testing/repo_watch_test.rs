//! Repository rules and module extensions watch every label file they consume.

extern crate alloc;

#[cfg(test)]
mod tests {

    use alloc::collections::{BTreeMap, BTreeSet};
    use core::{iter, ptr};
    use starlark_syntax::syntax::ast::{
        ArgumentP, AssignTargetP, AstArgument, AstAssignTarget, AstExpr, AstLiteral, AstStmt,
        BinOp, ClauseP, ExprP, ParameterP, StmtP,
    };
    use starlark_syntax::syntax::uniplate::Visit;
    use starlark_syntax::syntax::{AstModule, Dialect};
    use std::fs;
    use std::path::Path;

    const CASES: [Case; 25] = [
        Case {
            body: "    rctx.execute([rctx.path(rctx.attr.tool)])\n",
            extra: &[],
            flagged: true,
            name: "an attribute run by execute",
        },
        Case {
            body: "    rctx.watch(rctx.attr.tool)\n    rctx.execute([rctx.path(rctx.attr.tool)])\n",
            extra: &[],
            flagged: false,
            name: "an attribute watched before it runs",
        },
        Case {
            body: "    tool = rctx.path(rctx.attr.tool)\n    rctx.watch(tool)\n    rctx.execute([tool])\n",
            extra: &[],
            flagged: false,
            name: "a bound path watched by name",
        },
        Case {
            body: "    tool = rctx.path(rctx.attr.tool)\n    rctx.execute([tool])\n",
            extra: &[],
            flagged: true,
            name: "a bound path never watched",
        },
        Case {
            body: "    rctx.read(Label(\"//x:s.py\"))\n    rctx.execute([rctx.path(Label(\"//x:s.py\"))])\n",
            extra: &[],
            flagged: false,
            name: "a label read before it runs",
        },
        Case {
            body: "    rctx.read(Label(\"//x:s.py\"), watch = \"no\")\n    rctx.execute([rctx.path(Label(\"//x:s.py\"))])\n",
            extra: &[],
            flagged: true,
            name: "a label read with watch no",
        },
        Case {
            body: "    rctx.execute([Label(\"//x:s.py\")])\n",
            extra: &[],
            flagged: true,
            name: "a label passed straight to execute",
        },
        Case {
            body: "    rctx.symlink(Label(\"//x:s.py\"), \"s.py\")\n",
            extra: &[],
            flagged: true,
            name: "a label symlinked",
        },
        Case {
            body: "    rctx.execute([rctx.path(\"bin/tool\")])\n    rctx.symlink(\"a\", \"b\")\n",
            extra: &[],
            flagged: false,
            name: "a string path",
        },
        Case {
            body: "    rctx.execute([\"echo\", str(Label(\"//x:s.py\"))])\n",
            extra: &[],
            flagged: false,
            name: "a stringified label",
        },
        Case {
            body: "    root = rctx.path(Label(\"//:MODULE.bazel\")).dirname\n    rctx.symlink(root, \"root\")\n",
            extra: &[],
            flagged: false,
            name: "a directory anchor",
        },
        Case {
            body: "    anchor = rctx.path(rctx.attr.tool)\n    rctx.symlink(anchor.dirname, \"root\")\n",
            extra: &[],
            flagged: false,
            name: "a bound path used for its directory",
        },
        Case {
            body: "    for tool in rctx.attr.tools:\n        rctx.execute([rctx.path(tool)])\n",
            extra: &[],
            flagged: true,
            name: "a label list element",
        },
        Case {
            body: "    for tool, name in rctx.attr.keyed.items():\n        rctx.execute([rctx.path(tool)])\n",
            extra: &[],
            flagged: true,
            name: "a label key of a label keyed dict",
        },
        Case {
            body: "    for tool, name in rctx.attr.keyed.items():\n        rctx.execute([name])\n",
            extra: &[],
            flagged: false,
            name: "a string value of a label keyed dict",
        },
        Case {
            body: "    for name, tool in rctx.attr.valued.items():\n        rctx.execute([rctx.path(tool)])\n",
            extra: &[],
            flagged: true,
            name: "a label value of a label valued dict",
        },
        Case {
            body: "    for tool in rctx.attr.valued.values():\n        rctx.execute([rctx.path(tool)])\n",
            extra: &[],
            flagged: true,
            name: "the values of a label valued dict",
        },
        Case {
            body: "    for name in rctx.attr.valued:\n        rctx.execute([name])\n",
            extra: &[],
            flagged: false,
            name: "a string key of a label valued dict",
        },
        Case {
            body: "    rctx.execute([rctx.path(_S.script)])\n\n_S = struct(script = Label(\"//x:s.py\"))\n",
            extra: &[],
            flagged: true,
            name: "a struct field label",
        },
        Case {
            body: "    rctx.execute([_S.tool])\n\n_S = struct(tool = \"bin/tool\")\n",
            extra: &[],
            flagged: false,
            name: "a struct field named like a rule attribute",
        },
        Case {
            body: "    _run(rctx, rctx.attr.tool)\n\ndef _run(rctx, script):\n    rctx.execute([rctx.path(script)])\n",
            extra: &[],
            flagged: true,
            name: "a helper's parameter",
        },
        Case {
            body: "    rctx.execute([rctx.path(_script())])\n\ndef _script():\n    return Label(\"//x:s.py\")\n",
            extra: &[],
            flagged: true,
            name: "a helper returning a label",
        },
        Case {
            body: "    rctx.execute([rctx.path(SCRIPT)])\n",
            extra: &[("lib.bzl", "SCRIPT = Label(\"//x:s.py\")\n")],
            flagged: true,
            name: "a loaded label constant",
        },
        Case {
            body: "    run(rctx, rctx.attr.tool)\n",
            extra: &[(
                "lib.bzl",
                "def run(rctx, script):\n    rctx.execute([rctx.path(script)])\n",
            )],
            flagged: true,
            name: "a loaded helper",
        },
        Case {
            body: "    run(rctx, \"bin/tool\")\n",
            extra: &[(
                "lib.bzl",
                "def run(rctx, script):\n    rctx.execute([rctx.path(script)])\n",
            )],
            flagged: false,
            name: "a loaded helper given a string",
        },
    ];

    const CONTAINER_CALLS: [&str; 7] = [
        "dict", "list", "reversed", "sorted", "struct", "tuple", "zip",
    ];

    const DERIVED_LABEL_METHODS: [&str; 2] = ["relative", "same_package_label"];

    const ELEMENT_METHODS: [&str; 3] = ["get", "items", "pop"];

    const SKIPPED_DIRS: [&str; 2] = ["fixtures", "testdata"];

    const TEXT_METHODS: [&str; 8] = [
        "format",
        "join",
        "lower",
        "removeprefix",
        "removesuffix",
        "replace",
        "strip",
        "upper",
    ];

    const WATCHING_METHODS: [&str; 3] = ["read", "watch", "watch_tree"];

    #[derive(Default)]
    struct Attrs {
        fields: BTreeMap<String, Kind>,
        repository: BTreeMap<String, Kind>,
    }

    struct Case {
        body: &'static str,
        extra: &'static [(&'static str, &'static str)],
        flagged: bool,
        name: &'static str,
    }

    struct Consumed {
        key: String,
        line: usize,
    }

    #[derive(Default)]
    struct Facts {
        label_returns: BTreeSet<usize>,
        tainted_globals: BTreeSet<(usize, String)>,
        tainted_params: BTreeSet<(usize, String)>,
    }

    struct Function<'ast> {
        body: &'ast AstStmt,
        file: usize,
        params: Vec<(String, Option<&'ast AstExpr>)>,
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Kind {
        Keys,
        Plain,
        Values,
    }

    struct Program<'ast> {
        attrs: Attrs,
        facts: Facts,
        files: BTreeMap<String, usize>,
        functions: Vec<Function<'ast>>,
        sources: Vec<Source<'ast>>,
    }

    impl<'ast> Program<'ast> {
        fn attr_entries(
            &self,
            file: usize,
            attrs: &'ast AstExpr,
            out: &mut BTreeMap<String, Kind>,
        ) {
            if let ExprP::Dict(ref entries) = attrs.node {
                for entry in entries {
                    if let Some(name) = string_literal(&entry.0)
                        && let Some(kind) = label_attr_kind(&entry.1)
                    {
                        record(out, name, kind);
                    }
                }
            }
            if let ExprP::Identifier(ref ident) = attrs.node
                && let Some((owner, value)) = self.global(file, &ident.node.ident)
            {
                self.attr_entries(owner, value, out);
            }
            if let ExprP::Op(ref left, _, ref right) = attrs.node {
                self.attr_entries(file, left, out);
                self.attr_entries(file, right, out);
            }
            if let ExprP::Call(ref callee, ref args) = attrs.node
                && is_identifier(callee, "dict")
            {
                for arg in &args.args {
                    match arg.node {
                        ArgumentP::Named(ref key, ref value) => {
                            if let Some(kind) = label_attr_kind(value) {
                                record(out, &key.node, kind);
                            }
                        }
                        ArgumentP::Positional(ref value) | ArgumentP::KwArgs(ref value) => {
                            self.attr_entries(file, value, out);
                        }
                        ArgumentP::Args(_) => {}
                    }
                }
            }
        }

        fn function(&self, file: usize, name: &str) -> Option<usize> {
            let source = self.sources.get(file)?;
            if let Some(&index) = source.defs.get(name) {
                return Some(index);
            }
            let load = source.loads.get(name)?;
            self.function(*self.files.get(&load.0)?, &load.1)
        }

        fn global(&self, file: usize, name: &str) -> Option<(usize, &'ast AstExpr)> {
            let source = self.sources.get(file)?;
            if let Some(global) = source.globals.iter().find(|global| global.0 == name) {
                return Some((file, global.1));
            }
            let load = source.loads.get(name)?;
            self.global(*self.files.get(&load.0)?, &load.1)
        }

        fn global_tainted(&self, file: usize, name: &str) -> bool {
            if self
                .facts
                .tainted_globals
                .contains(&(file, name.to_owned()))
            {
                return true;
            }
            let Some(source) = self.sources.get(file) else {
                return false;
            };
            if source.globals.iter().any(|global| global.0 == name) {
                return false;
            }
            source.loads.get(name).is_some_and(|load| {
                self.files
                    .get(&load.0)
                    .is_some_and(|&index| self.global_tainted(index, &load.1))
            })
        }

        fn label_attrs(&self) -> Attrs {
            let mut out = Attrs::default();
            for (file, source) in self.sources.iter().enumerate() {
                all_exprs(source.module.statement(), &mut |expr| {
                    let ExprP::Call(ref callee, ref args) = expr.node else {
                        return;
                    };
                    let ExprP::Identifier(ref owner) = callee.node else {
                        return;
                    };
                    for arg in &args.args {
                        if let ArgumentP::Named(ref key, ref value) = arg.node {
                            match (owner.node.ident.as_str(), key.node.as_str()) {
                                ("repository_rule", "attrs") => {
                                    self.attr_entries(file, value, &mut out.repository);
                                }
                                ("tag_class", "attrs") => {
                                    self.attr_entries(file, value, &mut out.fields);
                                }
                                ("struct", name) if is_label_call(value) => {
                                    record(&mut out.fields, name, Kind::Plain);
                                }
                                _ => {}
                            }
                        }
                    }
                });
            }
            out
        }

        fn locals(&self, index: usize) -> BTreeSet<String> {
            let Some(function) = self.functions.get(index) else {
                return BTreeSet::new();
            };
            let outer = Scope {
                file: function.file,
                locals: BTreeSet::new(),
                program: self,
            };
            let mut scope = Scope {
                file: function.file,
                locals: function
                    .params
                    .iter()
                    .filter(|&&(ref name, default)| {
                        self.facts.tainted_params.contains(&(index, name.clone()))
                            || default.is_some_and(|value| outer.is_label(value))
                    })
                    .map(|param| param.0.clone())
                    .collect(),
                program: self,
            };
            loop {
                let before = scope.locals.len();
                let mut found = Vec::new();
                visit_stmts(function.body, &mut |stmt| {
                    if let StmtP::Assign(ref assign) = stmt.node
                        && scope.is_label(&assign.rhs)
                    {
                        assigned_names(&assign.lhs, &mut found);
                    }
                    if let StmtP::AssignModify(ref target, _, ref rhs) = stmt.node
                        && scope.is_label(rhs)
                    {
                        assigned_names(target, &mut found);
                    }
                    if let StmtP::For(ref each) = stmt.node {
                        scope.bind(&each.var, &each.over, &mut found);
                    }
                });
                stmt_exprs(function.body, &mut |expr| {
                    if let ExprP::ListComprehension(_, ref first, ref rest)
                    | ExprP::DictComprehension(_, ref first, ref rest) = expr.node
                    {
                        let more = rest.iter().filter_map(|clause| match *clause {
                            ClauseP::For(ref each) => Some(each),
                            ClauseP::If(_) => None,
                        });
                        for clause in iter::once(&**first).chain(more) {
                            scope.bind(&clause.var, &clause.over, &mut found);
                        }
                    }
                });
                scope.locals.extend(found);
                if scope.locals.len() == before {
                    return scope.locals;
                }
            }
        }

        fn new(modules: &'ast [(String, AstModule)]) -> Self {
            let mut program = Program {
                attrs: Attrs::default(),
                facts: Facts::default(),
                files: BTreeMap::new(),
                functions: Vec::new(),
                sources: Vec::new(),
            };
            for (index, entry) in modules.iter().enumerate() {
                let path = &entry.0;
                let _known_file = program.files.insert(path.clone(), index);
                let mut source = Source {
                    defs: BTreeMap::new(),
                    globals: Vec::new(),
                    loads: BTreeMap::new(),
                    module: &entry.1,
                    path: path.clone(),
                };
                for stmt in statements(entry.1.statement()) {
                    if let StmtP::Def(ref def) = stmt.node {
                        let params = def
                            .params
                            .iter()
                            .filter_map(|param| match param.node {
                                ParameterP::Normal(ref ident, _, ref default) => {
                                    Some((ident.node.ident.clone(), default.as_deref()))
                                }
                                ParameterP::Args(ref ident, _)
                                | ParameterP::KwArgs(ref ident, _) => {
                                    Some((ident.node.ident.clone(), None))
                                }
                                ParameterP::NoArgs | ParameterP::Slash => None,
                            })
                            .collect();
                        let _known_def = source
                            .defs
                            .insert(def.name.node.ident.clone(), program.functions.len());
                        program.functions.push(Function {
                            body: &def.body,
                            file: index,
                            params,
                        });
                    }
                    if let StmtP::Assign(ref assign) = stmt.node {
                        let mut names = Vec::new();
                        assigned_names(&assign.lhs, &mut names);
                        for name in names {
                            source.globals.push((name, &assign.rhs));
                        }
                    }
                    if let StmtP::Load(ref load) = stmt.node
                        && let Some(target) = resolve_load(&load.module.node, path)
                    {
                        for arg in &load.args {
                            let _known_load = source.loads.insert(
                                arg.local.node.ident.clone(),
                                (target.clone(), arg.their.node.clone()),
                            );
                        }
                    }
                }
                program.sources.push(source);
            }
            program.attrs = program.label_attrs();
            program.solve();
            program
        }

        fn solve(&mut self) {
            loop {
                let mut facts = Facts::default();
                for (file, source) in self.sources.iter().enumerate() {
                    let scope = Scope {
                        file,
                        locals: BTreeSet::new(),
                        program: self,
                    };
                    for &(ref name, value) in &source.globals {
                        if scope.is_label(value) {
                            let _new = facts.tainted_globals.insert((file, name.clone()));
                        }
                        visit_exprs(value, &mut |expr| scope.taint_call(expr, &mut facts));
                    }
                }
                for (index, function) in self.functions.iter().enumerate() {
                    let scope = Scope {
                        file: function.file,
                        locals: self.locals(index),
                        program: self,
                    };
                    stmt_exprs(function.body, &mut |expr| {
                        scope.taint_call(expr, &mut facts);
                    });
                    visit_stmts(function.body, &mut |stmt| {
                        if let StmtP::Return(Some(ref value)) = stmt.node
                            && scope.is_label(value)
                        {
                            let _new = facts.label_returns.insert(index);
                        }
                    });
                }
                let grew = !facts.tainted_globals.is_subset(&self.facts.tainted_globals)
                    || !facts.tainted_params.is_subset(&self.facts.tainted_params)
                    || !facts.label_returns.is_subset(&self.facts.label_returns);
                self.facts.tainted_globals.extend(facts.tainted_globals);
                self.facts.tainted_params.extend(facts.tainted_params);
                self.facts.label_returns.extend(facts.label_returns);
                if !grew {
                    return;
                }
            }
        }

        fn unwatched(&self) -> Vec<String> {
            let mut found = Vec::new();
            for (index, function) in self.functions.iter().enumerate() {
                let Some(source) = self.sources.get(function.file) else {
                    continue;
                };
                let scope = Scope {
                    file: function.file,
                    locals: self.locals(index),
                    program: self,
                };
                let mut uses = Uses::default();
                visit_stmts(function.body, &mut |stmt| {
                    if let StmtP::Assign(ref assign) = stmt.node
                        && let AssignTargetP::Identifier(ref ident) = assign.lhs.node
                        && let Some(label) = scope.path_of_label(&assign.rhs)
                    {
                        let _bound = uses.path_vars.insert(ident.node.ident.clone(), text(label));
                    }
                });
                visit_stmts(function.body, &mut |stmt| {
                    if matches!(stmt.node, StmtP::Def(_)) {
                        return;
                    }
                    let bound_path = if let StmtP::Assign(ref assign) = stmt.node
                        && matches!(assign.lhs.node, AssignTargetP::Identifier(_))
                        && scope.path_of_label(&assign.rhs).is_some()
                    {
                        Some(&assign.rhs)
                    } else {
                        None
                    };
                    direct_exprs(stmt, &mut |expr| {
                        if bound_path.is_some_and(|bound| ptr::eq(bound, expr)) {
                            if let ExprP::Call(_, ref args) = expr.node {
                                for arg in &args.args {
                                    scope.uses(arg.expr(), false, source.module, &mut uses);
                                }
                            }
                        } else {
                            scope.uses(expr, false, source.module, &mut uses);
                        }
                    });
                });
                for consumed in uses.consumed {
                    if !uses.watched.contains(&consumed.key) {
                        found.push(format!(
                            "{}:{}: consumes {} without watching or reading it",
                            source.path, consumed.line, consumed.key
                        ));
                    }
                }
            }
            found.sort();
            found.dedup();
            found
        }
    }

    struct Scope<'prog, 'ast> {
        file: usize,
        locals: BTreeSet<String>,
        program: &'prog Program<'ast>,
    }

    impl Scope<'_, '_> {
        fn attr(&self, expr: &AstExpr) -> Option<Kind> {
            let ExprP::Dot(ref receiver, ref name) = expr.node else {
                return None;
            };
            if is_identifier(receiver, "attr") {
                return None;
            }
            let table = if matches!(receiver.node, ExprP::Dot(_, ref field) if field.node == "attr")
            {
                &self.program.attrs.repository
            } else {
                &self.program.attrs.fields
            };
            table.get(&name.node).copied()
        }

        fn bind(&self, target: &AstAssignTarget, over: &AstExpr, found: &mut Vec<String>) {
            if !self.is_label(over) || self.kind(over) == Kind::Values {
                return;
            }
            let split = if let ExprP::Call(ref callee, _) = over.node
                && let ExprP::Dot(ref receiver, ref method) = callee.node
                && method.node == "items"
            {
                self.kind(receiver)
            } else {
                Kind::Plain
            };
            let parts = if let AssignTargetP::Tuple(ref parts) = target.node {
                parts.as_slice()
            } else {
                &[]
            };
            match (split, parts.first(), parts.get(1), parts.len()) {
                (Kind::Keys, Some(key), _, 2) => assigned_names(key, found),
                (Kind::Values, _, Some(value), 2) => assigned_names(value, found),
                _ => assigned_names(target, found),
            }
        }

        fn call_is_label(&self, callee: &AstExpr, args: &[AstArgument]) -> bool {
            if let ExprP::Identifier(ref ident) = callee.node {
                return match ident.node.ident.as_str() {
                    "Label" => true,
                    "getattr" => args.get(1).is_some_and(|arg| {
                        string_literal(arg.expr()).is_some_and(|name| {
                            self.program.attrs.fields.contains_key(name)
                                || self.program.attrs.repository.contains_key(name)
                        })
                    }),
                    name if CONTAINER_CALLS.contains(&name) => {
                        args.iter().any(|arg| self.is_label(arg.expr()))
                    }
                    name => self
                        .program
                        .function(self.file, name)
                        .is_some_and(|index| self.program.facts.label_returns.contains(&index)),
                };
            }
            let ExprP::Dot(ref receiver, ref method) = callee.node else {
                return false;
            };
            match method.node.as_str() {
                "keys" => self.is_label(receiver) && self.kind(receiver) != Kind::Values,
                "values" => self.is_label(receiver) && self.kind(receiver) != Kind::Keys,
                other => {
                    (DERIVED_LABEL_METHODS.contains(&other) || ELEMENT_METHODS.contains(&other))
                        && self.is_label(receiver)
                }
            }
        }

        fn is_label(&self, expr: &AstExpr) -> bool {
            match expr.node {
                ExprP::Call(ref callee, ref args) => self.call_is_label(callee, &args.args),
                ExprP::Dot(..) => self.attr(expr).is_some(),
                ExprP::Identifier(ref ident) => {
                    self.locals.contains(&ident.node.ident)
                        || self.program.global_tainted(self.file, &ident.node.ident)
                }
                ExprP::Index(ref pair) => self.is_label(&pair.0),
                ExprP::Slice(ref base, ..) => self.is_label(base),
                ExprP::List(ref items) | ExprP::Tuple(ref items) => {
                    items.iter().any(|item| self.is_label(item))
                }
                ExprP::Dict(ref entries) => entries
                    .iter()
                    .any(|entry| self.is_label(&entry.0) || self.is_label(&entry.1)),
                ExprP::ListComprehension(ref item, ..) => self.is_label(item),
                ExprP::DictComprehension(ref pair, ..) => {
                    self.is_label(&pair.0) || self.is_label(&pair.1)
                }
                ExprP::If(ref branches) => self.is_label(&branches.1) || self.is_label(&branches.2),
                ExprP::Op(ref left, BinOp::Add | BinOp::Or | BinOp::And, ref right) => {
                    !is_text(expr) && (self.is_label(left) || self.is_label(right))
                }
                ExprP::Op(..)
                | ExprP::Index2(_)
                | ExprP::Lambda(_)
                | ExprP::Literal(_)
                | ExprP::Not(_)
                | ExprP::Minus(_)
                | ExprP::Plus(_)
                | ExprP::BitNot(_)
                | ExprP::FString(_) => false,
            }
        }

        fn kind(&self, expr: &AstExpr) -> Kind {
            self.attr(expr).unwrap_or(Kind::Plain)
        }

        fn labels_in(&self, expr: &AstExpr, module: &AstModule, uses: &mut Uses) {
            if let ExprP::Call(ref callee, _) = expr.node
                && is_identifier(callee, "str")
            {
                return;
            }
            let container = matches!(
                expr.node,
                ExprP::List(_) | ExprP::Tuple(_) | ExprP::Op(..) | ExprP::If(_)
            );
            if self.is_label(expr) && !container {
                consume(expr, module, uses);
                return;
            }
            expr.visit_expr(|child| self.labels_in(child, module, uses));
        }

        fn path_of_label<'node>(&self, expr: &'node AstExpr) -> Option<&'node AstExpr> {
            let (method, args) = method_call(expr)?;
            if method != "path" {
                return None;
            }
            first_argument(args, "path").filter(|arg| self.is_label(arg))
        }

        fn taint_call(&self, expr: &AstExpr, facts: &mut Facts) {
            let ExprP::Call(ref callee, ref args) = expr.node else {
                return;
            };
            let ExprP::Identifier(ref ident) = callee.node else {
                return;
            };
            let Some(index) = self.program.function(self.file, &ident.node.ident) else {
                return;
            };
            let Some(function) = self.program.functions.get(index) else {
                return;
            };
            let mut positional = function.params.iter();
            for arg in &args.args {
                let param = match arg.node {
                    ArgumentP::Positional(_) => positional.next().map(|param| param.0.clone()),
                    ArgumentP::Named(ref key, _) => Some(key.node.clone()),
                    ArgumentP::Args(_) | ArgumentP::KwArgs(_) => None,
                };
                if let Some(name) = param
                    && self.is_label(arg.expr())
                {
                    let _new = facts.tainted_params.insert((index, name));
                }
            }
        }

        fn uses(&self, expr: &AstExpr, under_dirname: bool, module: &AstModule, uses: &mut Uses) {
            if let ExprP::Dot(ref receiver, ref name) = expr.node
                && name.node == "dirname"
            {
                self.uses(receiver, true, module, uses);
                return;
            }
            if let ExprP::Identifier(ref ident) = expr.node
                && !under_dirname
                && let Some(label) = uses.path_vars.get(&ident.node.ident)
            {
                uses.consumed.push(Consumed {
                    key: label.clone(),
                    line: line(module, expr),
                });
            }
            if let Some((method, args)) = method_call(expr) {
                match method {
                    "path" => {
                        if let Some(label) = self.path_of_label(expr)
                            && !under_dirname
                        {
                            consume(label, module, uses);
                        }
                    }
                    "execute" => {
                        if let Some(argv) = first_argument(args, "arguments") {
                            self.labels_in(argv, module, uses);
                        }
                    }
                    "symlink" => {
                        if let Some(target) = first_argument(args, "target")
                            && self.is_label(target)
                        {
                            consume(target, module, uses);
                        }
                    }
                    name if WATCHING_METHODS.contains(&name)
                        && !(name == "read" && reads_unwatched(args)) =>
                    {
                        if let Some(watched) = first_argument(args, "path") {
                            let watched_path = self.path_of_label(watched).map(text);
                            let bound = if let ExprP::Identifier(ref ident) = watched.node {
                                uses.path_vars.get(&ident.node.ident).cloned()
                            } else {
                                None
                            };
                            uses.watched.extend(
                                [Some(text(watched)), watched_path, bound]
                                    .into_iter()
                                    .flatten(),
                            );
                        }
                    }
                    _ => {}
                }
            }
            expr.visit_expr(|child| self.uses(child, false, module, uses));
        }
    }

    struct Source<'ast> {
        defs: BTreeMap<String, usize>,
        globals: Vec<(String, &'ast AstExpr)>,
        loads: BTreeMap<String, (String, String)>,
        module: &'ast AstModule,
        path: String,
    }

    #[derive(Default)]
    struct Uses {
        consumed: Vec<Consumed>,
        path_vars: BTreeMap<String, String>,
        watched: BTreeSet<String>,
    }

    fn all_exprs<'ast>(stmt: &'ast AstStmt, visit: &mut impl FnMut(&'ast AstExpr)) {
        direct_exprs(stmt, &mut |expr| visit_exprs(expr, visit));
        stmt.visit_stmt(|child| all_exprs(child, visit));
    }

    fn assigned_names(target: &AstAssignTarget, out: &mut Vec<String>) {
        match target.node {
            AssignTargetP::Identifier(ref ident) => out.push(ident.node.ident.clone()),
            AssignTargetP::Tuple(ref items) => {
                for item in items {
                    assigned_names(item, out);
                }
            }
            AssignTargetP::Index(_) | AssignTargetP::Dot(..) => {}
        }
    }

    fn bzl_files(root: &Path, rel: &str, out: &mut BTreeMap<String, String>) {
        let dir = root.join(rel);
        let entries =
            fs::read_dir(&dir).unwrap_or_else(|error| panic!("{}: {error}", dir.display()));
        for item in entries {
            let entry = item.unwrap_or_else(|error| panic!("{}: {error}", dir.display()));
            let name = entry.file_name().to_string_lossy().into_owned();
            let kind = entry
                .file_type()
                .unwrap_or_else(|error| panic!("{name}: {error}"));
            let path = if rel.is_empty() {
                name.clone()
            } else {
                format!("{rel}/{name}")
            };
            let descend = kind.is_dir()
                && !name.starts_with('.')
                && !name.starts_with("bazel-")
                && !SKIPPED_DIRS.contains(&name.as_str());
            if descend {
                bzl_files(root, &path, out);
            }
            let bzl = !kind.is_dir()
                && Path::new(&name)
                    .extension()
                    .is_some_and(|extension| extension == "bzl");
            if bzl {
                let text = fs::read_to_string(entry.path())
                    .unwrap_or_else(|error| panic!("{path}: {error}"));
                let _known = out.insert(path, text);
            }
        }
    }

    fn consume(label: &AstExpr, module: &AstModule, uses: &mut Uses) {
        uses.consumed.push(Consumed {
            key: text(label),
            line: line(module, label),
        });
    }

    fn dialect() -> Dialect {
        Dialect {
            enable_keyword_only_arguments: true,
            ..Dialect::Standard
        }
    }

    fn direct_exprs<'ast>(stmt: &'ast AstStmt, visit: &mut impl FnMut(&'ast AstExpr)) {
        stmt.visit_children(|child| {
            if let Visit::Expr(expr) = child {
                visit(expr);
            }
        });
    }

    #[test]
    fn every_label_file_a_repository_rule_consumes_is_watched() {
        let root = dx_testing::rules_dx_source().unwrap();
        let mut files = BTreeMap::new();
        bzl_files(&root, "", &mut files);
        let found = unwatched(&files);
        assert!(
            found.is_empty(),
            "a repository rule or module extension passes a label file to path(), execute() or symlink() without watch() or read() on it, so editing the file does not refetch the repository:\n{}",
            found.join("\n")
        );
    }

    fn first_argument<'args>(args: &'args [AstArgument], name: &str) -> Option<&'args AstExpr> {
        args.iter().find_map(|arg| match arg.node {
            ArgumentP::Positional(ref value) => Some(value),
            ArgumentP::Named(ref key, ref value) if key.node == name => Some(value),
            ArgumentP::Named(..) | ArgumentP::Args(_) | ArgumentP::KwArgs(_) => None,
        })
    }

    fn is_identifier(expr: &AstExpr, name: &str) -> bool {
        matches!(expr.node, ExprP::Identifier(ref ident) if ident.node.ident == name)
    }

    fn is_label_call(value: &AstExpr) -> bool {
        matches!(value.node, ExprP::Call(ref callee, _) if is_identifier(callee, "Label"))
    }

    fn is_text(expr: &AstExpr) -> bool {
        matches!(
            expr.node,
            ExprP::Literal(AstLiteral::String(_))
                | ExprP::FString(_)
                | ExprP::Op(_, BinOp::Percent, _)
        ) || matches!(expr.node, ExprP::Op(ref left, BinOp::Add, ref right) if is_text(left) || is_text(right))
            || matches!(expr.node, ExprP::Call(ref callee, _)
                if is_identifier(callee, "str")
                    || matches!(callee.node, ExprP::Dot(_, ref method) if TEXT_METHODS.contains(&method.node.as_str())))
    }

    fn label_attr_kind(value: &AstExpr) -> Option<Kind> {
        let ExprP::Call(ref callee, _) = value.node else {
            return None;
        };
        let ExprP::Dot(ref receiver, ref kind) = callee.node else {
            return None;
        };
        if !is_identifier(receiver, "attr") {
            return None;
        }
        match kind.node.as_str() {
            "label" | "label_list" => Some(Kind::Plain),
            "label_keyed_string_dict" => Some(Kind::Keys),
            "string_keyed_label_dict" => Some(Kind::Values),
            _ => None,
        }
    }

    #[test]
    fn label_files_reach_the_check_through_every_binding() {
        for case in &CASES {
            let body = case.body;
            let mut files = BTreeMap::from([
                (
                    "pkg/repos.bzl".to_owned(),
                    format!(
                        "load(\"//pkg:lib.bzl\", \"SCRIPT\", \"run\")\n\ndef _impl(rctx):\n{body}\nr = repository_rule(implementation = _impl, attrs = {{\"keyed\": attr.label_keyed_string_dict(), \"tool\": attr.label(), \"tools\": attr.label_list(), \"valued\": attr.string_keyed_label_dict()}})\n"
                    ),
                ),
                (
                    "pkg/lib.bzl".to_owned(),
                    "SCRIPT = \"s.py\"\n\ndef run(rctx, script):\n    pass\n".to_owned(),
                ),
            ]);
            for &(path, text) in case.extra {
                let _replaced = files.insert(format!("pkg/{path}"), text.to_owned());
            }
            let found = unwatched(&files);
            assert_eq!(!found.is_empty(), case.flagged, "{}: {found:?}", case.name);
        }
    }

    fn line(module: &AstModule, expr: &AstExpr) -> usize {
        module
            .file_span(expr.span)
            .resolve_span()
            .begin
            .line
            .saturating_add(1)
    }

    fn method_call(expr: &AstExpr) -> Option<(&str, &[AstArgument])> {
        let ExprP::Call(ref callee, ref args) = expr.node else {
            return None;
        };
        let ExprP::Dot(ref receiver, ref method) = callee.node else {
            return None;
        };
        matches!(receiver.node, ExprP::Identifier(_))
            .then(|| (method.node.as_str(), args.args.as_slice()))
    }

    fn parse(files: &BTreeMap<String, String>) -> Vec<(String, AstModule)> {
        files
            .iter()
            .map(|(path, source)| {
                let module = AstModule::parse(path, source.clone(), &dialect())
                    .unwrap_or_else(|error| panic!("{path}: {error}"));
                (path.clone(), module)
            })
            .collect()
    }

    fn reads_unwatched(args: &[AstArgument]) -> bool {
        args.iter().any(|arg| {
            matches!(arg.node, ArgumentP::Named(ref key, ref value) if key.node == "watch" && string_literal(value) == Some("no"))
        })
    }

    fn record(out: &mut BTreeMap<String, Kind>, name: &str, kind: Kind) {
        let merged = match out.get(name) {
            Some(&known) if known != kind => Kind::Plain,
            Some(_) | None => kind,
        };
        let _previous = out.insert(name.to_owned(), merged);
    }

    fn resolve_load(module: &str, file: &str) -> Option<String> {
        let (package, name) = module
            .strip_prefix(':')
            .map(|name| (file.rsplit_once('/').map_or("", |pair| pair.0), name))
            .or_else(|| {
                module
                    .strip_prefix("@rules_dx//")
                    .or_else(|| module.strip_prefix("//"))?
                    .split_once(':')
            })?;
        Some(if package.is_empty() {
            name.to_owned()
        } else {
            format!("{package}/{name}")
        })
    }

    fn statements(stmt: &AstStmt) -> Vec<&AstStmt> {
        if let StmtP::Statements(ref items) = stmt.node {
            return items.iter().collect();
        }
        vec![stmt]
    }

    fn stmt_exprs<'ast>(stmt: &'ast AstStmt, visit: &mut impl FnMut(&'ast AstExpr)) {
        visit_stmts(stmt, &mut |inner| {
            if !matches!(inner.node, StmtP::Def(_)) {
                direct_exprs(inner, &mut |expr| visit_exprs(expr, visit));
            }
        });
    }

    fn string_literal(expr: &AstExpr) -> Option<&str> {
        let ExprP::Literal(AstLiteral::String(ref value)) = expr.node else {
            return None;
        };
        Some(value.node.as_str())
    }

    fn text(expr: &AstExpr) -> String {
        expr.node.to_string()
    }

    fn unwatched(files: &BTreeMap<String, String>) -> Vec<String> {
        let modules = parse(files);
        Program::new(&modules).unwatched()
    }

    fn visit_exprs<'ast>(expr: &'ast AstExpr, visit: &mut impl FnMut(&'ast AstExpr)) {
        visit(expr);
        expr.visit_expr(|child| visit_exprs(child, visit));
    }

    fn visit_stmts<'ast>(stmt: &'ast AstStmt, visit: &mut impl FnMut(&'ast AstStmt)) {
        visit(stmt);
        if !matches!(stmt.node, StmtP::Def(_)) {
            stmt.visit_stmt(|child| visit_stmts(child, visit));
        }
    }
}
