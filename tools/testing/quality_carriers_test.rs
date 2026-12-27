#[cfg(test)]
mod tests {
    use dx_starlark_source::{
        all_bzl_files, parse, resolve_load, statements, string_literal, visit_exprs,
    };
    use starlark_syntax::syntax::AstModule;
    use starlark_syntax::syntax::ast::{
        ArgumentP, AssignTargetP, AstArgument, AstExpr, AstStmt, BinOp, ExprP, StmtP,
    };
    use std::collections::{BTreeMap, BTreeSet};

    const REGISTRY: &str = "core/modules/quality_members.bzl";

    const PREDICATES: &str = "core/quality/sources.bzl";

    const DOCS: &str = "tools/docs/";

    const GUARD_SUBJECT: &str = "core/quality/testdata/unregistered_subject.bzl";

    const SOURCES_PROVIDER: &str = "QualitySourcesInfo";

    const UNIVERSAL_PROVIDERS: [&str; 3] = ["DefaultInfo", "OutputGroupInfo", SOURCES_PROVIDER];

    const NOT_THE_IMPLEMENTATION: [&str; 4] = ["aspects", "attrs", "cfg", "toolchains"];

    #[derive(Clone, Copy)]
    enum Node<'ast> {
        Expr(&'ast AstExpr),
        Stmt(&'ast AstStmt),
    }

    impl<'ast> Node<'ast> {
        fn exprs(self, visit: &mut impl FnMut(&'ast AstExpr)) {
            match self {
                Node::Expr(expr) => visit_exprs(expr, visit),
                Node::Stmt(stmt) => stmt.visit_expr(|expr| visit_exprs(expr, visit)),
            }
        }

        fn mentions(self) -> BTreeSet<Mention<'ast>> {
            let mut found = BTreeSet::new();
            match self {
                Node::Expr(expr) => mentions(expr, &mut found),
                Node::Stmt(stmt) => stmt.visit_expr(|expr| mentions(expr, &mut found)),
            }
            found
        }
    }

    #[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
    enum Mention<'ast> {
        Field(&'ast str),
        Name(&'ast str),
        Text(&'ast str),
    }

    #[derive(Clone)]
    enum Global<'ast> {
        Load(Option<String>, &'ast str),
        Here(Node<'ast>),
    }

    struct Found<'ast> {
        file: String,
        name: &'ast str,
        node: Node<'ast>,
    }

    #[derive(Default)]
    struct Closure<'ast> {
        mentions: BTreeSet<Mention<'ast>>,
        nodes: Vec<Node<'ast>>,
    }

    #[derive(Default)]
    struct Recognized {
        kinds: BTreeSet<String>,
        mnemonics: BTreeSet<String>,
        providers: BTreeSet<String>,
    }

    struct Program<'ast> {
        files: BTreeMap<&'ast str, BTreeMap<&'ast str, Global<'ast>>>,
        modules: &'ast BTreeMap<String, AstModule>,
    }

    impl<'ast> Program<'ast> {
        fn new(modules: &'ast BTreeMap<String, AstModule>) -> Self {
            let files = modules
                .iter()
                .map(|(file, module)| (file.as_str(), globals(file, module)))
                .collect();
            Self { files, modules }
        }

        fn lookup(&self, file: &str, name: &str) -> Option<Found<'ast>> {
            let mut at = file.to_owned();
            let mut wanted = name.to_owned();
            loop {
                let (key, global) = self
                    .files
                    .get(at.as_str())?
                    .get_key_value(wanted.as_str())?;
                match *global {
                    Global::Here(node) => {
                        return Some(Found {
                            file: at,
                            name: key,
                            node,
                        });
                    }
                    Global::Load(ref target, symbol) => {
                        at.clone_from(target.as_ref()?);
                        symbol.clone_into(&mut wanted);
                    }
                }
            }
        }

        fn calls_through(
            &self,
            file: &str,
            name: &str,
            seen: &mut BTreeSet<(String, String)>,
            visit: &mut impl FnMut(&str, Node<'ast>),
        ) {
            let Some(found) = self.lookup(file, name) else {
                return;
            };
            if !seen.insert((found.file.clone(), found.name.to_owned())) {
                return;
            }
            visit(&found.file, found.node);
            let mut next = Vec::new();
            match found.node {
                Node::Expr(expr) => next.extend(callee(expr)),
                Node::Stmt(stmt) => returned_calls(stmt, &mut next),
            }
            for called in next {
                self.calls_through(&found.file, called, seen, visit);
            }
        }

        fn is_aspect(&self, file: &str, name: &str) -> bool {
            let mut aspect = false;
            self.calls_through(file, name, &mut BTreeSet::new(), &mut |_, node| {
                let mut called = Vec::new();
                match node {
                    Node::Expr(expr) => called.extend(callee(expr)),
                    Node::Stmt(stmt) => returned_calls(stmt, &mut called),
                }
                aspect |= called.contains(&"aspect");
            });
            aspect
        }

        fn made_rules(&self, file: &str, call: &'ast AstExpr) -> Vec<(String, &'ast AstExpr)> {
            let Some(name) = callee(call) else {
                return Vec::new();
            };
            if name == "rule" {
                return vec![(file.to_owned(), call)];
            }
            let mut made = Vec::new();
            self.calls_through(file, name, &mut BTreeSet::new(), &mut |at, node| {
                if let Node::Stmt(_) = node {
                    node.exprs(&mut |expr| {
                        if callee(expr) == Some("rule") {
                            made.push((at.to_owned(), expr));
                        }
                    });
                }
            });
            made
        }

        fn extend(&self, closure: &mut Closure<'ast>, file: &str, node: Node<'ast>) {
            let mut seen = BTreeSet::new();
            let mut todo = vec![(file.to_owned(), node)];
            while let Some((at, current)) = todo.pop() {
                closure.nodes.push(current);
                let compares_text = self.is_helper(&at);
                for mention in current.mentions() {
                    if compares_text && matches!(mention, Mention::Text(_)) {
                        continue;
                    }
                    closure.mentions.extend([mention]);
                    let Mention::Name(name) = mention else {
                        continue;
                    };
                    if let Some(Global::Load(_, symbol)) = self
                        .files
                        .get(at.as_str())
                        .and_then(|globals| globals.get(name))
                    {
                        closure.mentions.extend([Mention::Name(symbol)]);
                    }
                    if self.is_aspect(&at, name) {
                        continue;
                    }
                    if let Some(found) = self.lookup(&at, name)
                        && seen.insert((found.file.clone(), found.name))
                    {
                        closure.mentions.extend([Mention::Name(found.name)]);
                        todo.push((found.file, found.node));
                    }
                }
            }
        }

        fn literals(&self, file: &str, expr: &AstExpr, out: &mut BTreeSet<String>) {
            if let Some(text) = string_literal(expr) {
                let _new = out.insert(text.to_owned());
                return;
            }
            match expr.node {
                ExprP::List(ref items) | ExprP::Tuple(ref items) => {
                    for item in items {
                        self.literals(file, item, out);
                    }
                }
                ExprP::Dict(ref entries) => {
                    for entry in entries {
                        self.literals(file, &entry.0, out);
                    }
                }
                ExprP::Identifier(ref ident) => {
                    if let Some(Found {
                        file: at,
                        node: Node::Expr(value),
                        ..
                    }) = self.lookup(file, &ident.node.ident)
                    {
                        self.literals(&at, value, out);
                    }
                }
                _ => {}
            }
        }

        fn is_helper(&self, file: &str) -> bool {
            if file == PREDICATES || file.starts_with(DOCS) || file.ends_with("_tests.bzl") {
                return false;
            }
            self.files.get(file).is_some_and(|names| {
                names.contains_key("language_helper_admits")
                    || ["RECOGNIZER", "RECOGNIZERS"]
                        .iter()
                        .any(|name| matches!(names.get(name), Some(&Global::Here(_))))
            })
        }

        fn recognized(&self) -> Recognized {
            let mut known = Recognized::default();
            for (file, module) in self.modules {
                if !self.is_helper(file) {
                    continue;
                }
                Node::Stmt(module.statement()).exprs(&mut |expr| {
                    let ExprP::Op(ref left, op, ref right) = expr.node else {
                        return;
                    };
                    let contains = matches!(op, BinOp::In | BinOp::NotIn);
                    match left.node {
                        ExprP::Identifier(ref ident)
                            if contains && is_provider(&ident.node.ident) =>
                        {
                            let _new = known.providers.insert(ident.node.ident.clone());
                        }
                        ExprP::Dot(_, ref field) if contains && field.node.ends_with("_info") => {
                            let _new = known.providers.insert(field.node.clone());
                        }
                        ExprP::Dot(_, ref field)
                            if contains || matches!(op, BinOp::Equal | BinOp::NotEqual) =>
                        {
                            match field.node.as_str() {
                                "kind" | "rule_name" => {
                                    self.literals(file, right, &mut known.kinds);
                                }
                                "mnemonic" => self.literals(file, right, &mut known.mnemonics),
                                _ => {}
                            }
                        }
                        _ => {}
                    }
                });
            }
            known
        }

        fn source_rules(&self) -> BTreeMap<String, BTreeSet<String>> {
            let known = self.recognized();
            let mut found: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
            for (file, module) in self.modules {
                for stmt in statements(module.statement()) {
                    let Some((name, value)) = assignment(stmt) else {
                        continue;
                    };
                    let made = self.made_rules(file, value);
                    if !made.is_empty() {
                        for reason in self.reasons(&known, file, name, value, &made) {
                            let _new = found
                                .entry(file.clone())
                                .or_default()
                                .insert(format!("{name} {reason}"));
                        }
                    }
                }
            }
            found
        }

        fn reasons(
            &self,
            known: &Recognized,
            file: &str,
            name: &str,
            value: &'ast AstExpr,
            made: &[(String, &'ast AstExpr)],
        ) -> Vec<String> {
            let mut code = Closure::default();
            let mut attrs = Closure::default();
            if callee(value) != Some("rule") {
                self.extend(&mut code, file, Node::Expr(value));
                self.extend(&mut attrs, file, Node::Expr(value));
            }
            for (at, call) in made {
                for arg in arguments(call) {
                    if let ArgumentP::Named(ref key, ref given) = arg.node {
                        match key.node.as_str() {
                            "implementation" => self.extend(&mut code, at, Node::Expr(given)),
                            "attrs" => self.extend(&mut attrs, at, Node::Expr(given)),
                            _ => {}
                        }
                    }
                }
            }
            let mut reasons = Vec::new();
            if code.mentions.contains(&Mention::Name(SOURCES_PROVIDER)) {
                reasons.push(format!("returns {SOURCES_PROVIDER}"));
            }
            if known.kinds.contains(name) {
                reasons.push("is a kind a helper aspect reads".to_owned());
            }
            let takes_files = attrs.nodes.iter().any(|node| declares_files(*node));
            for mention in &code.mentions {
                match *mention {
                    Mention::Name(word) | Mention::Field(word)
                        if takes_files && known.providers.contains(word) =>
                    {
                        reasons.push(format!("takes files and handles {word}"));
                    }
                    Mention::Text(word) if known.mnemonics.contains(word) => {
                        reasons.push(format!("registers {word} actions"));
                    }
                    Mention::Name(_) | Mention::Field(_) | Mention::Text(_) => {}
                }
            }
            reasons
        }
    }

    fn arguments(call: &AstExpr) -> &[AstArgument] {
        if let ExprP::Call(_, ref args) = call.node {
            return &args.args;
        }
        &[]
    }

    fn assignment(stmt: &AstStmt) -> Option<(&str, &AstExpr)> {
        let StmtP::Assign(ref assign) = stmt.node else {
            return None;
        };
        let AssignTargetP::Identifier(ref ident) = assign.lhs.node else {
            return None;
        };
        Some((&ident.node.ident, &assign.rhs))
    }

    fn callee(expr: &AstExpr) -> Option<&str> {
        let ExprP::Call(ref called, _) = expr.node else {
            return None;
        };
        identifier(called)
    }

    fn declares_files(node: Node<'_>) -> bool {
        let mut found = false;
        let mut check = |name: &str, value: &AstExpr| {
            found |= !name.starts_with('_')
                && arguments(value).iter().any(|arg| {
                    matches!(arg.node, ArgumentP::Named(ref key, ref given)
                        if ["allow_files", "allow_single_file"].contains(&key.node.as_str())
                            && !matches!(identifier(given), Some("False" | "None")))
                });
        };
        node.exprs(&mut |expr| match expr.node {
            ExprP::Dict(ref entries) => {
                for entry in entries {
                    if let Some(name) = string_literal(&entry.0) {
                        check(name, &entry.1);
                    }
                }
            }
            ExprP::Call(..) if callee(expr) == Some("dict") => {
                for arg in arguments(expr) {
                    if let ArgumentP::Named(ref key, ref given) = arg.node {
                        check(&key.node, given);
                    }
                }
            }
            _ => {}
        });
        found
    }

    fn globals<'ast>(file: &str, module: &'ast AstModule) -> BTreeMap<&'ast str, Global<'ast>> {
        let mut found = BTreeMap::new();
        for stmt in statements(module.statement()) {
            match stmt.node {
                StmtP::Load(ref load) => {
                    let target = resolve_load(&load.module.node, file);
                    for arg in &load.args {
                        let _previous = found.insert(
                            arg.local.node.ident.as_str(),
                            Global::Load(target.clone(), arg.their.node.as_str()),
                        );
                    }
                }
                StmtP::Def(ref def) => {
                    let _previous =
                        found.insert(def.name.node.ident.as_str(), Global::Here(Node::Stmt(stmt)));
                }
                _ => {
                    if let Some((name, value)) = assignment(stmt) {
                        let _previous = found.insert(name, Global::Here(Node::Expr(value)));
                    }
                }
            }
        }
        found
    }

    fn identifier(expr: &AstExpr) -> Option<&str> {
        let ExprP::Identifier(ref ident) = expr.node else {
            return None;
        };
        Some(&ident.node.ident)
    }

    fn is_provider(name: &str) -> bool {
        name.starts_with(|first: char| first.is_ascii_uppercase())
            && name.contains(|letter: char| letter.is_ascii_lowercase())
            && !UNIVERSAL_PROVIDERS.contains(&name)
    }

    fn compared_mnemonic(expr: &AstExpr) -> Option<&AstExpr> {
        let ExprP::Op(ref left, BinOp::Equal | BinOp::NotEqual | BinOp::In | BinOp::NotIn, _) =
            expr.node
        else {
            return None;
        };
        matches!(left.node, ExprP::Dot(_, ref field) if field.node == "mnemonic").then_some(left)
    }

    fn mentions<'ast>(expr: &'ast AstExpr, out: &mut BTreeSet<Mention<'ast>>) {
        if let Some(read) = compared_mnemonic(expr) {
            mentions(read, out);
            return;
        }
        match expr.node {
            ExprP::Identifier(ref ident) => {
                let _new = out.insert(Mention::Name(&ident.node.ident));
            }
            ExprP::Dot(_, ref field) => {
                let _new = out.insert(Mention::Field(&field.node));
            }
            _ => {
                if let Some(text) = string_literal(expr) {
                    let _new = out.insert(Mention::Text(text));
                }
            }
        }
        if let (Some("rule" | "aspect"), ExprP::Call(called, args)) = (callee(expr), &expr.node) {
            mentions(called, out);
            for arg in &args.args {
                let skipped = matches!(arg.node, ArgumentP::Named(ref key, _)
                    if NOT_THE_IMPLEMENTATION.contains(&key.node.as_str()));
                if !skipped {
                    mentions(arg.expr(), out);
                }
            }
        } else {
            expr.visit_expr(|child| mentions(child, out));
        }
    }

    fn returned_calls<'ast>(stmt: &'ast AstStmt, out: &mut Vec<&'ast str>) {
        if let StmtP::Return(Some(ref value)) = stmt.node {
            out.extend(callee(value));
        }
        stmt.visit_stmt(|child| returned_calls(child, out));
    }

    fn parsed(files: &BTreeMap<String, String>) -> BTreeMap<String, AstModule> {
        files
            .iter()
            .map(|(path, text)| {
                let module = parse(path, text).unwrap_or_else(|error| panic!("{path}: {error}"));
                (path.clone(), module)
            })
            .collect()
    }

    fn own_files(labels: &BTreeSet<String>) -> BTreeSet<String> {
        labels
            .iter()
            .filter_map(|label| resolve_load(label, ""))
            .collect()
    }

    fn registry(program: &Program<'_>, name: &str, key: Option<&str>) -> BTreeSet<String> {
        let Some(Found {
            node: Node::Expr(value),
            ..
        }) = program.lookup(REGISTRY, name)
        else {
            panic!("{REGISTRY} assigns no {name}");
        };
        let list = match (key, &value.node) {
            (None, _) => value,
            (Some(wanted), ExprP::Dict(entries)) => {
                &entries
                    .iter()
                    .find(|entry| string_literal(&entry.0) == Some(wanted))
                    .unwrap_or_else(|| panic!("{REGISTRY} {name} has no {wanted}"))
                    .1
            }
            (Some(_), _) => panic!("{REGISTRY} {name} is no dict"),
        };
        let mut labels = BTreeSet::new();
        program.literals(REGISTRY, list, &mut labels);
        own_files(&labels)
    }

    fn problems(files: &BTreeMap<String, String>) -> BTreeMap<String, String> {
        let modules = parsed(files);
        let program = Program::new(&modules);
        let carriers = registry(&program, "QUALITY_CARRIERS", None);
        let inert = registry(&program, "QUALITY_INERT", Some("rule_files"));
        let missing = carriers
            .iter()
            .filter(|file| !files.contains_key(*file))
            .map(|file| (file.clone(), "is registered but does not exist".to_owned()));
        let unregistered = program
            .source_rules()
            .into_iter()
            .filter(|(file, _)| !carriers.contains(file) && !inert.contains(file))
            .map(|(file, reasons)| {
                let reasons: Vec<String> = reasons.into_iter().collect();
                (file, reasons.join("; "))
            });
        missing.chain(unregistered).collect()
    }

    fn sample(extra: &[(&str, &str)]) -> BTreeMap<String, String> {
        let base = [
            (
                REGISTRY,
                "QUALITY_INERT = {\"kinds\": [], \"rule_files\": [\"//x:inert.bzl\", \"@other//:x.bzl\"]}\nQUALITY_CARRIERS = [\"//x:carrier.bzl\"]\n",
            ),
            (
                "x/helper.bzl",
                "load(\"//core/quality:sources.bzl\", \"language_helper_admits\")\n_SPECS = {\"XCompile\": 1}\nKINDS = [\"x_bytecode\"]\ndef _impl(target, ctx):\n    if XInfo not in target or ctx.rule.kind in KINDS:\n        return []\n    return [a for a in target.actions if a.mnemonic in _SPECS]\n",
            ),
            (
                "x/info.bzl",
                "load(\"//core/quality:sources.bzl\", \"QualitySourcesInfo\")\ndef sources_info(srcs):\n    return QualitySourcesInfo(srcs = srcs)\n",
            ),
            ("x/carrier.bzl", ""),
        ];
        base.iter()
            .chain(extra)
            .map(|&(path, text)| (path.to_owned(), text.to_owned()))
            .collect()
    }

    fn flagged(extra: &[(&str, &str)]) -> Vec<String> {
        problems(&sample(extra)).into_keys().collect()
    }

    const NONE: [&str; 0] = [];

    const OWNS_SOURCES: &str = "load(\":info.bzl\", \"sources_info\")\ndef _impl(ctx):\n    return [sources_info(ctx.files.srcs)]\nx = rule(implementation = _impl)\n";

    #[test]
    fn every_rule_file_a_check_reads_is_registered() {
        let files = all_bzl_files(&dx_testing::runfiles_root());
        let mut found = problems(&files);
        assert!(
            found.remove(GUARD_SUBJECT).is_some(),
            "{GUARD_SUBJECT} must own sources and stay unregistered: the guard tests need such a rule"
        );
        assert!(
            found.is_empty(),
            "fix the list under carriers in core/quality/core_aspects.json and run bazel run //core/modules:update_lang_projections: {found:#?}"
        );
    }

    #[test]
    fn a_rule_that_returns_sources_through_a_loaded_function_is_found() {
        assert_eq!(flagged(&[("x/app.bzl", OWNS_SOURCES)]), ["x/app.bzl"]);
    }

    #[test]
    fn registered_and_inert_files_are_accepted() {
        assert_eq!(
            flagged(&[
                ("x/carrier.bzl", OWNS_SOURCES),
                ("x/inert.bzl", OWNS_SOURCES)
            ]),
            NONE
        );
    }

    #[test]
    fn the_file_that_exports_a_factory_rule_is_the_one_reported() {
        let factory = OWNS_SOURCES.replace("x = rule(", "def make():\n    return rule(");
        assert_eq!(
            flagged(&[
                ("x/factory.bzl", factory.as_str()),
                (
                    "y/user.bzl",
                    "load(\"//x:factory.bzl\", \"make\")\nmade = make()\n"
                ),
            ]),
            ["y/user.bzl"]
        );
    }

    #[test]
    fn a_recognized_provider_counts_only_with_source_files() {
        let rule = |attrs: &str| {
            format!(
                "def _impl(ctx):\n    return [XInfo()]\nx = rule(implementation = _impl, attrs = {{{attrs}}})\n"
            )
        };
        let takes = rule("\"srcs\": attr.label_list(allow_files = True)");
        let forwards = rule(
            "\"dep\": attr.label(), \"no\": attr.label(allow_files = False), \"_tool\": attr.label(allow_files = True)",
        );
        assert_eq!(
            flagged(&[
                ("x/takes.bzl", takes.as_str()),
                ("x/forwards.bzl", forwards.as_str())
            ]),
            ["x/takes.bzl"]
        );
    }

    #[test]
    fn a_rule_whose_kind_or_compile_action_a_helper_replays_is_found() {
        let plain = "def _impl(ctx):\n    return []\n";
        let kind = format!("{plain}x_bytecode = rule(implementation = _impl)\n");
        let other = format!("{plain}y_bytecode = rule(implementation = _impl)\n");
        assert_eq!(
            flagged(&[
                ("x/kind.bzl", kind.as_str()),
                ("x/other.bzl", other.as_str()),
                (
                    "x/compile.bzl",
                    "def _impl(ctx):\n    ctx.actions.run(mnemonic = \"XCompile\")\nx = rule(implementation = _impl)\n"
                ),
            ]),
            ["x/compile.bzl", "x/kind.bzl"]
        );
    }

    #[test]
    fn a_rule_that_only_compares_the_mnemonic_of_an_action_is_not_reported() {
        assert_eq!(
            flagged(&[
                (
                    "x/replay.bzl",
                    "_READ = [\"XCompile\"]\ndef reads(action):\n    return action.mnemonic == \"XCompile\" or action.mnemonic in _READ\n"
                ),
                (
                    "x/log.bzl",
                    "load(\":replay.bzl\", \"reads\")\ndef _impl(ctx):\n    return [a for a in ctx.attr.target.actions if reads(a)]\nx = rule(implementation = _impl)\n"
                ),
            ]),
            NONE
        );
    }

    #[test]
    fn an_aspect_the_rule_only_applies_is_not_its_own_source() {
        assert_eq!(
            flagged(&[(
                "x/test.bzl",
                "load(\":info.bzl\", \"sources_info\")\ndef _aspect_impl(target, ctx):\n    return [sources_info([])]\n_check = aspect(implementation = _aspect_impl)\ndef _impl(ctx):\n    return []\nx = rule(implementation = _impl, attrs = {\"dep\": attr.label(aspects = [_check])})\n"
            )]),
            NONE
        );
    }

    #[test]
    fn a_registered_file_that_does_not_exist_is_reported() {
        let mut files = sample(&[]);
        let _removed = files.remove("x/carrier.bzl");
        assert_eq!(
            problems(&files).into_keys().collect::<Vec<_>>(),
            ["x/carrier.bzl"]
        );
    }
}
