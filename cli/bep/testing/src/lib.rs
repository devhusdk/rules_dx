//! Encodes build events written in Bazel's JSON form to the binary build event stream.

use core::mem;
use std::collections::HashMap;
use std::sync::OnceLock;

use chrono::DateTime;
use prost::Message as _;
use prost::encoding::{WireType, encode_key, encode_varint};
use prost_types::field_descriptor_proto::{Label, Type};
use prost_types::{
    DescriptorProto, EnumDescriptorProto, FieldDescriptorProto, FileDescriptorSet, MessageOptions,
};
use serde_json::{Map, Value};

const DESCRIPTORS: &[u8] = include_bytes!(env!("DX_BEP_DESCRIPTORS"));

const BUILD_EVENT: &str = ".build_event_stream.BuildEvent";

/// A frame whose body ends inside a field key, so no build event decodes from it.
pub const UNDECODABLE_FRAME: [u8; 3] = [0x02, 0xff, 0xfe];

struct Schema {
    enums: HashMap<String, HashMap<String, i32>>,
    messages: HashMap<String, DescriptorProto>,
}

impl Schema {
    fn add_enum(&mut self, scope: &str, kind: &EnumDescriptorProto) {
        let values = kind
            .value
            .iter()
            .map(|value| (value.name().to_owned(), value.number()))
            .collect();
        drop(
            self.enums
                .insert(format!("{scope}.{}", kind.name()), values),
        );
    }

    fn add_message(&mut self, scope: &str, mut message: DescriptorProto) {
        let name = format!("{scope}.{}", message.name());
        for nested in mem::take(&mut message.nested_type) {
            self.add_message(&name, nested);
        }
        for kind in &message.enum_type {
            self.add_enum(&name, kind);
        }
        drop(self.messages.insert(name, message));
    }

    fn encode_field(
        &self,
        field: &FieldDescriptorProto,
        value: &Value,
        out: &mut Vec<u8>,
    ) -> Result<(), String> {
        if value.is_null() {
            return Ok(());
        }
        if field.label() != Label::Repeated {
            return self.encode_single(field, value, out);
        }
        if let Some(entries) = self.map_entries(field, value)? {
            for entry in entries {
                self.encode_single(field, &entry, out)?;
            }
            return Ok(());
        }
        let items = value
            .as_array()
            .ok_or_else(|| format!("want a JSON array, got {value}"))?;
        for item in items {
            self.encode_single(field, item, out)?;
        }
        Ok(())
    }

    fn encode_message(
        &self,
        type_name: &str,
        value: &Value,
        out: &mut Vec<u8>,
    ) -> Result<(), String> {
        let message = self
            .messages
            .get(type_name)
            .ok_or_else(|| format!("unknown message {type_name}"))?;
        if let Some(special) = well_known(type_name, value)? {
            out.extend(special);
            return Ok(());
        }
        let object = value
            .as_object()
            .ok_or_else(|| format!("{type_name}: want a JSON object, got {value}"))?;
        for (key, item) in object {
            let field = message
                .field
                .iter()
                .find(|field| {
                    field.json_name() == key || field.name() == key || camel(field.name()) == *key
                })
                .ok_or_else(|| format!("{type_name}: unknown field {key:?}"))?;
            self.encode_field(field, item, out)
                .map_err(|error| format!("{type_name}.{key}: {error}"))?;
        }
        Ok(())
    }

    fn encode_single(
        &self,
        field: &FieldDescriptorProto,
        value: &Value,
        out: &mut Vec<u8>,
    ) -> Result<(), String> {
        let tag = u32::try_from(field.number()).map_err(|error| error.to_string())?;
        match field.r#type() {
            Type::Message => {
                let mut body = Vec::new();
                self.encode_message(field.type_name(), value, &mut body)?;
                encode_bytes(tag, &body, out);
            }
            Type::String => {
                let text = value
                    .as_str()
                    .ok_or_else(|| format!("want a JSON string, got {value}"))?;
                encode_bytes(tag, text.as_bytes(), out);
            }
            Type::Bool => {
                let flag = value
                    .as_bool()
                    .ok_or_else(|| format!("want a JSON bool, got {value}"))?;
                encode_key(tag, WireType::Varint, out);
                encode_varint(u64::from(flag), out);
            }
            Type::Enum => {
                let number = match value.as_str() {
                    Some(name) => i64::from(
                        *self
                            .enums
                            .get(field.type_name())
                            .and_then(|values| values.get(name))
                            .ok_or_else(|| {
                                format!("unknown {} value {name:?}", field.type_name())
                            })?,
                    ),
                    None => integer(value)?,
                };
                encode_key(tag, WireType::Varint, out);
                encode_varint(u64::from_ne_bytes(number.to_ne_bytes()), out);
            }
            Type::Int32 | Type::Int64 | Type::Uint32 | Type::Uint64 => {
                encode_key(tag, WireType::Varint, out);
                encode_varint(unsigned(value)?, out);
            }
            other @ (Type::Double
            | Type::Float
            | Type::Fixed64
            | Type::Fixed32
            | Type::Group
            | Type::Bytes
            | Type::Sfixed32
            | Type::Sfixed64
            | Type::Sint32
            | Type::Sint64) => return Err(format!("unsupported field type {other:?}")),
        }
        Ok(())
    }

    fn load() -> Result<Self, String> {
        let set = FileDescriptorSet::decode(DESCRIPTORS)
            .map_err(|error| format!("build event descriptors: {error}"))?;
        let mut schema = Self {
            enums: HashMap::new(),
            messages: HashMap::new(),
        };
        for file in set.file {
            let scope = format!(".{}", file.package());
            for message in file.message_type {
                schema.add_message(&scope, message);
            }
            for kind in file.enum_type {
                schema.add_enum(&scope, &kind);
            }
        }
        Ok(schema)
    }

    fn map_entries(
        &self,
        field: &FieldDescriptorProto,
        value: &Value,
    ) -> Result<Option<Vec<Value>>, String> {
        let is_map = self
            .messages
            .get(field.type_name())
            .and_then(|entry| entry.options.as_ref())
            .is_some_and(MessageOptions::map_entry);
        if !is_map {
            return Ok(None);
        }
        let object = value
            .as_object()
            .ok_or_else(|| format!("want a JSON object for a map, got {value}"))?;
        Ok(Some(
            object
                .iter()
                .map(|(key, item)| {
                    let mut entry = Map::new();
                    drop(entry.insert("key".to_owned(), Value::String(key.clone())));
                    drop(entry.insert("value".to_owned(), item.clone()));
                    Value::Object(entry)
                })
                .collect(),
        ))
    }
}

fn encode_bytes(tag: u32, body: &[u8], out: &mut Vec<u8>) {
    encode_key(tag, WireType::LengthDelimited, out);
    encode_varint(u64::try_from(body.len()).unwrap_or(u64::MAX), out);
    out.extend_from_slice(body);
}

fn integer(value: &Value) -> Result<i64, String> {
    value
        .as_i64()
        .or_else(|| value.as_str()?.parse().ok())
        .ok_or_else(|| format!("want an integer, got {value}"))
}

/// Two's-complement varint payload, as protobuf writes negative `int32` and `int64` values.
fn unsigned(value: &Value) -> Result<u64, String> {
    if let Some(number) = value.as_u64().or_else(|| value.as_str()?.parse().ok()) {
        return Ok(number);
    }
    integer(value).map(|number| u64::from_ne_bytes(number.to_ne_bytes()))
}

fn camel(name: &str) -> String {
    let mut text = String::with_capacity(name.len());
    let mut upper = false;
    for character in name.chars() {
        if character == '_' {
            upper = true;
        } else if upper {
            text.extend(character.to_uppercase());
            upper = false;
        } else {
            text.push(character);
        }
    }
    text
}

/// `Duration` and `Timestamp` in their JSON string forms.
fn well_known(type_name: &str, value: &Value) -> Result<Option<Vec<u8>>, String> {
    let Some(text) = value.as_str() else {
        return Ok(None);
    };
    let (seconds, nanos) = match type_name {
        ".google.protobuf.Duration" => duration(text)?,
        ".google.protobuf.Timestamp" => timestamp(text)?,
        _ => return Ok(None),
    };
    let mut out = Vec::new();
    encode_key(1, WireType::Varint, &mut out);
    encode_varint(u64::from_ne_bytes(seconds.to_ne_bytes()), &mut out);
    encode_key(2, WireType::Varint, &mut out);
    encode_varint(u64::from(nanos), &mut out);
    Ok(Some(out))
}

fn duration(text: &str) -> Result<(i64, u32), String> {
    let number = text
        .strip_suffix('s')
        .ok_or_else(|| format!("duration {text:?} must end in s"))?;
    seconds_and_nanos(number).ok_or_else(|| format!("bad duration {text:?}"))
}

fn seconds_and_nanos(number: &str) -> Option<(i64, u32)> {
    let (whole, fraction) = number.split_once('.').unwrap_or((number, ""));
    if fraction.len() > 9 || !fraction.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let padded: String = fraction
        .chars()
        .chain("000000000".chars())
        .take(9)
        .collect();
    Some((whole.parse().ok()?, padded.parse().ok()?))
}

fn timestamp(text: &str) -> Result<(i64, u32), String> {
    let time = DateTime::parse_from_rfc3339(text)
        .map_err(|error| format!("bad timestamp {text:?}: {error}"))?;
    Ok((time.timestamp(), time.timestamp_subsec_nanos()))
}

fn schema() -> Result<&'static Schema, String> {
    static SCHEMA: OnceLock<Result<Schema, String>> = OnceLock::new();
    SCHEMA
        .get_or_init(Schema::load)
        .as_ref()
        .map_err(Clone::clone)
}

/// Encodes one JSON build event as a length-delimited `BuildEvent` frame.
///
/// # Errors
///
/// Returns an error when the event names a field or value the schema lacks.
#[inline]
pub fn encode_event(event: &Value) -> Result<Vec<u8>, String> {
    let mut body = Vec::new();
    schema()?.encode_message(BUILD_EVENT, event, &mut body)?;
    let mut frame = Vec::with_capacity(body.len().saturating_add(10));
    encode_varint(u64::try_from(body.len()).unwrap_or(u64::MAX), &mut frame);
    frame.extend(body);
    Ok(frame)
}

/// Encodes JSON build events, one per non-blank line, as a binary build event stream.
///
/// # Errors
///
/// Returns an error when a line is not JSON or does not fit the schema.
#[inline]
pub fn encode_stream(text: &str) -> Result<Vec<u8>, String> {
    let mut stream = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let event: Value = serde_json::from_str(line)
            .map_err(|error| format!("line {}: {error}", index.saturating_add(1)))?;
        stream.extend(
            encode_event(&event)
                .map_err(|error| format!("line {}: {error}", index.saturating_add(1)))?,
        );
    }
    Ok(stream)
}

#[cfg(test)]
mod tests;
