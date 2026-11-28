//! Data flow inside one Starlark function: which names each call it makes can
//! depend on, and what the arguments of each call are when they are known.
//!
//! The analysis is flow-insensitive. A local depends on everything any
//! assignment to it reads, and a call depends on its arguments, the conditions
//! and loops around it, and the conditions under which the function can return
//! early. Calling a method of a local or parameter changes that value unless
//! the method only reads.

use std::collections::{BTreeMap, BTreeSet};

use starlark_syntax::syntax::ast::{
    ArgumentP, AssignTargetP, AstAssignTarget, AstExpr, AstLiteral, AstStmt, ExprP, ParameterP,
    StmtP,
};

use crate::{ModuleError, parse_starlark};

/// The names a value depends on: globals of the function's file and the
/// function's own parameters.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Reads {
    pub globals: BTreeSet<String>,
    pub params: BTreeSet<String>,
}

impl Reads {
    pub fn extend(&mut self, other: &Reads) {
        self.globals.extend(other.globals.iter().cloned());
        self.params.extend(other.params.iter().cloned());
    }
}

/// What is known about a value without running the code.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Value {
    /// One of these strings.
    Str(BTreeSet<String>),
    /// The global of this name in the function's file.
    Global(String),
    /// The argument bound to this parameter.
    Param(String),
    /// One tag of this tag class, from iterating `<module>.tags.<class>`.
    Tag(String),
    Attr(Box<Value>, String),
    Unknown,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Arg {
    pub reads: Reads,
    pub value: Value,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ParamKind {
    Normal,
    Args,
    KwArgs,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Param {
    pub name: String,
    pub kind: ParamKind,
    /// The default, read in the scope of the file.
    pub default: Option<Arg>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Callee {
    /// A global of the file, or a builtin when the file does not define it.
    Global(String),
    /// A method of a global, as (global, method).
    Member(String, String),
    /// A local, a parameter or a computed value.
    Value,
}

/// A call the function makes, other than a method call on one of its own
/// values.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FlowCall {
    pub callee: Callee,
    /// The conditions and loops the call runs under.
    pub control: Reads,
    pub positional: Vec<Arg>,
    pub named: Vec<(String, Arg)>,
    /// What `*args` and `**kwargs` arguments read.
    pub unpacked: Option<Reads>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Function {
    pub params: Vec<Param>,
    pub calls: Vec<FlowCall>,
    /// The parameters whose value the function changes in place, and what the
    /// change reads.
    pub writes: BTreeMap<String, Reads>,
    /// The function nests a `def` or `lambda`, whose calls are not followed.
    pub opaque: bool,
}

/// What a top-level name of a file is bound to.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Binding {
    Load {
        module: String,
        symbol: String,
    },
    Def,
    Str(String),
    Alias(String),
    /// The value of a call to the global `callee`, with the identifier passed
    /// as `implementation`.
    Call {
        callee: String,
        implementation: Option<String>,
    },
    Other,
}

/// Methods that only read their receiver: the string, list and dict methods
/// that change nothing, and the reads of `module_ctx`.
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

pub fn bindings(source: &str) -> Result<BTreeMap<String, Binding>, ModuleError> {
    let ast = parse_starlark(source)?;
    let mut out = BTreeMap::new();
    for load in ast.loads() {
        for (local, symbol) in load.symbols {
            out.insert(
                local.to_owned(),
                Binding::Load {
                    module: load.module_id.to_owned(),
                    symbol: symbol.to_owned(),
                },
            );
        }
    }
    for statement in top_statements(ast.statement()) {
        match &statement.node {
            StmtP::Def(def) => {
                bind(&mut out, &def.name.node.ident, Binding::Def);
            }
            StmtP::Assign(assign) => match &assign.lhs.node {
                AssignTargetP::Identifier(ident) => {
                    bind(&mut out, &ident.node.ident, binding_of(&assign.rhs));
                }
                AssignTargetP::Tuple(_) | AssignTargetP::Index(_) | AssignTargetP::Dot(..) => {
                    let mut names = BTreeSet::new();
                    roots(&assign.lhs, &mut names);
                    for name in names {
                        bind(&mut out, &name, Binding::Other);
                    }
                }
            },
            StmtP::AssignModify(target, _, _) => {
                let mut names = BTreeSet::new();
                roots(target, &mut names);
                for name in names {
                    out.insert(name, Binding::Other);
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

fn bind(out: &mut BTreeMap<String, Binding>, name: &str, binding: Binding) {
    let entry = out.entry(name.to_owned()).or_insert(binding.clone());
    if *entry != binding {
        *entry = Binding::Other;
    }
}

fn binding_of(expr: &AstExpr) -> Binding {
    match &expr.node {
        ExprP::Literal(AstLiteral::String(literal)) => Binding::Str(literal.node.clone()),
        ExprP::Identifier(ident) => Binding::Alias(ident.node.ident.clone()),
        ExprP::Call(callee, args) => match &callee.node {
            ExprP::Identifier(callee) => Binding::Call {
                callee: callee.node.ident.clone(),
                implementation: args.args.iter().find_map(|arg| match &arg.node {
                    ArgumentP::Named(name, value) if name.node == "implementation" => {
                        match &value.node {
                            ExprP::Identifier(ident) => Some(ident.node.ident.clone()),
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
    match &statement.node {
        StmtP::Statements(statements) => statements.iter().collect(),
        _ => vec![statement],
    }
}

/// The data flow of the top-level `def name` in `source`, if there is one.
pub fn function(source: &str, name: &str) -> Result<Option<Function>, ModuleError> {
    let ast = parse_starlark(source)?;
    let Some(def) = top_statements(ast.statement())
        .into_iter()
        .find_map(|statement| match &statement.node {
            StmtP::Def(def) if def.name.node.ident == name => Some(def),
            _ => None,
        })
    else {
        return Ok(None);
    };
    let mut walk = Walk::default();
    let mut params = Vec::new();
    for param in &def.params {
        let (ident, kind, default) = match &param.node {
            ParameterP::Normal(ident, _, default) => (ident, ParamKind::Normal, default.as_deref()),
            ParameterP::Args(ident, _) => (ident, ParamKind::Args, None),
            ParameterP::KwArgs(ident, _) => (ident, ParamKind::KwArgs, None),
            ParameterP::Slash | ParameterP::NoArgs => continue,
        };
        walk.params.insert(ident.node.ident.clone());
        params.push((ident.node.ident.clone(), kind, default));
    }
    locals(&def.body, &mut walk.locals);
    for param in &walk.params {
        walk.locals.remove(param);
    }
    walk.statement(&def.body, &BTreeSet::new());
    let module_scope = Walk::default();
    let params = params
        .into_iter()
        .map(|(name, kind, default)| Param {
            name,
            kind,
            default: default.map(|expr| module_scope.arg(expr)),
        })
        .collect();
    Ok(Some(walk.finish(params)))
}

/// The names a function body assigns, which are local everywhere in it.
fn locals(statement: &AstStmt, out: &mut BTreeSet<String>) {
    match &statement.node {
        StmtP::Assign(assign) => assigned(&assign.lhs, out),
        StmtP::AssignModify(target, _, _) => assigned(target, out),
        StmtP::For(each) => assigned(&each.var, out),
        StmtP::Def(def) => {
            out.insert(def.name.node.ident.clone());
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
    match &target.node {
        AssignTargetP::Identifier(ident) => {
            out.insert(ident.node.ident.clone());
        }
        AssignTargetP::Tuple(targets) => targets.iter().for_each(|target| assigned(target, out)),
        AssignTargetP::Index(_) | AssignTargetP::Dot(..) => {}
    }
}

/// The variables an assignment to `target` changes: the names it binds and
/// the values whose element or field it sets.
fn roots(target: &AstAssignTarget, out: &mut BTreeSet<String>) {
    match &target.node {
        AssignTargetP::Identifier(ident) => {
            out.insert(ident.node.ident.clone());
        }
        AssignTargetP::Tuple(targets) => targets.iter().for_each(|target| roots(target, out)),
        AssignTargetP::Index(pair) => root_names(&pair.0, out),
        AssignTargetP::Dot(base, _) => root_names(base, out),
    }
}

/// The variables a value expression can evaluate to or be part of.
fn root_names(expr: &AstExpr, out: &mut BTreeSet<String>) {
    match &expr.node {
        ExprP::Identifier(ident) => {
            out.insert(ident.node.ident.clone());
        }
        ExprP::Dot(base, _) => root_names(base, out),
        ExprP::Index(pair) => root_names(&pair.0, out),
        _ => names(expr, out),
    }
}

/// Every identifier `expr` reads.
fn names(expr: &AstExpr, out: &mut BTreeSet<String>) {
    if let ExprP::Identifier(ident) = &expr.node {
        out.insert(ident.node.ident.clone());
    }
    expr.visit_expr(|child| names(child, out));
}

fn target_reads(target: &AstAssignTarget, out: &mut BTreeSet<String>) {
    match &target.node {
        AssignTargetP::Identifier(_) => {}
        AssignTargetP::Tuple(targets) => {
            targets.iter().for_each(|target| target_reads(target, out))
        }
        AssignTargetP::Index(pair) => {
            names(&pair.0, out);
            names(&pair.1, out);
        }
        AssignTargetP::Dot(base, _) => names(base, out),
    }
}

/// A value whose locals are not yet resolved.
#[derive(Clone, Debug, Eq, PartialEq)]
enum Raw {
    Str(BTreeSet<String>),
    Name(String),
    Tag(String),
    Attr(Box<Raw>, String),
    Unknown,
}

struct RawArg {
    reads: BTreeSet<String>,
    value: Raw,
}

struct RawCall {
    callee: Callee,
    control: BTreeSet<String>,
    positional: Vec<RawArg>,
    named: Vec<(String, RawArg)>,
    unpacked: Option<BTreeSet<String>>,
}

#[derive(Default)]
struct Walk {
    params: BTreeSet<String>,
    locals: BTreeSet<String>,
    deps: BTreeMap<String, BTreeSet<String>>,
    values: BTreeMap<String, Vec<Raw>>,
    calls: Vec<RawCall>,
    escapes: BTreeSet<String>,
    opaque: bool,
}

impl Walk {
    fn own(&self, name: &str) -> bool {
        self.locals.contains(name) || self.params.contains(name)
    }

    fn depend(&mut self, name: String, reads: &BTreeSet<String>) {
        self.deps
            .entry(name)
            .or_default()
            .extend(reads.iter().cloned());
    }

    fn assign(&mut self, name: String, value: Raw) {
        self.values.entry(name).or_default().push(value);
    }

    fn statement(&mut self, statement: &AstStmt, control: &BTreeSet<String>) {
        match &statement.node {
            StmtP::Statements(statements) => {
                for statement in statements {
                    self.statement(statement, control);
                }
            }
            StmtP::Expression(expr) => self.expr(expr, control),
            StmtP::Return(value) => {
                if let Some(value) = value {
                    self.expr(value, control);
                }
                self.escapes.extend(control.iter().cloned());
            }
            StmtP::Break | StmtP::Continue => self.escapes.extend(control.iter().cloned()),
            StmtP::Pass | StmtP::Load(_) => {}
            StmtP::Def(_) => self.opaque = true,
            StmtP::Assign(assign) => {
                let mut reads = control.clone();
                names(&assign.rhs, &mut reads);
                target_reads(&assign.lhs, &mut reads);
                let mut changed = BTreeSet::new();
                roots(&assign.lhs, &mut changed);
                for name in changed {
                    self.depend(name, &reads);
                }
                match &assign.lhs.node {
                    AssignTargetP::Identifier(ident) => {
                        let value = self.raw(&assign.rhs);
                        self.assign(ident.node.ident.clone(), value);
                    }
                    AssignTargetP::Tuple(targets) => {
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
            StmtP::AssignModify(target, _, rhs) => {
                let mut reads = control.clone();
                names(rhs, &mut reads);
                target_reads(target, &mut reads);
                let mut changed = BTreeSet::new();
                roots(target, &mut changed);
                for name in changed {
                    if let AssignTargetP::Identifier(ident) = &target.node {
                        reads.insert(ident.node.ident.clone());
                    }
                    self.depend(name.clone(), &reads);
                    self.assign(name, Raw::Unknown);
                }
                self.expr(rhs, control);
                self.target_exprs(target, control);
            }
            StmtP::For(each) => {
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
            StmtP::If(condition, body) => {
                self.expr(condition, control);
                let mut inner = control.clone();
                names(condition, &mut inner);
                self.statement(body, &inner);
            }
            StmtP::IfElse(condition, branches) => {
                self.expr(condition, control);
                let mut inner = control.clone();
                names(condition, &mut inner);
                self.statement(&branches.0, &inner);
                self.statement(&branches.1, &inner);
            }
        }
    }

    fn target_exprs(&mut self, target: &AstAssignTarget, control: &BTreeSet<String>) {
        match &target.node {
            AssignTargetP::Identifier(_) => {}
            AssignTargetP::Tuple(targets) => {
                for target in targets {
                    self.target_exprs(target, control);
                }
            }
            AssignTargetP::Index(pair) => {
                self.expr(&pair.0, control);
                self.expr(&pair.1, control);
            }
            AssignTargetP::Dot(base, _) => self.expr(base, control),
        }
    }

    /// Records what a loop variable can be: one tag of a tag class, or one of
    /// the strings at its position in a literal list of literal tuples.
    fn loop_values(&mut self, var: &AstAssignTarget, over: &AstExpr) {
        let items = match &over.node {
            ExprP::List(items) | ExprP::Tuple(items) => Some(items),
            _ => None,
        };
        match &var.node {
            AssignTargetP::Identifier(ident) => {
                let value = match (&over.node, items) {
                    (ExprP::Dot(base, class), _) if matches!(&base.node, ExprP::Dot(_, tags) if tags.node == "tags") => {
                        Raw::Tag(class.node.clone())
                    }
                    (_, Some(items)) => {
                        strings(items.iter().map(Some)).map_or(Raw::Unknown, Raw::Str)
                    }
                    _ => Raw::Unknown,
                };
                self.assign(ident.node.ident.clone(), value);
            }
            AssignTargetP::Tuple(targets) => {
                for (position, target) in targets.iter().enumerate() {
                    let value = items
                        .and_then(|items| {
                            strings(items.iter().map(|item| match &item.node {
                                ExprP::Tuple(parts) | ExprP::List(parts)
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
                        let value = match &target.node {
                            AssignTargetP::Identifier(_) => value.clone(),
                            _ => Raw::Unknown,
                        };
                        self.assign(name, value);
                    }
                }
            }
            AssignTargetP::Index(_) | AssignTargetP::Dot(..) => {}
        }
    }

    fn raw(&self, expr: &AstExpr) -> Raw {
        match &expr.node {
            ExprP::Literal(AstLiteral::String(literal)) => {
                Raw::Str(BTreeSet::from([literal.node.clone()]))
            }
            ExprP::Identifier(ident) => Raw::Name(ident.node.ident.clone()),
            ExprP::Dot(base, attr) => Raw::Attr(Box::new(self.raw(base)), attr.node.clone()),
            _ => Raw::Unknown,
        }
    }

    fn arg(&self, expr: &AstExpr) -> Arg {
        let mut reads = BTreeSet::new();
        names(expr, &mut reads);
        Arg {
            reads: Reads {
                globals: reads,
                params: BTreeSet::new(),
            },
            value: global_value(&self.raw(expr)),
        }
    }

    fn raw_arg(&self, expr: &AstExpr) -> RawArg {
        let mut reads = BTreeSet::new();
        names(expr, &mut reads);
        RawArg {
            reads,
            value: self.raw(expr),
        }
    }

    fn expr(&mut self, expr: &AstExpr, control: &BTreeSet<String>) {
        match &expr.node {
            ExprP::Lambda(_) => self.opaque = true,
            ExprP::Call(callee, args) => {
                let callee = match &callee.node {
                    ExprP::Identifier(ident) if self.own(&ident.node.ident) => Some(Callee::Value),
                    ExprP::Identifier(ident) => Some(Callee::Global(ident.node.ident.clone())),
                    ExprP::Dot(receiver, method) => {
                        let mut changed = BTreeSet::new();
                        root_names(receiver, &mut changed);
                        let global = match &receiver.node {
                            ExprP::Identifier(ident) if !self.own(&ident.node.ident) => {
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
                if let Some(callee) = callee {
                    let mut call = RawCall {
                        callee,
                        control: control.clone(),
                        positional: Vec::new(),
                        named: Vec::new(),
                        unpacked: None,
                    };
                    for arg in &args.args {
                        match &arg.node {
                            ArgumentP::Positional(value) => {
                                call.positional.push(self.raw_arg(value));
                            }
                            ArgumentP::Named(name, value) => {
                                call.named.push((name.node.clone(), self.raw_arg(value)));
                            }
                            ArgumentP::Args(value) | ArgumentP::KwArgs(value) => {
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
            params,
            calls: Vec::new(),
            writes: BTreeMap::new(),
            opaque: self.opaque,
        };
        let mut memo: BTreeMap<String, Reads> = BTreeMap::new();
        for name in self.locals.iter().chain(&self.params) {
            let reads = self.expand(&BTreeSet::from([name.clone()]));
            memo.insert(name.clone(), reads);
        }
        let expand = |names: &BTreeSet<String>| {
            let mut out = Reads::default();
            for name in names {
                match memo.get(name) {
                    Some(reads) => out.extend(reads),
                    None => {
                        out.globals.insert(name.clone());
                    }
                }
            }
            out
        };
        for param in &self.params {
            if let Some(deps) = self.deps.get(param) {
                let mut deps = deps.clone();
                deps.extend(self.escapes.iter().cloned());
                let mut reads = expand(&deps);
                reads.params.remove(param);
                if reads != Reads::default() {
                    function.writes.insert(param.clone(), reads);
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
                positional: call.positional.iter().map(arg).collect(),
                named: call
                    .named
                    .iter()
                    .map(|(name, raw)| (name.clone(), arg(raw)))
                    .collect(),
                unpacked: call.unpacked.as_ref().map(expand),
            });
        }
        function
    }

    /// Everything the names can depend on, following locals to what is
    /// assigned to them.
    fn expand(&self, names: &BTreeSet<String>) -> Reads {
        let mut out = Reads::default();
        let mut seen = BTreeSet::new();
        let mut pending: Vec<&String> = names.iter().collect();
        while let Some(name) = pending.pop() {
            if !seen.insert(name) {
                continue;
            }
            if self.params.contains(name) {
                out.params.insert(name.clone());
            } else if !self.locals.contains(name) {
                out.globals.insert(name.clone());
            }
            if let Some(deps) = self.deps.get(name) {
                pending.extend(deps);
            }
        }
        out
    }

    fn value(&self, raw: &Raw, seen: &mut BTreeSet<String>) -> Value {
        match raw {
            Raw::Str(values) => Value::Str(values.clone()),
            Raw::Tag(class) => Value::Tag(class.clone()),
            Raw::Unknown => Value::Unknown,
            Raw::Attr(base, attr) => match self.value(base, seen) {
                Value::Unknown => Value::Unknown,
                base => Value::Attr(Box::new(base), attr.clone()),
            },
            Raw::Name(name) if self.locals.contains(name) => {
                if !seen.insert(name.clone()) {
                    return Value::Unknown;
                }
                let values = self.values.get(name).map(Vec::as_slice).unwrap_or_default();
                let value = values
                    .iter()
                    .map(|raw| self.value(raw, seen))
                    .reduce(join)
                    .unwrap_or(Value::Unknown);
                seen.remove(name);
                value
            }
            Raw::Name(name) if self.params.contains(name) => {
                if self.values.contains_key(name) {
                    Value::Unknown
                } else {
                    Value::Param(name.clone())
                }
            }
            Raw::Name(name) => Value::Global(name.clone()),
        }
    }
}

fn global_value(raw: &Raw) -> Value {
    match raw {
        Raw::Str(values) => Value::Str(values.clone()),
        Raw::Name(name) => Value::Global(name.clone()),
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

fn strings<'a>(items: impl Iterator<Item = Option<&'a AstExpr>>) -> Option<BTreeSet<String>> {
    items
        .map(|item| match item.map(|item| &item.node) {
            Some(ExprP::Literal(AstLiteral::String(literal))) => Some(literal.node.clone()),
            _ => None,
        })
        .collect()
}
