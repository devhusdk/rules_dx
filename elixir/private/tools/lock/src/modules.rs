use alloc::collections::BTreeSet;
use dx_archive::{EntryKind, Format, Limits, visit};
use dx_lock::Error;
use dx_lockfiles::beam_terms::{Term, erlang, option};
use std::io::{self, Cursor, Read};

const APP_IMPORT: &str = "app:";
const CONTENTS: &str = "contents.tar.gz";
const CREATE: &str = "Module.create";
const DEFINITIONS: &[&str] = &["defmodule", "defprotocol"];
const HEREDOCS: &[&str] = &["\"\"\"", "'''"];
const METADATA: &str = "metadata.config";

fn limits() -> Limits {
    Limits {
        max_entries: 1 << 16_i32,
        ..Limits::default()
    }
}

fn read(body: &mut dyn Read) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let _read: usize = body.read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn described(metadata: &[u8]) -> Result<Vec<Term>, Error> {
    erlang(&String::from_utf8_lossy(metadata))
        .map_err(|error| Error::new(format!("{METADATA}: {error}")))
}

fn application(metadata: &[u8]) -> Result<String, Error> {
    option(&described(metadata)?, "app")
        .and_then(Term::text)
        .map(str::to_owned)
        .ok_or_else(|| Error::new(format!("{METADATA} names no app")))
}

fn erlang_module(path: &str) -> Option<&str> {
    let file = path.strip_prefix("src/")?.rsplit('/').next()?;
    let (stem, extension) = file.rsplit_once('.')?;
    matches!(extension, "erl" | "xrl" | "yrl").then_some(stem)
}

fn is_elixir_source(path: &str) -> bool {
    path.starts_with("lib/")
        && path
            .rsplit_once('.')
            .is_some_and(|(_, extension)| extension == "ex")
}

fn defined<'line>(line: &'line str, keywords: &[&str]) -> Option<&'line str> {
    let rest = keywords
        .iter()
        .find_map(|keyword| line.strip_prefix(keyword))?;
    let name = rest.strip_prefix([' ', '('])?.trim_start();
    let name = name.strip_prefix("Elixir.").unwrap_or(name);
    let end = name
        .find(|ch: char| !ch.is_alphanumeric() && !matches!(ch, '_' | '.'))
        .unwrap_or(name.len());
    name.get(..end)
        .filter(|found| found.starts_with(|ch: char| ch.is_ascii_uppercase()))
}

fn elixir_modules(source: &str) -> BTreeSet<String> {
    let mut heredoc: Option<&str> = None;
    let mut open: Option<usize> = None;
    let mut modules = BTreeSet::new();
    for line in source.lines() {
        let text = line.trim();
        let indent = line.len().saturating_sub(line.trim_start().len());
        if let Some(closing) = heredoc {
            if text.starts_with(closing) {
                heredoc = None;
            }
            continue;
        }
        if text.starts_with('#') {
            continue;
        }
        heredoc = HEREDOCS
            .iter()
            .copied()
            .find(|quotes| text.ends_with(quotes));
        if open.is_some_and(|outer| indent > outer) {
            continue;
        }
        if let Some(name) = defined(text, DEFINITIONS) {
            let _new: bool = modules.insert(name.to_owned());
            open = (!text.contains(" do:")).then_some(indent);
        } else if let Some(name) = defined(text, &[CREATE]) {
            let _new: bool = modules.insert(name.to_owned());
        } else if text == "end" {
            open = None;
        }
    }
    modules
}

fn namespace(app: &str, names: &BTreeSet<String>) -> Option<String> {
    let name: String = app
        .split('_')
        .filter_map(|word| word.split_at_checked(1))
        .flat_map(|(first, rest)| [first.to_ascii_uppercase(), rest.to_owned()])
        .collect();
    let inside = format!("{name}.");
    names
        .iter()
        .any(|module| module.starts_with(&inside))
        .then_some(name)
}

fn failed(error: &io::Error) -> Error {
    Error::new(error.to_string())
}

fn parts(tarball: &[u8]) -> Result<(Vec<u8>, Vec<u8>), Error> {
    let mut metadata = None;
    let mut contents = None;
    visit(
        Cursor::new(tarball),
        Format::Tar,
        limits(),
        |path, _, body| {
            match path {
                METADATA => metadata = Some(read(body)?),
                CONTENTS => contents = Some(read(body)?),
                _ => {}
            }
            Ok(())
        },
    )
    .map_err(|error| failed(&error))?;
    let missing = |name: &str| Error::new(format!("the package has no {name}"));
    Ok((
        metadata.ok_or_else(|| missing(METADATA))?,
        contents.ok_or_else(|| missing(CONTENTS))?,
    ))
}

pub(crate) fn links(tarball: &[u8]) -> Result<Vec<String>, Error> {
    let (metadata, _) = parts(tarball)?;
    let terms = described(&metadata)?;
    Ok(option(&terms, "links")
        .and_then(Term::items)
        .unwrap_or_default()
        .iter()
        .filter_map(|link| Some(link.items()?.get(1)?.text()?.to_owned()))
        .collect())
}

pub(crate) fn provided(tarball: &[u8]) -> Result<BTreeSet<String>, Error> {
    let (metadata, contents) = parts(tarball)?;
    let app = application(&metadata)?;
    let mut names = BTreeSet::from([format!("{APP_IMPORT}{app}")]);
    visit(
        Cursor::new(contents),
        Format::TarGz,
        limits(),
        |path, kind, body| {
            if kind != EntryKind::File {
                return Ok(());
            }
            if let Some(module) = erlang_module(path) {
                let _new: bool = names.insert(module.to_owned());
            } else if is_elixir_source(path) {
                names.extend(elixir_modules(&String::from_utf8_lossy(&read(body)?)));
            }
            Ok(())
        },
    )
    .map_err(|error| failed(&error))?;
    names.extend(namespace(&app, &names));
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outermost_elixir_modules_are_listed() {
        for (source, want) in [
            (
                "defmodule Demo do\n  defmodule Error do\n  end\nend\n\ndefmodule Demo.Other do\nend\n",
                vec!["Demo", "Demo.Other"],
            ),
            ("defprotocol Demo.Shape do\nend\n", vec!["Demo.Shape"]),
            (
                "if Code.ensure_loaded?(Plug) do\n  defmodule Demo.Plug do\n    def a, do: 1\n  end\n\n  defmodule Demo.Conn do\n  end\nend\n",
                vec!["Demo.Conn", "Demo.Plug"],
            ),
            (
                "defmodule Demo.A, do: nil\ndefmodule(Elixir.Demo.B) do\nend\n",
                vec!["Demo.A", "Demo.B"],
            ),
            (
                "defmodule Demo do\n  @moduledoc \"\"\"\nend\ndefmodule Example do\n  \"\"\"\nend\n# defmodule Old do\n",
                vec!["Demo"],
            ),
            ("defmodule unquote(name) do\nend\n", vec![]),
            (
                "Module.create(Demo.Types, quoted, __ENV__)\n\ndefmodule Demo do\n  def make(name), do: Module.create(name, nil, __ENV__)\n  Module.create(Demo.Inner, nil, __ENV__)\nend\n",
                vec!["Demo", "Demo.Types"],
            ),
        ] {
            let found: Vec<String> = elixir_modules(source).into_iter().collect();
            assert_eq!(found, want, "{source}");
        }
    }

    #[test]
    fn a_namespace_named_as_the_application_is_provided() {
        for (app, module, want) in [
            ("benchee", "Benchee.Suite", Some("Benchee")),
            ("deep_merge", "DeepMerge.Resolver", Some("DeepMerge")),
            ("phoenix_html", "Phoenix.HTML", None),
        ] {
            let names = BTreeSet::from([module.to_owned()]);
            assert_eq!(namespace(app, &names).as_deref(), want, "{app}");
        }
    }

    #[test]
    fn erlang_modules_are_the_files_below_src() {
        for (path, want) in [
            ("src/cow_http.erl", Some("cow_http")),
            ("src/smtp/smtp_rfc822_parse.yrl", Some("smtp_rfc822_parse")),
            ("src/lexer.xrl", Some("lexer")),
            ("src/cowlib.app.src", None),
            ("test/cow_http_tests.erl", None),
        ] {
            assert_eq!(erlang_module(path), want, "{path}");
        }
    }
}
