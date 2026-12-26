use crate::ApiError;
use crate::upstream::Forwarded;
use core::mem;
use stardoc_output_proto::stardoc_output::{
    AttributeInfo, AttributeType, FunctionParamInfo, FunctionParamRole, ModuleInfo, OriginKey,
    StarlarkFunctionInfo,
};

const REPOSITORY: &str = "@rules_dx//";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Extension,
    Function,
    Macro,
    Provider,
    RepositoryRule,
    Rule,
}

#[derive(Clone, Debug)]
pub(crate) struct Param {
    pub(crate) default: String,
    pub(crate) doc: String,
    pub(crate) kind: Option<&'static str>,
    pub(crate) name: String,
    pub(crate) required: bool,
    pub(crate) values: Vec<String>,
}

#[derive(Debug)]
pub(crate) struct Tag {
    pub(crate) doc: String,
    pub(crate) name: String,
    pub(crate) params: Vec<Param>,
}

#[derive(Debug)]
pub(crate) struct Symbol {
    pub(crate) doc: String,
    pub(crate) file: String,
    pub(crate) forwarded: Option<Forwarded>,
    pub(crate) group: String,
    pub(crate) kind: Kind,
    pub(crate) name: String,
    pub(crate) params: Vec<Param>,
    pub(crate) rest: Option<String>,
    pub(crate) source: Option<String>,
    pub(crate) tags: Vec<Tag>,
}

impl Symbol {
    pub(crate) const fn makes_targets(&self) -> bool {
        matches!(self.kind, Kind::Macro | Kind::Rule)
    }

    pub(crate) fn show_attributes_of(&mut self, rule: Self) {
        self.rest = None;
        let own = mem::replace(&mut self.params, rule.params);
        for param in own {
            if let Some(shown) = self
                .params
                .iter_mut()
                .find(|shown| shown.name == param.name)
            {
                shown.default = param.default;
                shown.required = param.required;
                if !param.doc.is_empty() {
                    shown.doc = param.doc;
                }
            } else {
                self.params.push(Param {
                    kind: Some(type_name(AttributeType::Unknown)),
                    ..param
                });
            }
        }
        sort(&mut self.params);
    }
}

pub(crate) fn symbols(module: &ModuleInfo) -> Result<Vec<Symbol>, ApiError> {
    let file = module.file.as_str();
    if let Some(name) = unsupported(module) {
        return Err(ApiError::Unsupported {
            file: file.to_owned(),
            name,
        });
    }
    let group = file
        .strip_prefix(REPOSITORY)
        .and_then(|path| path.split(['/', ':']).next())
        .filter(|group| !group.is_empty())
        .ok_or_else(|| ApiError::NoGroup {
            file: file.to_owned(),
        })?;
    let symbol = |kind, name: &str, doc: &str, origin: Option<&OriginKey>| Symbol {
        doc: doc.to_owned(),
        file: file.to_owned(),
        forwarded: None,
        group: group.to_owned(),
        kind,
        name: name.to_owned(),
        params: Vec::new(),
        rest: None,
        source: origin.and_then(source_path),
        tags: Vec::new(),
    };
    let rules = module.rule_info.iter().map(|rule| Symbol {
        params: attributes(&rule.attribute),
        ..symbol(
            Kind::Rule,
            &rule.rule_name,
            &rule.doc_string,
            rule.origin_key.as_ref(),
        )
    });
    let repository_rules = module.repository_rule_info.iter().map(|rule| Symbol {
        params: attributes(&rule.attribute),
        ..symbol(
            Kind::RepositoryRule,
            &rule.rule_name,
            &rule.doc_string,
            rule.origin_key.as_ref(),
        )
    });
    let functions = module.func_info.iter().map(|function| {
        let named = function.parameter.iter().any(|param| param.name == "name");
        Symbol {
            params: parameters(function),
            rest: function
                .parameter
                .iter()
                .find(|param| param.role() == FunctionParamRole::ParamRoleKwargs)
                .map(|param| param.name.clone()),
            ..symbol(
                if named { Kind::Macro } else { Kind::Function },
                &function.function_name,
                &function.doc_string,
                function.origin_key.as_ref(),
            )
        }
    });
    let providers = module.provider_info.iter().map(|provider| Symbol {
        params: provider
            .field_info
            .iter()
            .map(|field| Param {
                default: String::new(),
                doc: field.doc_string.clone(),
                kind: None,
                name: field.name.clone(),
                required: false,
                values: Vec::new(),
            })
            .collect(),
        ..symbol(
            Kind::Provider,
            &provider.provider_name,
            &provider.doc_string,
            provider.origin_key.as_ref(),
        )
    });
    let extensions = module.module_extension_info.iter().map(|extension| Symbol {
        tags: extension
            .tag_class
            .iter()
            .map(|tag| Tag {
                doc: tag.doc_string.clone(),
                name: tag.tag_name.clone(),
                params: attributes(&tag.attribute),
            })
            .collect(),
        ..symbol(
            Kind::Extension,
            &extension.extension_name,
            &extension.doc_string,
            extension.origin_key.as_ref(),
        )
    });
    Ok(rules
        .chain(repository_rules)
        .chain(functions)
        .chain(providers)
        .chain(extensions)
        .collect())
}

fn unsupported(module: &ModuleInfo) -> Option<String> {
    let aspects = module.aspect_info.iter().map(|info| &info.aspect_name);
    let macros = module.macro_info.iter().map(|info| &info.macro_name);
    let others = module
        .starlark_other_symbol_info
        .iter()
        .map(|info| &info.name);
    let varargs = module.func_info.iter().filter_map(|function| {
        function
            .parameter
            .iter()
            .any(|param| param.role() == FunctionParamRole::ParamRoleVarargs)
            .then_some(&function.function_name)
    });
    aspects
        .chain(macros)
        .chain(others)
        .chain(varargs)
        .next()
        .cloned()
}

fn source_path(origin: &OriginKey) -> Option<String> {
    let (package, file) = origin.file.strip_prefix(REPOSITORY)?.split_once(':')?;
    Some(if package.is_empty() {
        file.to_owned()
    } else {
        format!("{package}/{file}")
    })
}

pub(crate) fn exported(module: &ModuleInfo) -> impl Iterator<Item = (&str, Vec<Param>)> {
    let rules = module
        .rule_info
        .iter()
        .map(|rule| (rule.rule_name.as_str(), attributes(&rule.attribute)));
    let functions = module
        .func_info
        .iter()
        .map(|function| (function.function_name.as_str(), parameters(function)));
    let macros = module.macro_info.iter().map(|info| {
        let own: Vec<AttributeInfo> = info
            .attribute
            .iter()
            .filter(|attribute| !attribute.natively_defined)
            .cloned()
            .collect();
        (info.macro_name.as_str(), attributes(&own))
    });
    rules.chain(functions).chain(macros)
}

fn parameters(function: &StarlarkFunctionInfo) -> Vec<Param> {
    function
        .parameter
        .iter()
        .filter(|param| param.role() != FunctionParamRole::ParamRoleKwargs)
        .map(parameter)
        .collect()
}

fn parameter(param: &FunctionParamInfo) -> Param {
    Param {
        default: param.default_value.clone(),
        doc: param.doc_string.clone(),
        kind: None,
        name: param.name.clone(),
        required: param.mandatory,
        values: Vec::new(),
    }
}

fn attributes(infos: &[AttributeInfo]) -> Vec<Param> {
    let mut params: Vec<Param> = infos
        .iter()
        .map(|info| Param {
            default: info.default_value.clone(),
            doc: info.doc_string.clone(),
            kind: Some(type_name(info.r#type())),
            name: info.name.clone(),
            required: info.mandatory,
            values: info.values.clone(),
        })
        .collect();
    sort(&mut params);
    params
}

fn sort(params: &mut [Param]) {
    params.sort_by_key(|param| (param.name != "name", !param.required));
}

pub(crate) const fn type_name(kind: AttributeType) -> &'static str {
    match kind {
        AttributeType::Unknown => "value",
        AttributeType::Name => "name",
        AttributeType::Int => "integer",
        AttributeType::Label => "label",
        AttributeType::String => "string",
        AttributeType::StringList => "list of strings",
        AttributeType::IntList => "list of integers",
        AttributeType::LabelList => "list of labels",
        AttributeType::Boolean => "boolean",
        AttributeType::LabelStringDict => "dictionary from label to string",
        AttributeType::StringDict => "dictionary from string to string",
        AttributeType::StringListDict => "dictionary from string to list of strings",
        AttributeType::Output => "output file",
        AttributeType::OutputList => "list of output files",
        AttributeType::LabelDictUnary => "dictionary from string to label",
        AttributeType::LabelListDict => "dictionary from string to list of labels",
    }
}
