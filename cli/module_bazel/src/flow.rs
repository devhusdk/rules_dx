#![expect(
    clippy::wildcard_enum_match_arm,
    reason = "the Starlark syntax tree has dozens of variants and each match names the few it reads"
)]

use std::collections::{BTreeMap, BTreeSet};

use starlark_syntax::syntax::ast::{
    ArgumentP, AssignTargetP, AstAssignTarget, AstExpr, AstLiteral, AstStmt, ExprP, ParameterP,
    StmtP,
};

use crate::{ModuleError, parse_starlark};

const READ_METHODS: &[&str] = &[
    "capitalize",
    "codepoints",
    "count",
    "elems",
    "endswith",
    "extension_metadata",
    "find",
    "format",
    "get",
    "getenv",
    "index",
    "is_dev_dependency",
    "isalnum",
    "isalpha",
    "isdigit",
    "islower",
    "isspace",
    "istitle",
    "isupper",
    "items",
    "join",
    "keys",
    "lower",
    "lstrip",
    "partition",
    "path",
    "read",
    "removeprefix",
    "removesuffix",
    "replace",
    "rfind",
    "rindex",
    "rpartition",
    "rsplit",
    "rstrip",
    "split",
    "splitlines",
    "startswith",
    "strip",
    "title",
    "upper",
    "values",
    "which",
];

/// The `Reads` struct.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Reads {
    /// The `globals` field.
    pub globals: BTreeSet<String>,
    /// The `params` field.
    pub params: BTreeSet<String>,
}

impl Reads {
    /// The `extend` function.
    #[inline]
    pub fn extend(&mut self, other: &Self) {
        self.globals.extend(other.globals.iter().cloned());
        self.params.extend(other.params.iter().cloned());
    }
}

/// The `Value` enum.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Value {
    /// The `Attr` variant.
    Attr(Box<Self>, String),
    /// The `Global` variant.
    Global(String),
    /// The `Param` variant.
    Param(String),
    /// The `Str` variant.
    Str(BTreeSet<String>),
    /// The `Tag` variant.
    Tag(String),
    /// The `Unknown` variant.
    Unknown,
}

/// The `Arg` struct.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Arg {
    /// The `reads` field.
    pub reads: Reads,
    /// The `value` field.
    pub value: Value,
}

/// The `ParamKind` enum.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ParamKind {
    /// The `Args` variant.
    Args,
    /// The `KwArgs` variant.
    KwArgs,
    /// The `Normal` variant.
    Normal,
}

/// The `Param` struct.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Param {
    /// The `default` field.
    pub default: Option<Arg>,
    /// The `kind` field.
    pub kind: ParamKind,
    /// The `name` field.
    pub name: String,
}

/// The `Callee` enum.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Callee {
    /// The `Global` variant.
    Global(String),
    /// The `Member` variant.
    Member(String, String),
    /// The `Value` variant.
    Value,
}

/// The `FlowCall` struct.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FlowCall {
    /// The `callee` field.
    pub callee: Callee,
    /// The `control` field.
    pub control: Reads,
    /// The `named` field.
    pub named: Vec<(String, Arg)>,
    /// The `positional` field.
    pub positional: Vec<Arg>,
    /// The `unpacked` field.
    pub unpacked: Option<Reads>,
}

/// The `Function` struct.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Function {
    /// The `calls` field.
    pub calls: Vec<FlowCall>,
    /// The `opaque` field.
    pub opaque: bool,
    /// The `params` field.
    pub params: Vec<Param>,
    /// The `writes` field.
    pub writes: BTreeMap<String, Reads>,
}

/// The `Binding` enum.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Binding {
    /// The `Alias` variant.
    Alias(String),
    /// The `Call` variant.
    Call {
        /// The `callee` field.
        callee: String,
        /// The `implementation` field.
        implementation: Option<String>,
    },
    /// The `Def` variant.
    Def,
    /// The `Load` variant.
    Load {
        /// The `module` field.
        module: String,
        /// The `symbol` field.
        symbol: String,
    },
    /// The `Other` variant.
    Other,
    /// The `Str` variant.
    Str(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Raw {
    Attr(Box<Self>, String),
    Name(String),
    Str(BTreeSet<String>),
    Tag(String),
    Unknown,
}

struct RawArg {
    reads: BTreeSet<String>,
    value: Raw,
}

struct RawCall {
    callee: Callee,
    control: BTreeSet<String>,
    named: Vec<(String, RawArg)>,
    positional: Vec<RawArg>,
    unpacked: Option<BTreeSet<String>>,
}

#[derive(Default)]
struct Walk {
    calls: Vec<RawCall>,
    deps: BTreeMap<String, BTreeSet<String>>,
    escapes: BTreeSet<String>,
    locals: BTreeSet<String>,
    opaque: bool,
    params: BTreeSet<String>,
    values: BTreeMap<String, Vec<Raw>>,
}

impl Walk {
    fn arg(expr: &AstExpr) -> Arg {
        let mut reads = BTreeSet::new();
        names(expr, &mut reads);
        Arg {
            reads: Reads {
                globals: reads,
                params: BTreeSet::new(),
            },
            value: global_value(&Self::raw(expr)),
        }
    }

    fn assign(&mut self, name: String, value: Raw) {
        self.values.entry(name).or_default().push(value);
    }

    fn depend(&mut self, name: String, reads: &BTreeSet<String>) {
        self.deps
            .entry(name)
            .or_default()
            .extend(reads.iter().cloned());
    }

    fn expand(&self, names: &BTreeSet<String>) -> Reads {
        let mut out = Reads::default();
        let mut seen = BTreeSet::new();
        let mut pending: Vec<&String> = names.iter().collect();
        while let Some(name) = pending.pop() {
            if !seen.insert(name) {
                continue;
            }
            if self.params.contains(name) {
                let _unused15 = out.params.insert(name.clone());
            } else if !self.locals.contains(name) {
                let _unused16 = out.globals.insert(name.clone());
            }
            if let Some(deps) = self.deps.get(name) {
                pending.extend(deps);
            }
        }
        out
    }

    fn expr(&mut self, expr: &AstExpr, control: &BTreeSet<String>) {
        match expr.node {
            ExprP::Lambda(_) => self.opaque = true,
            ExprP::Call(ref callee, ref args) => {
                let target = match callee.node {
                    ExprP::Identifier(ref ident) if self.own(&ident.node.ident) => {
                        Some(Callee::Value)
                    }
                    ExprP::Identifier(ref ident) => Some(Callee::Global(ident.node.ident.clone())),
                    ExprP::Dot(ref receiver, ref method) => {
                        let mut changed = BTreeSet::new();
                        root_names(receiver, &mut changed);
                        let global = match receiver.node {
                            ExprP::Identifier(ref ident) if !self.own(&ident.node.ident) => {
                                Some(ident.node.ident.clone())
                            }
                            _ => None,
                        };
                        if !READ_METHODS.contains(&method.node.as_str()) {
                            let mut reads = control.clone();
                            names(expr, &mut reads);
                            let owned: Vec<String> =
                                changed.into_iter().filter(|name| self.own(name)).collect();
                            for name in owned {
                                self.depend(name, &reads);
                            }
                        }
                        global.map(|global| Callee::Member(global, method.node.clone()))
                    }
                    _ => Some(Callee::Value),
                };
                if let Some(target_callee) = target {
                    let mut call = RawCall {
                        callee: target_callee,
                        control: control.clone(),
                        named: Vec::new(),
                        positional: Vec::new(),
                        unpacked: None,
                    };
                    for arg in &args.args {
                        match arg.node {
                            ArgumentP::Positional(ref value) => {
                                call.positional.push(Self::raw_arg(value));
                            }
                            ArgumentP::Named(ref name, ref value) => {
                                call.named.push((name.node.clone(), Self::raw_arg(value)));
                            }
                            ArgumentP::Args(ref value) | ArgumentP::KwArgs(ref value) => {
                                names(value, call.unpacked.get_or_insert_with(BTreeSet::new));
                            }
                        }
                    }
                    self.calls.push(call);
                }
            }
            _ => {}
        }
        expr.visit_expr(|child| self.expr(child, control));
    }

    fn finish(self, params: Vec<Param>) -> Function {
        let mut function = Function {
            calls: Vec::new(),
            opaque: self.opaque,
            params,
            writes: BTreeMap::new(),
        };
        let mut memo: BTreeMap<String, Reads> = BTreeMap::new();
        for name in self.locals.iter().chain(&self.params) {
            let reads = self.expand(&BTreeSet::from([name.clone()]));
            let _unused11 = memo.insert(name.clone(), reads);
        }
        let expand = |names: &BTreeSet<String>| {
            let mut out = Reads::default();
            for name in names {
                match memo.get(name) {
                    Some(reads) => out.extend(reads),
                    None => {
                        let _unused12 = out.globals.insert(name.clone());
                    }
                }
            }
            out
        };
        for param in &self.params {
            if let Some(deps) = self.deps.get(param) {
                let mut with_escapes = deps.clone();
                with_escapes.extend(self.escapes.iter().cloned());
                let mut reads = expand(&with_escapes);
                let _unused13 = reads.params.remove(param);
                if reads != Reads::default() {
                    let _unused14 = function.writes.insert(param.clone(), reads);
                }
            }
        }
        for call in &self.calls {
            let mut control = call.control.clone();
            control.extend(self.escapes.iter().cloned());
            let arg = |raw: &RawArg| Arg {
                reads: expand(&raw.reads),
                value: self.value(&raw.value, &mut BTreeSet::new()),
            };
            function.calls.push(FlowCall {
                callee: call.callee.clone(),
                control: expand(&control),
                named: call
                    .named
                    .iter()
                    .map(|entry| {
                        let (name, raw) = (&entry.0, &entry.1);
                        (name.clone(), arg(raw))
                    })
                    .collect(),
                positional: call.positional.iter().map(arg).collect(),
                unpacked: call.unpacked.as_ref().map(expand),
            });
        }
        function
    }

    fn loop_values(&mut self, var: &AstAssignTarget, over: &AstExpr) {
        let items = match over.node {
            ExprP::List(ref items) | ExprP::Tuple(ref items) => Some(items),
            _ => None,
        };
        match var.node {
            AssignTargetP::Identifier(ref ident) => {
                let tag = match over.node {
                    ExprP::Dot(ref base, ref class) if matches!(base.node, ExprP::Dot(_, ref tags) if tags.node == "tags") => {
                        Some(Raw::Tag(class.node.clone()))
                    }
                    _ => None,
                };
                let value = tag.unwrap_or_else(|| {
                    items.map_or(Raw::Unknown, |items| {
                        strings(items.iter().map(Some)).map_or(Raw::Unknown, Raw::Str)
                    })
                });
                self.assign(ident.node.ident.clone(), value);
            }
            AssignTargetP::Tuple(ref targets) => {
                for (position, target) in targets.iter().enumerate() {
                    let value = items
                        .and_then(|list| {
                            strings(list.iter().map(|item| match item.node {
                                ExprP::Tuple(ref parts) | ExprP::List(ref parts)
                                    if parts.len() == targets.len() =>
                                {
                                    parts.get(position)
                                }
                                _ => None,
                            }))
                        })
                        .map_or(Raw::Unknown, Raw::Str);
                    let mut names = BTreeSet::new();
                    assigned(target, &mut names);
                    for name in names {
                        let entry_value = match &target.node {
                            &AssignTargetP::Identifier(_) => value.clone(),
                            _ => Raw::Unknown,
                        };
                        self.assign(name, entry_value);
                    }
                }
            }
            AssignTargetP::Index(_) | AssignTargetP::Dot(..) => {}
        }
    }

    fn own(&self, name: &str) -> bool {
        self.locals.contains(name) || self.params.contains(name)
    }

    fn raw(expr: &AstExpr) -> Raw {
        match expr.node {
            ExprP::Literal(AstLiteral::String(ref literal)) => {
                Raw::Str(BTreeSet::from([literal.node.clone()]))
            }
            ExprP::Identifier(ref ident) => Raw::Name(ident.node.ident.clone()),
            ExprP::Dot(ref base, ref attr) => {
                Raw::Attr(Box::new(Self::raw(base)), attr.node.clone())
            }
            _ => Raw::Unknown,
        }
    }

    fn raw_arg(expr: &AstExpr) -> RawArg {
        let mut reads = BTreeSet::new();
        names(expr, &mut reads);
        RawArg {
            reads,
            value: Self::raw(expr),
        }
    }

    fn statement(&mut self, statement: &AstStmt, control: &BTreeSet<String>) {
        match statement.node {
            StmtP::Statements(ref statements) => {
                for child in statements {
                    self.statement(child, control);
                }
            }
            StmtP::Expression(ref expr) => self.expr(expr, control),
            StmtP::Return(ref value) => {
                if let Some(value) = value.as_ref() {
                    self.expr(value, control);
                }
                self.escapes.extend(control.iter().cloned());
            }
            StmtP::Break | StmtP::Continue => self.escapes.extend(control.iter().cloned()),
            StmtP::Pass | StmtP::Load(_) => {}
            StmtP::Def(_) => self.opaque = true,
            StmtP::Assign(ref assign) => {
                let mut reads = control.clone();
                names(&assign.rhs, &mut reads);
                target_reads(&assign.lhs, &mut reads);
                let mut changed = BTreeSet::new();
                roots(&assign.lhs, &mut changed);
                for name in changed {
                    self.depend(name, &reads);
                }
                match assign.lhs.node {
                    AssignTargetP::Identifier(ref ident) => {
                        let value = Self::raw(&assign.rhs);
                        self.assign(ident.node.ident.clone(), value);
                    }
                    AssignTargetP::Tuple(ref targets) => {
                        for target in targets {
                            let mut names = BTreeSet::new();
                            assigned(target, &mut names);
                            for name in names {
                                self.assign(name, Raw::Unknown);
                            }
                        }
                    }
                    AssignTargetP::Index(_) | AssignTargetP::Dot(..) => {}
                }
                self.expr(&assign.rhs, control);
                self.target_exprs(&assign.lhs, control);
            }
            StmtP::AssignModify(ref target, _, ref rhs) => {
                let mut reads = control.clone();
                names(rhs, &mut reads);
                target_reads(target, &mut reads);
                let mut changed = BTreeSet::new();
                roots(target, &mut changed);
                for name in changed {
                    if let AssignTargetP::Identifier(ref ident) = target.node {
                        let _unused10 = reads.insert(ident.node.ident.clone());
                    }
                    self.depend(name.clone(), &reads);
                    self.assign(name, Raw::Unknown);
                }
                self.expr(rhs, control);
                self.target_exprs(target, control);
            }
            StmtP::For(ref each) => {
                let mut reads = control.clone();
                names(&each.over, &mut reads);
                target_reads(&each.var, &mut reads);
                let mut changed = BTreeSet::new();
                roots(&each.var, &mut changed);
                for name in changed {
                    self.depend(name, &reads);
                }
                self.loop_values(&each.var, &each.over);
                self.expr(&each.over, control);
                self.target_exprs(&each.var, control);
                let mut inner = control.clone();
                names(&each.over, &mut inner);
                self.statement(&each.body, &inner);
            }
            StmtP::If(ref condition, ref body) => {
                self.expr(condition, control);
                let mut inner = control.clone();
                names(condition, &mut inner);
                self.statement(body, &inner);
            }
            StmtP::IfElse(ref condition, ref branches) => {
                self.expr(condition, control);
                let mut inner = control.clone();
                names(condition, &mut inner);
                self.statement(&branches.0, &inner);
                self.statement(&branches.1, &inner);
            }
        }
    }

    fn target_exprs(&mut self, target: &AstAssignTarget, control: &BTreeSet<String>) {
        match target.node {
            AssignTargetP::Identifier(_) => {}
            AssignTargetP::Tuple(ref targets) => {
                for child in targets {
                    self.target_exprs(child, control);
                }
            }
            AssignTargetP::Index(ref pair) => {
                self.expr(&pair.0, control);
                self.expr(&pair.1, control);
            }
            AssignTargetP::Dot(ref base, _) => self.expr(base, control),
        }
    }

    fn value(&self, raw: &Raw, seen: &mut BTreeSet<String>) -> Value {
        match *raw {
            Raw::Str(ref values) => Value::Str(values.clone()),
            Raw::Tag(ref class) => Value::Tag(class.clone()),
            Raw::Unknown => Value::Unknown,
            Raw::Attr(ref base, ref attr) => match self.value(base, seen) {
                Value::Unknown => Value::Unknown,
                base => Value::Attr(Box::new(base), attr.clone()),
            },
            Raw::Name(ref name) if self.locals.contains(name) => {
                if !seen.insert(name.clone()) {
                    return Value::Unknown;
                }
                let values = self.values.get(name).map(Vec::as_slice).unwrap_or_default();
                let value = values
                    .iter()
                    .map(|item| self.value(item, seen))
                    .reduce(join)
                    .unwrap_or(Value::Unknown);
                let _unused17 = seen.remove(name);
                value
            }
            Raw::Name(ref name) if self.params.contains(name) => {
                if self.values.contains_key(name) {
                    Value::Unknown
                } else {
                    Value::Param(name.clone())
                }
            }
            Raw::Name(ref name) => Value::Global(name.clone()),
        }
    }
}

/// The `bindings` function.
///
/// # Errors
/// Returns an error when the operation fails.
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

/// The `function` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn function(source: &str, name: &str) -> Result<Option<Function>, ModuleError> {
    let ast = parse_starlark(source)?;
    let Some(def) =
        top_statements(ast.statement())
            .into_iter()
            .find_map(|statement| match statement.node {
                StmtP::Def(ref def) if def.name.node.ident == name => Some(def),
                _ => None,
            })
    else {
        return Ok(None);
    };
    let mut walk = Walk::default();
    let mut params = Vec::new();
    for param in &def.params {
        let (ident, kind, default) = match param.node {
            ParameterP::Normal(ref ident, _, ref default) => {
                (ident, ParamKind::Normal, default.as_deref())
            }
            ParameterP::Args(ref ident, _) => (ident, ParamKind::Args, None),
            ParameterP::KwArgs(ref ident, _) => (ident, ParamKind::KwArgs, None),
            ParameterP::Slash | ParameterP::NoArgs => continue,
        };
        let _unused3 = walk.params.insert(ident.node.ident.clone());
        params.push((ident.node.ident.clone(), kind, default));
    }
    locals(&def.body, &mut walk.locals);
    for param in &walk.params {
        let _unused4 = walk.locals.remove(param);
    }
    walk.statement(&def.body, &BTreeSet::new());
    let resolved = params
        .into_iter()
        .map(|(param_name, kind, default)| Param {
            default: default.map(Walk::arg),
            kind,
            name: param_name,
        })
        .collect();
    Ok(Some(walk.finish(resolved)))
}

fn locals(statement: &AstStmt, out: &mut BTreeSet<String>) {
    match statement.node {
        StmtP::Assign(ref assign) => assigned(&assign.lhs, out),
        StmtP::AssignModify(ref target, _, _) => assigned(target, out),
        StmtP::For(ref each) => assigned(&each.var, out),
        StmtP::Def(ref def) => {
            let _unused5 = out.insert(def.name.node.ident.clone());
        }
        StmtP::Break
        | StmtP::Continue
        | StmtP::Pass
        | StmtP::Return(_)
        | StmtP::Expression(_)
        | StmtP::Statements(_)
        | StmtP::If(..)
        | StmtP::IfElse(..)
        | StmtP::Load(_) => {}
    }
    statement.visit_stmt(|child| locals(child, out));
}

fn assigned(target: &AstAssignTarget, out: &mut BTreeSet<String>) {
    match target.node {
        AssignTargetP::Identifier(ref ident) => {
            let _unused6 = out.insert(ident.node.ident.clone());
        }
        AssignTargetP::Tuple(ref targets) => {
            for child in targets {
                assigned(child, out);
            }
        }
        AssignTargetP::Index(_) | AssignTargetP::Dot(..) => {}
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

pub(crate) fn names(expr: &AstExpr, out: &mut BTreeSet<String>) {
    if let ExprP::Identifier(ref ident) = expr.node {
        let _unused9 = out.insert(ident.node.ident.clone());
    }
    expr.visit_expr(|child| names(child, out));
}

fn target_reads(target: &AstAssignTarget, out: &mut BTreeSet<String>) {
    match target.node {
        AssignTargetP::Identifier(_) => {}
        AssignTargetP::Tuple(ref targets) => {
            for child in targets {
                target_reads(child, out);
            }
        }
        AssignTargetP::Index(ref pair) => {
            names(&pair.0, out);
            names(&pair.1, out);
        }
        AssignTargetP::Dot(ref base, _) => names(base, out),
    }
}

fn global_value(raw: &Raw) -> Value {
    match *raw {
        Raw::Str(ref values) => Value::Str(values.clone()),
        Raw::Name(ref name) => Value::Global(name.clone()),
        Raw::Tag(_) | Raw::Attr(..) | Raw::Unknown => Value::Unknown,
    }
}

fn join(left: Value, right: Value) -> Value {
    match (left, right) {
        (Value::Str(mut left), Value::Str(right)) => {
            left.extend(right);
            Value::Str(left)
        }
        (left, right) if left == right => left,
        _ => Value::Unknown,
    }
}

fn strings<'input>(
    items: impl Iterator<Item = Option<&'input AstExpr>>,
) -> Option<BTreeSet<String>> {
    items
        .map(|item| match item.map(|expr| &expr.node) {
            Some(&ExprP::Literal(AstLiteral::String(ref literal))) => Some(literal.node.clone()),
            _ => None,
        })
        .collect()
}
