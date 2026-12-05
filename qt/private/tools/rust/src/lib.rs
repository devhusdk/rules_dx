//! Generates cxx and cxx-qt bridge sources for the `qt_rust_bridge` subcommand.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

use cxx as _;
use cxx_qt as _;
use std::fs;
use std::io::{self, Write as _};
use std::path::Path;

use cxx_qt_gen::{
    CppFragment, CxxQtItem, GeneratedCppBlocks, GeneratedOpt, GeneratedRustBlocks, Parser,
    parse_qt_file, self_inlining::qualify_self_types, write_cpp, write_rust,
};
use proc_macro2::TokenStream;
use quote::ToTokens as _;

const QML_TYPES: [(&str, &str); 8] = [
    ("::std::int8_t", "qint8"),
    ("::std::uint8_t", "quint8"),
    ("::std::int16_t", "short"),
    ("::std::uint16_t", "ushort"),
    ("::std::int32_t", "int"),
    ("::std::uint32_t", "uint"),
    ("::std::int64_t", "qlonglong"),
    ("::std::uint64_t", "qulonglong"),
];

const USAGE: &str = "usage: dx qt_rust_bridge header <cxx.h>\n       dx qt_rust_bridge cxx <bridge.rs> <out.cxx.h> <out.cxx.cpp>\n       dx qt_rust_bridge qt <bridge.rs> <include> <out.cxxqt.h> <out.cxxqt.cpp> <out.cxx.h> <out.cxx.cpp>";

struct Generated {
    header: Vec<u8>,
    qobject: Option<(String, String)>,
    source: Vec<u8>,
}

/// Runs the subcommand on `args` and returns its exit code.
#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    match run(args) {
        Ok(()) => 0,
        Err(message) => {
            drop(writeln!(io::stderr(), "qt_rust_bridge: {message}"));
            1
        }
    }
}

fn run(args: &[String]) -> Result<(), String> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match *words.as_slice() {
        ["header", out] => write(out, cxx_gen::HEADER.as_bytes()),
        ["cxx", src, header, source] => {
            let generated = generate(src, None)?;
            write(header, &generated.header)?;
            write(source, &generated.source)
        }
        [
            "qt",
            src,
            include,
            qobject_header,
            qobject_source,
            header,
            source,
        ] => {
            let generated = generate(src, Some(include))?;
            let Some((qt_header, qt_source)) = generated.qobject else {
                return Err(format!("{src}: no #[cxx_qt::bridge] module"));
            };
            write(qobject_header, qml_properties(&qt_header).as_bytes())?;
            write(qobject_source, qt_source.as_bytes())?;
            write(header, &generated.header)?;
            write(source, &generated.source)
        }
        _ => Err(USAGE.to_owned()),
    }
}

fn qml_properties(header: &str) -> String {
    let mut out = String::with_capacity(header.len());
    for line in header.split_inclusive('\n') {
        let trimmed = line.trim_start();
        let rest = trimmed.strip_prefix("Q_PROPERTY(");
        let mapped = rest.and_then(|stripped| {
            let indent = line.strip_suffix(trimmed)?;
            QML_TYPES.iter().find_map(|&(cxx, qml)| {
                stripped
                    .strip_prefix(cxx)
                    .filter(|tail| tail.starts_with(' '))
                    .map(|tail| format!("{indent}Q_PROPERTY({qml}{tail}"))
            })
        });
        out.push_str(mapped.as_deref().unwrap_or(line));
    }
    out
}

fn write(path: &str, bytes: &[u8]) -> Result<(), String> {
    fs::write(path, bytes).map_err(|error| format!("{path}: {error}"))
}

fn located(path: &str, error: &syn::Error) -> String {
    let start = error.span().start();
    format!(
        "{path}:{}:{}: {error}",
        start.line,
        start.column.saturating_add(1)
    )
}

fn generate(path: &str, include_dir: Option<&str>) -> Result<Generated, String> {
    if !Path::new(path).is_file() {
        return Err(format!("{path}: no such bridge file"));
    }
    let file = parse_qt_file(path).map_err(|error| located(path, &error))?;
    let mut tokens = TokenStream::new();
    for attr in &file.attrs {
        tokens.extend(attr.into_token_stream());
    }
    let mut qobject = None;
    let mut bridges = 0usize;
    for entry in file.items {
        match entry {
            CxxQtItem::Cxx(module) => {
                bridges = bridges.saturating_add(1);
                tokens.extend(module.into_token_stream());
            }
            CxxQtItem::CxxQt(module) => {
                bridges = bridges.saturating_add(1);
                let Some(header_dir) = include_dir else {
                    return Err(format!(
                        "{path}: #[cxx_qt::bridge] needs a qt bridge target"
                    ));
                };
                let mut parser = Parser::from(*module).map_err(|error| located(path, &error))?;
                qualify_self_types(&mut parser).map_err(|error| located(path, &error))?;
                let cpp = GeneratedCppBlocks::from(&parser, &GeneratedOpt::default())
                    .map_err(|error| located(path, &error))?;
                let rust =
                    GeneratedRustBlocks::from(&parser).map_err(|error| located(path, &error))?;
                qobject = Some(match write_cpp(&cpp, header_dir) {
                    CppFragment::Pair { header, source } => (header, source),
                    CppFragment::Header(header) => (header, String::new()),
                    CppFragment::Source(source) => (String::new(), source),
                });
                tokens.extend(write_rust(&rust, Some(header_dir)));
            }
            CxxQtItem::Item(item) => tokens.extend(item.into_token_stream()),
        }
    }
    if bridges != 1usize {
        return Err(format!(
            "{path}: holds {bridges} bridge modules; want exactly one"
        ));
    }
    let code = cxx_gen::generate_header_and_cc(tokens, &cxx_gen::Opt::default())
        .map_err(|error| format!("{path}: {error}"))?;
    Ok(Generated {
        qobject,
        header: code.header,
        source: code.implementation,
    })
}

#[cfg(test)]
mod tests {
    use super::{qml_properties, run_process};
    use std::env;
    use std::fs;
    use std::path::Path;

    fn args(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
    }

    #[test]
    fn no_arguments_fail_with_usage() {
        assert_eq!(run_process(&[]), 1i32);
    }

    #[test]
    fn missing_bridge_fails() {
        assert_eq!(run_process(&args(&["cxx", "missing.rs", "a", "b"])), 1i32);
    }

    #[test]
    fn header_writes_cxx_h() {
        let dir = env::var("TEST_TMPDIR").expect("TEST_TMPDIR");
        let out = Path::new(&dir).join("cxx.h");
        let path = out.to_str().expect("utf-8 path");
        assert_eq!(run_process(&args(&["header", path])), 0i32);
        let written = fs::read(&out).expect("cxx.h");
        assert_ne!(written.len(), 0usize, "cxx.h is not empty");
    }

    #[test]
    fn property_types_use_qml_names() {
        let header = "  Q_PROPERTY(::std::int32_t count READ getCount)\n\
                      Q_PROPERTY(::std::uint64_t size READ getSize)\n\
                      Q_PROPERTY(::std::int32_tx odd READ getOdd)\n\
                      Q_SIGNAL void rejected(::std::int32_t amount);\n";
        assert_eq!(
            qml_properties(header),
            "  Q_PROPERTY(int count READ getCount)\n\
             Q_PROPERTY(qulonglong size READ getSize)\n\
             Q_PROPERTY(::std::int32_tx odd READ getOdd)\n\
             Q_SIGNAL void rejected(::std::int32_t amount);\n"
        );
    }
}
