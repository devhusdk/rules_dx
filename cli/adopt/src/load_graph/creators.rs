use alloc::collections::{BTreeMap, BTreeSet};

use dx_error::DxError;
use dx_module_bazel::Call;
use dx_module_bazel::flow::{Binding, Callee, FlowCall, ParamKind, Reads, Value};

use super::{LoadGraph, label_path};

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

const QUIET_MODULES: &[&str] = &["json"];

const BAZEL_TOOLS_REPO: &str = "@bazel_tools//tools/build_defs/repo:";

const BAZEL_TOOLS_RULES: &[&str] = &[
    "git_repository",
    "http_archive",
    "http_file",
    "http_jar",
    "new_git_repository",
];

const MAX_DEPTH: usize = 32;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Creator {
    pub(super) files: BTreeSet<String>,
    pub(super) names: Option<BTreeSet<String>>,
}

#[derive(Clone, Debug)]
enum Known {
    Str(BTreeSet<String>),
    Tag(String),
    Unknown,
}

enum Target {
    Def(String, String, String),
    Other,
    Quiet,
    Rule,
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
    out: Vec<Creator>,
    tags: &'g BTreeMap<String, Vec<&'g Call>>,
}

impl<'g, 'a> Creators<'g, 'a> {
    fn bind(
        &mut self,
        frame: &Frame,
        call: &FlowCall,
        rel: &str,
        package: &str,
        def: &str,
    ) -> Result<BTreeMap<String, (BTreeSet<String>, Known)>, DxError> {
        let Some(callee) = self.graph.function_of(rel, def)? else {
            return Ok(BTreeMap::new());
        };
        let unpacked = match call.unpacked {
            Some(ref reads) => Some(self.files(frame, reads)?),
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
                        let index = named.iter().position(|entry| entry.0 == param.name)?;
                        Some(&named.remove(index).1)
                    });
                    match arg {
                        Some(found) => (
                            self.files(frame, &found.reads)?,
                            self.known(frame, &found.value, 0)?,
                        ),
                        None => match param.default {
                            Some(ref default) => {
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
        for entry in named {
            if !normal.contains(entry.0.as_str()) {
                extra_files.extend(self.files(frame, &entry.1.reads)?);
            }
        }
        for param in &callee.params {
            let Some(entry) = params.get_mut(&param.name) else {
                continue;
            };
            if param.kind != ParamKind::Normal {
                entry.0.extend(extra_files.iter().cloned());
            }
            if let Some(unpacked_files) = unpacked.as_ref() {
                entry.0.extend(unpacked_files.iter().cloned());
                entry.1 = Known::Unknown;
            }
        }
        Ok(params)
    }

    fn binding(&mut self, rel: &str, name: &str) -> Result<Option<Binding>, DxError> {
        Ok(self.graph.bindings_of(rel)?.get(name).cloned())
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
            .chain(call.named.iter().map(|named| &named.1))
        {
            args.extend(self.files(frame, &arg.reads)?);
        }
        if let Some(unpacked) = call.unpacked.as_ref() {
            args.extend(self.files(frame, unpacked)?);
        }
        let (target, callee) = match call.callee {
            Callee::Global(ref name) => {
                let mut via = BTreeSet::new();
                let target = self.target(&frame.rel, &frame.package, name, &mut via, 0)?;
                base.extend(via);
                (target, name)
            }
            Callee::Member(ref receiver, _) => {
                if self.quiet_receiver(frame, receiver)? {
                    return Ok(());
                }
                (Target::Other, receiver)
            }
            Callee::Value => {
                base.extend(args);
                self.out.push(Creator {
                    files: base,
                    names: None,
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
                let names = match call.named.iter().find(|named| named.0 == "name") {
                    Some(named) if call.unpacked.is_none() => {
                        match self.known(frame, &named.1.value, 0)? {
                            Known::Str(names) => Some(names),
                            Known::Tag(_) | Known::Unknown => None,
                        }
                    }
                    _ => None,
                };
                self.out.push(Creator { files: base, names });
                Ok(())
            }
            Target::Other => {
                base.extend(args);
                base.extend(self.closure(&frame.rel, &frame.package, callee)?);
                self.out.push(Creator {
                    files: base,
                    names: None,
                });
                Ok(())
            }
        }
    }

    fn closure(
        &mut self,
        rel: &str,
        package: &str,
        name: &str,
    ) -> Result<BTreeSet<String>, DxError> {
        self.graph.symbol_closure(rel, package, name)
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
                Some((def_rel, _, def_name)) => match self.binding(&def_rel, &def_name)? {
                    Some(Binding::Str(value)) => Known::Str(BTreeSet::from([value])),
                    _ => Known::Unknown,
                },
                None => Known::Unknown,
            },
        )
    }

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
                    Some((next_rel, next_package)) => {
                        self.definition(&next_rel, &next_package, &symbol, via, depth + 1)
                    }
                    None => Ok(None),
                }
            }
            Some(Binding::Alias(other)) => self.definition(rel, package, &other, via, depth + 1),
            Some(_) => Ok(Some((rel.to_owned(), package.to_owned(), name.to_owned()))),
            None => Ok(None),
        }
    }

    pub(super) fn extension(
        mut self,
        rel: &str,
        package: &str,
        symbol: &str,
    ) -> Result<Option<Vec<Creator>>, DxError> {
        let mut chain = BTreeSet::new();
        let Some((def_rel, def_package, def_symbol)) =
            self.definition(rel, package, symbol, &mut chain, 0)?
        else {
            return Ok(None);
        };
        let Some(Binding::Call {
            callee,
            implementation: Some(implementation),
        }) = self.binding(&def_rel, &def_symbol)?
        else {
            return Ok(None);
        };
        if callee != "module_extension" {
            return Ok(None);
        }
        let Some((impl_rel, impl_package, impl_name)) =
            self.definition(&def_rel, &def_package, &implementation, &mut chain, 0)?
        else {
            return Ok(None);
        };
        if self.binding(&impl_rel, &impl_name)? != Some(Binding::Def) {
            return Ok(None);
        }
        let globals = self
            .graph
            .globals_of(&def_rel)?
            .ok_or_else(|| DxError::failure(format!("{def_rel} is loaded but missing")))?;
        let mut header = chain;
        for name in globals.reads.get(&def_symbol).into_iter().flatten() {
            if *name != implementation && *name != def_symbol {
                header.extend(self.closure(&def_rel, &def_package, name)?);
            }
        }
        self.out.push(Creator {
            files: header,
            names: None,
        });
        let frame = Frame {
            rel: impl_rel,
            package: impl_package,
            ..Frame::default()
        };
        self.walk(frame, &impl_name, &BTreeSet::new())?;
        Ok(Some(self.out))
    }

    fn files(&mut self, frame: &Frame, reads: &Reads) -> Result<BTreeSet<String>, DxError> {
        let mut files = BTreeSet::new();
        for name in &reads.globals {
            files.extend(self.closure(&frame.rel, &frame.package, name)?);
        }
        for param in &reads.params {
            if let Some(entry) = frame.params.get(param) {
                files.extend(entry.0.iter().cloned());
            }
        }
        Ok(files)
    }

    fn known(&mut self, frame: &Frame, value: &Value, depth: usize) -> Result<Known, DxError> {
        Ok(match *value {
            Value::Str(ref values) => Known::Str(values.clone()),
            Value::Tag(ref class) => Known::Tag(class.clone()),
            Value::Param(ref param) => frame
                .params
                .get(param)
                .map_or(Known::Unknown, |entry| entry.1.clone()),
            Value::Global(ref name) => self.constant(&frame.rel, &frame.package, name, depth)?,
            Value::Attr(ref base, ref attr) => match self.known(frame, base, depth)? {
                Known::Tag(class) => self.tag_values(&class, attr),
                Known::Str(_) | Known::Unknown => Known::Unknown,
            },
            Value::Unknown => Known::Unknown,
        })
    }

    pub(super) const fn new(
        graph: &'g LoadGraph<'a>,
        tags: &'g BTreeMap<String, Vec<&'g Call>>,
    ) -> Self {
        Self {
            graph,
            out: Vec::new(),
            tags,
        }
    }

    fn quiet_receiver(&mut self, frame: &Frame, receiver: &str) -> Result<bool, DxError> {
        if QUIET_MODULES.contains(&receiver) && self.binding(&frame.rel, receiver)?.is_none() {
            return Ok(true);
        }
        Ok(matches!(
            self.constant(&frame.rel, &frame.package, receiver, 0)?,
            Known::Str(_)
        ))
    }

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
                    Some((next_rel, next_package)) => {
                        self.target(&next_rel, &next_package, &symbol, via, depth + 1)?
                    }
                    None if module.starts_with(BAZEL_TOOLS_REPO)
                        && BAZEL_TOOLS_RULES.contains(&symbol.as_str()) =>
                    {
                        Target::Rule
                    }
                    None => Target::Other,
                }
            }
            Some(Binding::Alias(other)) => self.target(rel, package, &other, via, depth + 1)?,
            Some(Binding::Call {
                callee,
                implementation: _implementation,
            }) if callee == "repository_rule" => Target::Rule,
            Some(_) => Target::Other,
        })
    }

    fn walk(
        &mut self,
        mut frame: Frame,
        def: &str,
        inherited: &BTreeSet<String>,
    ) -> Result<(), DxError> {
        let mut here = inherited.clone();
        here.insert(frame.rel.clone());
        let key = (frame.rel.clone(), def.to_owned());
        let stacked = frame.stack.contains(&key) || frame.stack.len() > MAX_DEPTH;
        let function = self.graph.function_of(&frame.rel, def)?;
        let Some(flow) = function.filter(|_| !stacked) else {
            here.extend(self.closure(&frame.rel, &frame.package, def)?);
            self.out.push(Creator {
                files: here,
                names: None,
            });
            return Ok(());
        };
        if flow.opaque {
            here.extend(self.closure(&frame.rel, &frame.package, def)?);
            self.out.push(Creator {
                files: here,
                names: None,
            });
            return Ok(());
        }
        frame.stack.push(key);
        for reads in flow.writes.values() {
            let mut files = here.clone();
            files.extend(self.files(&frame, reads)?);
            self.out.push(Creator { files, names: None });
        }
        for call in &flow.calls {
            self.call(&frame, call, &here)?;
        }
        Ok(())
    }
}
