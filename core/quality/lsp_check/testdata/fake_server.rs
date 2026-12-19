#![deny(clippy::indexing_slicing, clippy::string_slice)]

use lsp_check::{read_message, write_message};
use serde_json::{Value, json};
use std::io::{self, BufReader};

fn field<'value>(value: &'value Value, path: &[&str]) -> &'value Value {
    path.iter()
        .fold(value, |inner, key| inner.get(key).unwrap_or(&Value::Null))
}

fn publish(document: &Value) -> Value {
    let text = field(document, &["text"]).as_str().unwrap_or_default();
    let diagnostics: Vec<Value> = text
        .lines()
        .enumerate()
        .filter(|(_, line)| line.contains("bad"))
        .map(|(index, _)| {
            json!({"range": {"start": {"line": index, "character": 0i32}}, "message": "bad line"})
        })
        .collect();
    json!({"jsonrpc": "2.0", "method": "textDocument/publishDiagnostics",
        "params": {"uri": field(document, &["uri"]), "diagnostics": diagnostics}})
}

fn main() -> io::Result<()> {
    let mut input = BufReader::new(io::stdin().lock());
    let mut out = io::stdout().lock();
    while let Some(message) = read_message(&mut input)? {
        match field(&message, &["method"]).as_str().unwrap_or_default() {
            "initialize" => write_message(
                &mut out,
                &json!({"jsonrpc": "2.0", "id": field(&message, &["id"]), "result": {"capabilities": {}}}),
            )?,
            "textDocument/didOpen" => write_message(
                &mut out,
                &publish(field(&message, &["params", "textDocument"])),
            )?,
            "exit" => break,
            _ => {}
        }
    }
    Ok(())
}
