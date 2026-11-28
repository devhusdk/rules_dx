//! Which files feed which repositories of a module extension.
//!
//! The implementation function is followed through the helpers it calls, and
//! every call that can create a repository becomes a creator: a repository rule
//! with the names it is given when they are known, or any other call that can
//! have an effect, whose repositories are unknown. A creator depends on the
//! files that its callee, its arguments and the conditions around it read.
//!
//! A failing evaluation is not a creator: an extension that the whole build
//! uses fails every build, so any test selection reports it.

use std::collections::{BTreeMap, BTreeSet};

use dx_error::DxError;
use dx_module_bazel::Call;
use dx_module_bazel::flow::{
    Binding, Callee, FlowCall, ParamKind, Reads, Value, bindings, function,
};

use super::{LoadGraph, label_path, read};

/// Builtins that never create a repository.
const QUIET_BUILTINS: &[&str] = &[
    "Label",
    "abs",
    "all",
    "any",
    "bool",
    "dict",
    "dir",
    "enumerate",
    "fail",
    "float",
    "getattr",
    "hasattr",
    "hash",
    "int",
    "len",
    "list",
    "max",
    "min",
    "print",
    "range",
    "repr",
    "reversed",
    "set",
    "sorted",
    "str",
    "struct",
    "tuple",
    "type",
    "zip",
];

/// Builtin modules whose functions never create a repository.
const QUIET_MODULES: &[&str] = &["json"];

const BAZEL_TOOLS_REPO: &str = "@bazel_tools//tools/build_defs/repo:";

const BAZEL_TOOLS_RULES: &[&str] = &[
    "git_repository",
    "http_archive",
    "http_file",
    "http_jar",
    "new_git_repository",
];

/// Helpers nest no deeper than this; a deeper chain counts as unknown.
const MAX_DEPTH: usize = 32;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Creator {
    /// The repositories it creates, when every one is known.
    pub(super) names: Option<BTreeSet<String>>,
    pub(super) files: BTreeSet<String>,
}

#[derive(Clone, Debug)]
enum Known {
    Str(BTreeSet<String>),
    Tag(String),
    Unknown,
}

enum Target {
    Quiet,
    Def(String, String, String),
    Rule,
    Other,
}

#[derive(Clone, Default)]
struct Frame {
    rel: String,
    package: String,
    params: BTreeMap<String, (BTreeSet<String>, Known)>,
    stack: Vec<(String, String)>,
}

pub(super) struct Creators<'g, 'a> {
    graph: &'g LoadGraph<'a>,
    tags: &'g BTreeMap<String, Vec<&'g Call>>,
    bindings: BTreeMap<String, BTreeMap<String, Binding>>,
    closures: BTreeMap<(String, String), BTreeSet<String>>,
    out: Vec<Creator>,
}

impl<'g, 'a> Creators<'g, 'a> {
    pub(super) fn new(graph: &'g LoadGraph<'a>, tags: &'g BTreeMap<String, Vec<&'g Call>>) -> Self {
        Self {
            graph,
            tags,
            bindings: BTreeMap::new(),
            closures: BTreeMap::new(),
            out: Vec::new(),
        }
    }

    /// The creators of the extension `symbol` of `rel`, or None when the
    /// symbol is not a `module_extension` with a known implementation.
    pub(super) fn extension(
        mut self,
        rel: &str,
        package: &str,
        symbol: &str,
    ) -> Result<Option<Vec<Creator>>, DxError> {
        let mut chain = BTreeSet::new();
        let Some((rel, package, symbol)) = self.definition(rel, package, symbol, &mut chain, 0)?
        else {
            return Ok(None);
        };
        let Some(Binding::Call {
            callee,
            implementation: Some(implementation),
        }) = self.binding(&rel, &symbol)?
        else {
            return Ok(None);
        };
        if callee != "module_extension" {
            return Ok(None);
        }
        let Some((impl_rel, impl_package, impl_name)) =
            self.definition(&rel, &package, &implementation, &mut chain, 0)?
        else {
            return Ok(None);
        };
        if self.binding(&impl_rel, &impl_name)? != Some(Binding::Def) {
            return Ok(None);
        }
        let source = self.source(&rel)?;
        let globals = dx_module_bazel::globals(&source)
            .map_err(|error| DxError::failure(format!("{rel}: {error}")))?;
        let mut header = chain;
        for name in globals.reads.get(&symbol).into_iter().flatten() {
            if *name != implementation && *name != symbol {
                header.extend(self.closure(&rel, &package, name)?);
            }
        }
        self.out.push(Creator {
            names: None,
            files: header,
        });
        let frame = Frame {
            rel: impl_rel,
            package: impl_package,
            ..Frame::default()
        };
        self.walk(frame, &impl_name, &BTreeSet::new())?;
        Ok(Some(self.out))
    }

    fn source(&self, rel: &str) -> Result<String, DxError> {
        read(self.graph.workspace, rel)?
            .ok_or_else(|| DxError::failure(format!("{rel} is loaded but missing")))
    }

    fn binding(&mut self, rel: &str, name: &str) -> Result<Option<Binding>, DxError> {
        if !self.bindings.contains_key(rel) {
            let parsed = match read(self.graph.workspace, rel)? {
                Some(source) => bindings(&source)
                    .map_err(|error| DxError::failure(format!("{rel}: {error}")))?,
                None => BTreeMap::new(),
            };
            self.bindings.insert(rel.to_owned(), parsed);
        }
        Ok(self
            .bindings
            .get(rel)
            .and_then(|bindings| bindings.get(name))
            .cloned())
    }

    /// The file, package and name that define `name` of `rel`, following loads
    /// and aliases within the workspace. Each file on the way goes to `via`.
    fn definition(
        &mut self,
        rel: &str,
        package: &str,
        name: &str,
        via: &mut BTreeSet<String>,
        depth: usize,
    ) -> Result<Option<(String, String, String)>, DxError> {
        if depth > MAX_DEPTH {
            return Ok(None);
        }
        via.insert(rel.to_owned());
        match self.binding(rel, name)? {
            Some(Binding::Load { module, symbol }) => {
                match label_path(&module, package, &self.graph.names) {
                    Some((rel, package)) => {
                        self.definition(&rel, &package, &symbol, via, depth + 1)
                    }
                    None => Ok(None),
                }
            }
            Some(Binding::Alias(other)) => self.definition(rel, package, &other, via, depth + 1),
            Some(_) => Ok(Some((rel.to_owned(), package.to_owned(), name.to_owned()))),
            None => Ok(None),
        }
    }

    /// What calling `name` of `rel` runs. Each file on the way goes to `via`.
    fn target(
        &mut self,
        rel: &str,
        package: &str,
        name: &str,
        via: &mut BTreeSet<String>,
        depth: usize,
    ) -> Result<Target, DxError> {
        if depth > MAX_DEPTH {
            return Ok(Target::Other);
        }
        via.insert(rel.to_owned());
        Ok(match self.binding(rel, name)? {
            None if QUIET_BUILTINS.contains(&name) => Target::Quiet,
            None => Target::Other,
            Some(Binding::Def) => Target::Def(rel.to_owned(), package.to_owned(), name.to_owned()),
            Some(Binding::Load { module, symbol }) => {
                match label_path(&module, package, &self.graph.names) {
                    Some((rel, package)) => self.target(&rel, &package, &symbol, via, depth + 1)?,
                    None if module.starts_with(BAZEL_TOOLS_REPO)
                        && BAZEL_TOOLS_RULES.contains(&symbol.as_str()) =>
                    {
                        Target::Rule
                    }
                    None => Target::Other,
                }
            }
            Some(Binding::Alias(other)) => self.target(rel, package, &other, via, depth + 1)?,
            Some(Binding::Call { callee, .. }) if callee == "repository_rule" => Target::Rule,
            Some(_) => Target::Other,
        })
    }

    fn closure(
        &mut self,
        rel: &str,
        package: &str,
        name: &str,
    ) -> Result<BTreeSet<String>, DxError> {
        let key = (rel.to_owned(), name.to_owned());
        if let Some(files) = self.closures.get(&key) {
            return Ok(files.clone());
        }
        let files = self.graph.symbol_closure(rel, package, name)?;
        self.closures.insert(key, files.clone());
        Ok(files)
    }

    fn files(&mut self, frame: &Frame, reads: &Reads) -> Result<BTreeSet<String>, DxError> {
        let mut files = BTreeSet::new();
        for name in &reads.globals {
            files.extend(self.closure(&frame.rel, &frame.package, name)?);
        }
        for param in &reads.params {
            if let Some((param_files, _)) = frame.params.get(param) {
                files.extend(param_files.iter().cloned());
            }
        }
        Ok(files)
    }

    fn known(&mut self, frame: &Frame, value: &Value, depth: usize) -> Result<Known, DxError> {
        Ok(match value {
            Value::Str(values) => Known::Str(values.clone()),
            Value::Tag(class) => Known::Tag(class.clone()),
            Value::Param(param) => frame
                .params
                .get(param)
                .map_or(Known::Unknown, |(_, known)| known.clone()),
            Value::Global(name) => self.constant(&frame.rel, &frame.package, name, depth)?,
            Value::Attr(base, attr) => match self.known(frame, base, depth)? {
                Known::Tag(class) => self.tag_values(&class, attr),
                Known::Str(_) | Known::Unknown => Known::Unknown,
            },
            Value::Unknown => Known::Unknown,
        })
    }

    fn constant(
        &mut self,
        rel: &str,
        package: &str,
        name: &str,
        depth: usize,
    ) -> Result<Known, DxError> {
        if depth > MAX_DEPTH {
            return Ok(Known::Unknown);
        }
        Ok(
            match self.definition(rel, package, name, &mut BTreeSet::new(), depth)? {
                Some((rel, _, name)) => match self.binding(&rel, &name)? {
                    Some(Binding::Str(value)) => Known::Str(BTreeSet::from([value])),
                    _ => Known::Unknown,
                },
                None => Known::Unknown,
            },
        )
    }

    /// The values of `attr` across the tags of `class`, when every tag sets it
    /// to a literal.
    fn tag_values(&self, class: &str, attr: &str) -> Known {
        let values: Option<BTreeSet<String>> = self
            .tags
            .get(class)
            .into_iter()
            .flatten()
            .map(|call| {
                (!call.unpacked)
                    .then(|| call.str(attr).map(str::to_owned))
                    .flatten()
            })
            .collect();
        values.map_or(Known::Unknown, Known::Str)
    }

    fn walk(
        &mut self,
        frame: Frame,
        def: &str,
        inherited: &BTreeSet<String>,
    ) -> Result<(), DxError> {
        let mut here = inherited.clone();
        here.insert(frame.rel.clone());
        let key = (frame.rel.clone(), def.to_owned());
        let source = self.source(&frame.rel)?;
        let flow = function(&source, def)
            .map_err(|error| DxError::failure(format!("{}: {error}", frame.rel)))?;
        let (Some(flow), false) = (
            flow,
            frame.stack.contains(&key) || frame.stack.len() > MAX_DEPTH,
        ) else {
            here.extend(self.closure(&frame.rel, &frame.package, def)?);
            self.out.push(Creator {
                names: None,
                files: here,
            });
            return Ok(());
        };
        if flow.opaque {
            here.extend(self.closure(&frame.rel, &frame.package, def)?);
            self.out.push(Creator {
                names: None,
                files: here,
            });
            return Ok(());
        }
        let mut frame = frame;
        frame.stack.push(key);
        for reads in flow.writes.values() {
            let mut files = here.clone();
            files.extend(self.files(&frame, reads)?);
            self.out.push(Creator { names: None, files });
        }
        for call in &flow.calls {
            self.call(&frame, call, &here)?;
        }
        Ok(())
    }

    fn call(
        &mut self,
        frame: &Frame,
        call: &FlowCall,
        here: &BTreeSet<String>,
    ) -> Result<(), DxError> {
        let mut base = here.clone();
        base.extend(self.files(frame, &call.control)?);
        let mut args = BTreeSet::new();
        for arg in call
            .positional
            .iter()
            .chain(call.named.iter().map(|(_, arg)| arg))
        {
            args.extend(self.files(frame, &arg.reads)?);
        }
        if let Some(unpacked) = &call.unpacked {
            args.extend(self.files(frame, unpacked)?);
        }
        let (target, callee) = match &call.callee {
            Callee::Global(name) => {
                let mut via = BTreeSet::new();
                let target = self.target(&frame.rel, &frame.package, name, &mut via, 0)?;
                base.extend(via);
                (target, name)
            }
            Callee::Member(receiver, _) => {
                if self.quiet_receiver(frame, receiver)? {
                    return Ok(());
                }
                (Target::Other, receiver)
            }
            Callee::Value => {
                base.extend(args);
                self.out.push(Creator {
                    names: None,
                    files: base,
                });
                return Ok(());
            }
        };
        match target {
            Target::Quiet => Ok(()),
            Target::Def(rel, package, def) => {
                let params = self.bind(frame, call, &rel, &package, &def)?;
                let callee_frame = Frame {
                    rel,
                    package,
                    params,
                    stack: frame.stack.clone(),
                };
                self.walk(callee_frame, &def, &base)
            }
            Target::Rule => {
                base.extend(args);
                base.extend(self.closure(&frame.rel, &frame.package, callee)?);
                let names = match call.named.iter().find(|(name, _)| name == "name") {
                    Some((_, arg)) if call.unpacked.is_none() => {
                        match self.known(frame, &arg.value, 0)? {
                            Known::Str(names) => Some(names),
                            Known::Tag(_) | Known::Unknown => None,
                        }
                    }
                    _ => None,
                };
                self.out.push(Creator { names, files: base });
                Ok(())
            }
            Target::Other => {
                base.extend(args);
                base.extend(self.closure(&frame.rel, &frame.package, callee)?);
                self.out.push(Creator {
                    names: None,
                    files: base,
                });
                Ok(())
            }
        }
    }

    /// Whether no method of the global `receiver` can create a repository: it
    /// is a quiet builtin module or a string.
    fn quiet_receiver(&mut self, frame: &Frame, receiver: &str) -> Result<bool, DxError> {
        if QUIET_MODULES.contains(&receiver) && self.binding(&frame.rel, receiver)?.is_none() {
            return Ok(true);
        }
        Ok(matches!(
            self.constant(&frame.rel, &frame.package, receiver, 0)?,
            Known::Str(_)
        ))
    }

    /// Binds the parameters of `def` to what the call passes: the files each
    /// argument reads and its value when it is known.
    fn bind(
        &mut self,
        frame: &Frame,
        call: &FlowCall,
        rel: &str,
        package: &str,
        def: &str,
    ) -> Result<BTreeMap<String, (BTreeSet<String>, Known)>, DxError> {
        let source = self.source(rel)?;
        let Some(callee) =
            function(&source, def).map_err(|error| DxError::failure(format!("{rel}: {error}")))?
        else {
            return Ok(BTreeMap::new());
        };
        let unpacked = match &call.unpacked {
            Some(reads) => Some(self.files(frame, reads)?),
            None => None,
        };
        let mut params = BTreeMap::new();
        let mut positional = call.positional.iter();
        let mut named: Vec<_> = call.named.iter().collect();
        let mut extra_files = BTreeSet::new();
        let normal: BTreeSet<&str> = callee
            .params
            .iter()
            .filter(|param| param.kind == ParamKind::Normal)
            .map(|param| param.name.as_str())
            .collect();
        for param in &callee.params {
            let bound = match param.kind {
                ParamKind::Normal => {
                    let arg = positional.next().or_else(|| {
                        let index = named.iter().position(|(name, _)| *name == param.name)?;
                        Some(&named.remove(index).1)
                    });
                    match arg {
                        Some(arg) => (
                            self.files(frame, &arg.reads)?,
                            self.known(frame, &arg.value, 0)?,
                        ),
                        None => match &param.default {
                            Some(default) => {
                                let default_frame = Frame {
                                    rel: rel.to_owned(),
                                    package: package.to_owned(),
                                    ..Frame::default()
                                };
                                (
                                    self.files(&default_frame, &default.reads)?,
                                    self.known(&default_frame, &default.value, 0)?,
                                )
                            }
                            None => (BTreeSet::new(), Known::Unknown),
                        },
                    }
                }
                ParamKind::Args | ParamKind::KwArgs => (BTreeSet::new(), Known::Unknown),
            };
            params.insert(param.name.clone(), bound);
        }
        for arg in positional {
            extra_files.extend(self.files(frame, &arg.reads)?);
        }
        for (name, arg) in named {
            if !normal.contains(name.as_str()) {
                extra_files.extend(self.files(frame, &arg.reads)?);
            }
        }
        for param in &callee.params {
            let Some((files, known)) = params.get_mut(&param.name) else {
                continue;
            };
            if param.kind != ParamKind::Normal {
                files.extend(extra_files.iter().cloned());
            }
            if let Some(unpacked) = &unpacked {
                files.extend(unpacked.iter().cloned());
                *known = Known::Unknown;
            }
        }
        Ok(params)
    }
}
