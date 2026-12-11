extern crate alloc;

#[cfg(test)]
mod lib_tests;

use alloc::collections::{BTreeMap, BTreeSet};
use core::error::Error;
use core::fmt;
use std::path::Path;

use documentation_ir::proto::{
    DocIr, Extension, Param, Relations, Returns, SourceRef, Symbol, SymbolKind, Visibility,
};
use documentation_ir::tool::{
    FlagError, PathIoError, WriteShardError, flags as parse_flags, path_io,
    run_process as run_tool, write_shard,
};
use documentation_ir::{Error as IrError, escape_id_segment, validate_shard};
use prost::{DecodeError, Message as _};
use prost_types::field_descriptor_proto::{Label, Type};
use prost_types::{
    DescriptorProto, EnumDescriptorProto, FieldDescriptorProto, FileDescriptorProto,
    FileDescriptorSet, MessageOptions, ServiceDescriptorProto,
};

const LANGUAGE: &str = "protobuf";
const KEY_INCOMPLETE: &str = "protobuf.incomplete";

const FILE_MESSAGE: i32 = 4;
const FILE_ENUM: i32 = 5;
const FILE_SERVICE: i32 = 6;
const MESSAGE_FIELD: i32 = 2;
const MESSAGE_NESTED: i32 = 3;
const MESSAGE_ENUM: i32 = 4;
const ENUM_VALUE: i32 = 2;
const SERVICE_METHOD: i32 = 2;

#[derive(Debug)]
enum ArgsError {
    Flag(FlagError),
    NotPair { value: String },
    RepeatedSrc { name: String },
}

#[derive(Debug)]
enum ProtobufExtractError {
    InvalidIr(IrError),
    InvalidPackage { package: String },
    Malformed(DecodeError),
    NoPublicApi { package: String },
    NoSourceInfo { file: String },
    NotASource { file: String },
    Read(PathIoError),
    Write(WriteShardError),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Options {
    descriptor: String,
    generated: BTreeSet<String>,
    out: String,
    package: String,
    srcs: BTreeMap<String, String>,
}

struct Locations {
    by_path: BTreeMap<Vec<i32>, (String, u64)>,
}

struct Builder<'file> {
    file: &'file FileDescriptorProto,
    generated: bool,
    locations: Locations,
    maps: BTreeMap<String, (String, String)>,
    package: String,
    source: String,
    symbols: Vec<Symbol>,
}

impl fmt::Display for ArgsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Flag(ref error) => fmt::Display::fmt(error, f),
            Self::NotPair { ref value } => write!(f, "--src '{value}' is not PROTO=PATH"),
            Self::RepeatedSrc { ref name } => write!(f, "--src given twice for '{name}'"),
        }
    }
}

impl Error for ArgsError {
    fn cause(&self) -> Option<&dyn Error> {
        self.source()
    }

    fn description(&self) -> &'static str {
        "description() is deprecated; use Display"
    }

    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match *self {
            Self::Flag(ref error) => Some(error),
            Self::NotPair { .. } | Self::RepeatedSrc { .. } => None,
        }
    }
}

impl From<FlagError> for ArgsError {
    fn from(error: FlagError) -> Self {
        Self::Flag(error)
    }
}

impl fmt::Display for ProtobufExtractError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Read(ref error) => fmt::Display::fmt(error, f),
            Self::InvalidPackage { ref package } => write!(f, "invalid package '{package}'"),
            Self::Malformed(ref error) => write!(f, "descriptor set is malformed: {error}"),
            Self::NoSourceInfo { ref file } => write!(
                f,
                "{file} has no source info; run protoc with --include_source_info"
            ),
            Self::NotASource { ref file } => write!(
                f,
                "descriptor set holds '{file}', which is not one of the library's sources"
            ),
            Self::NoPublicApi { ref package } => write!(
                f,
                "descriptor set declares no Protobuf API of package '{package}'"
            ),
            Self::InvalidIr(ref error) => write!(f, "invalid IR: {error:?}"),
            Self::Write(ref error) => fmt::Display::fmt(error, f),
        }
    }
}

impl Error for ProtobufExtractError {
    fn cause(&self) -> Option<&dyn Error> {
        self.source()
    }

    fn description(&self) -> &'static str {
        "description() is deprecated; use Display"
    }

    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match *self {
            Self::Read(ref error) => Some(error),
            Self::Malformed(ref error) => Some(error),
            Self::Write(ref error) => Some(error),
            Self::InvalidPackage { .. }
            | Self::NoSourceInfo { .. }
            | Self::NotASource { .. }
            | Self::NoPublicApi { .. }
            | Self::InvalidIr(_) => None,
        }
    }
}

impl Locations {
    fn get(&self, path: &[i32]) -> (String, u64) {
        self.by_path.get(path).cloned().unwrap_or_default()
    }

    fn new(file: &FileDescriptorProto) -> Result<Self, ProtobufExtractError> {
        let Some(info) = file.source_code_info.as_ref() else {
            return Err(ProtobufExtractError::NoSourceInfo {
                file: file.name().to_owned(),
            });
        };
        let mut by_path = BTreeMap::new();
        for location in &info.location {
            let leading = location.leading_comments();
            let comment = if leading.trim().is_empty() {
                location.trailing_comments()
            } else {
                leading
            };
            let line = location.span.first().map_or(0, |first| {
                u64::try_from(*first).unwrap_or(0).saturating_add(1)
            });
            if !by_path.contains_key(&location.path) {
                drop(by_path.insert(location.path.clone(), (clean_comment(comment), line)));
            }
        }
        Ok(Self { by_path })
    }
}

struct Entry<'item> {
    segments: &'item [String],
    kind: SymbolKind,
    signature: String,
    path: &'item [i32],
    parent: Option<&'item [String]>,
    params: Vec<Param>,
    returns: Option<Returns>,
}

impl Builder<'_> {
    fn collect_maps(&mut self, prefix: &str, messages: &[DescriptorProto]) {
        for message in messages {
            let full = format!("{prefix}.{}", message.name());
            if message
                .options
                .as_ref()
                .is_some_and(MessageOptions::map_entry)
            {
                let key_field = message
                    .field
                    .iter()
                    .find(|candidate| candidate.number() == 1i32);
                let value_field = message
                    .field
                    .iter()
                    .find(|candidate| candidate.number() == 2i32);
                if let (Some(key), Some(value)) = (key_field, value_field) {
                    drop(self.maps.insert(
                        full.trim_start_matches('.').to_owned(),
                        (type_name(key), type_name(value)),
                    ));
                }
            }
            self.collect_maps(&full, &message.nested_type);
        }
    }

    fn enumeration(
        &mut self,
        scope: &[String],
        nested: bool,
        path: &[i32],
        item: &EnumDescriptorProto,
    ) {
        let mut segments = scope.to_vec();
        segments.push(item.name().to_owned());
        self.push(Entry {
            segments: &segments,
            kind: SymbolKind::Enum,
            signature: format!("enum {}", item.name()),
            path,
            parent: nested.then_some(scope),
            params: Vec::new(),
            returns: None,
        });
        for (index, value) in item.value.iter().enumerate() {
            let mut value_path = path.to_vec();
            value_path.extend([ENUM_VALUE, proto_index(index)]);
            let mut value_segments = segments.clone();
            value_segments.push(value.name().to_owned());
            self.push(Entry {
                segments: &value_segments,
                kind: SymbolKind::EnumVariant,
                signature: format!("{} = {};", value.name(), value.number()),
                path: &value_path,
                parent: Some(&segments),
                params: Vec::new(),
                returns: None,
            });
        }
    }

    fn message(&mut self, scope: &[String], nested: bool, path: &[i32], message: &DescriptorProto) {
        let mut segments = scope.to_vec();
        segments.push(message.name().to_owned());
        self.push(Entry {
            segments: &segments,
            kind: SymbolKind::Class,
            signature: format!("message {}", message.name()),
            path,
            parent: nested.then_some(scope),
            params: Vec::new(),
            returns: None,
        });
        for (index, field) in message.field.iter().enumerate() {
            let mut field_path = path.to_vec();
            field_path.extend([MESSAGE_FIELD, proto_index(index)]);
            let mut field_segments = segments.clone();
            field_segments.push(field.name().to_owned());
            let ty = type_name(field);
            let signature = if let Some((key, value)) = self.maps.get(&ty) {
                format!("map<{key}, {value}> {} = {};", field.name(), field.number())
            } else {
                let label = if field.label() == Label::Repeated {
                    "repeated "
                } else if field.proto3_optional() {
                    "optional "
                } else {
                    ""
                };
                format!("{label}{ty} {} = {};", field.name(), field.number())
            };
            self.push(Entry {
                segments: &field_segments,
                kind: SymbolKind::Field,
                signature,
                path: &field_path,
                parent: Some(&segments),
                params: Vec::new(),
                returns: None,
            });
        }
        for (index, child) in message.nested_type.iter().enumerate() {
            if child
                .options
                .as_ref()
                .is_some_and(MessageOptions::map_entry)
            {
                continue;
            }
            let mut nested_path = path.to_vec();
            nested_path.extend([MESSAGE_NESTED, proto_index(index)]);
            self.message(&segments, true, &nested_path, child);
        }
        for (index, child) in message.enum_type.iter().enumerate() {
            let mut nested_path = path.to_vec();
            nested_path.extend([MESSAGE_ENUM, proto_index(index)]);
            self.enumeration(&segments, true, &nested_path, child);
        }
    }

    fn push(&mut self, entry: Entry<'_>) {
        let Entry {
            segments,
            kind,
            signature,
            path,
            parent,
            params,
            returns,
        } = entry;
        let (doc, line) = self.locations.get(path);
        let id_of = |ids: &[String]| {
            format!(
                "{LANGUAGE}:{}:{}",
                self.package,
                ids.iter()
                    .map(|segment| escape_id_segment(segment))
                    .collect::<Vec<_>>()
                    .join(".")
            )
        };
        let mut extensions = Vec::new();
        if doc.is_empty() {
            extensions.push(Extension {
                key: KEY_INCOMPLETE.to_owned(),
                value: b"doc".to_vec(),
            });
        }
        self.symbols.push(Symbol {
            id: id_of(segments),
            kind: i32::from(kind),
            signature_text: signature,
            doc_markdown: doc,
            params,
            returns,
            source: Some(SourceRef {
                file: self.source.clone(),
                line,
                generated: self.generated,
            }),
            visibility: i32::from(Visibility::Public),
            relations: parent.map(|owner| Relations {
                member_of: vec![id_of(owner)],
                implements: Vec::new(),
                reexported_as: Vec::new(),
            }),
            extensions,
            display_name: segments.join("."),
            ..Symbol::default()
        });
    }

    fn service(
        &mut self,
        scope: &[String],
        nested: bool,
        path: &[i32],
        item: &ServiceDescriptorProto,
    ) {
        let mut segments = scope.to_vec();
        segments.push(item.name().to_owned());
        self.push(Entry {
            segments: &segments,
            kind: SymbolKind::Interface,
            signature: format!("service {}", item.name()),
            path,
            parent: nested.then_some(scope),
            params: Vec::new(),
            returns: None,
        });
        for (index, method) in item.method.iter().enumerate() {
            let mut method_path = path.to_vec();
            method_path.extend([SERVICE_METHOD, proto_index(index)]);
            let mut method_segments = segments.clone();
            method_segments.push(method.name().to_owned());
            let input = method.input_type().trim_start_matches('.').to_owned();
            let output = method.output_type().trim_start_matches('.').to_owned();
            let in_stream = if method.client_streaming() {
                "stream "
            } else {
                ""
            };
            let out_stream = if method.server_streaming() {
                "stream "
            } else {
                ""
            };
            let signature = format!(
                "rpc {}({in_stream}{input}) returns ({out_stream}{output});",
                method.name()
            );
            self.push(Entry {
                segments: &method_segments,
                kind: SymbolKind::Method,
                signature,
                path: &method_path,
                parent: Some(&segments),
                params: vec![Param {
                    name: "request".to_owned(),
                    r#type: format!("{in_stream}{input}"),
                    doc: String::new(),
                }],
                returns: Some(Returns {
                    r#type: format!("{out_stream}{output}"),
                    doc: String::new(),
                }),
            });
        }
    }
}

#[inline]
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    run_tool("protobuf_extract", usage(), parse, run, args)
}

const fn usage() -> &'static str {
    "usage: protobuf_extract --descriptor FILE --package NAME --out FILE --src PROTO=PATH... [--generated PROTO]..."
}

fn parse(args: &[String]) -> Result<Options, ArgsError> {
    let mut flags = parse_flags(
        args,
        &["--src", "--generated", "--descriptor", "--package", "--out"],
    )?;
    let descriptor = flags.one("--descriptor")?;
    let package = flags.one("--package")?;
    let out = flags.one("--out")?;
    let mut options = Options {
        descriptor,
        out,
        package,
        ..Options::default()
    };
    for value in flags.many("--src") {
        let Some((name, path)) = value
            .split_once('=')
            .filter(|&(name, path)| !name.is_empty() && !path.is_empty())
        else {
            return Err(ArgsError::NotPair { value });
        };
        if options
            .srcs
            .insert(name.to_owned(), path.to_owned())
            .is_some()
        {
            return Err(ArgsError::RepeatedSrc {
                name: name.to_owned(),
            });
        }
    }
    options.generated.extend(flags.many("--generated"));
    Ok(options)
}

fn run(options: &Options) -> Result<(), ProtobufExtractError> {
    let bytes =
        path_io::read(Path::new(&options.descriptor)).map_err(ProtobufExtractError::Read)?;
    let shard = convert(&bytes, options)?;
    write_shard(&options.out, &shard).map_err(ProtobufExtractError::Write)
}

fn clean_comment(text: &str) -> String {
    let normalized = text.replace("\r\n", "\n");
    let lines: Vec<&str> = normalized
        .lines()
        .map(|line| line.strip_prefix(' ').unwrap_or(line))
        .collect();
    lines.join("\n").trim().to_owned()
}

fn type_name(field: &FieldDescriptorProto) -> String {
    match field.r#type() {
        Type::Double => "double".to_owned(),
        Type::Float => "float".to_owned(),
        Type::Int64 => "int64".to_owned(),
        Type::Uint64 => "uint64".to_owned(),
        Type::Int32 => "int32".to_owned(),
        Type::Fixed64 => "fixed64".to_owned(),
        Type::Fixed32 => "fixed32".to_owned(),
        Type::Bool => "bool".to_owned(),
        Type::String => "string".to_owned(),
        Type::Bytes => "bytes".to_owned(),
        Type::Uint32 => "uint32".to_owned(),
        Type::Sfixed32 => "sfixed32".to_owned(),
        Type::Sfixed64 => "sfixed64".to_owned(),
        Type::Sint32 => "sint32".to_owned(),
        Type::Sint64 => "sint64".to_owned(),
        Type::Group | Type::Message | Type::Enum => {
            field.type_name().trim_start_matches('.').to_owned()
        }
    }
}

fn convert(descriptor: &[u8], options: &Options) -> Result<DocIr, ProtobufExtractError> {
    let package = options.package.as_str();
    if package.is_empty() || package.contains(':') || package.chars().any(char::is_whitespace) {
        return Err(ProtobufExtractError::InvalidPackage {
            package: package.to_owned(),
        });
    }
    let set = FileDescriptorSet::decode(descriptor).map_err(ProtobufExtractError::Malformed)?;
    let mut symbols = Vec::new();
    for file in &set.file {
        let Some(source) = options.srcs.get(file.name()) else {
            return Err(ProtobufExtractError::NotASource {
                file: file.name().to_owned(),
            });
        };
        let mut builder = Builder {
            file,
            generated: options.generated.contains(file.name()),
            locations: Locations::new(file)?,
            maps: BTreeMap::new(),
            package: package.to_owned(),
            source: source.clone(),
            symbols: Vec::new(),
        };
        let proto_package = builder.file.package().to_owned();
        let scope: Vec<String> = proto_package
            .split('.')
            .filter(|part| !part.is_empty())
            .map(str::to_owned)
            .collect();
        let prefix = if proto_package.is_empty() {
            String::new()
        } else {
            format!(".{proto_package}")
        };
        builder.collect_maps(&prefix, &file.message_type);
        for (index, message) in file.message_type.iter().enumerate() {
            builder.message(&scope, false, &[FILE_MESSAGE, proto_index(index)], message);
        }
        for (index, item) in file.enum_type.iter().enumerate() {
            builder.enumeration(&scope, false, &[FILE_ENUM, proto_index(index)], item);
        }
        for (index, item) in file.service.iter().enumerate() {
            builder.service(&scope, false, &[FILE_SERVICE, proto_index(index)], item);
        }
        symbols.append(&mut builder.symbols);
    }
    if symbols.is_empty() {
        return Err(ProtobufExtractError::NoPublicApi {
            package: package.to_owned(),
        });
    }
    symbols.sort_by(|left, right| left.id.cmp(&right.id));
    let shard = DocIr {
        language: LANGUAGE.to_owned(),
        package: package.to_owned(),
        symbols,
    };
    validate_shard(&shard).map_err(ProtobufExtractError::InvalidIr)?;
    Ok(shard)
}

fn proto_index(index: usize) -> i32 {
    i32::try_from(index).unwrap_or(i32::MAX)
}
