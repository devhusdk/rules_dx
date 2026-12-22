use crate::locks;
use crate::vuln::LockedPackage;
use dx_error::DxError;
use dx_lock::is_conflict_marker;

#[derive(Debug, Eq, PartialEq)]
enum Token {
    Close(char),
    Open(char),
    Text(String),
    Word(String),
}

#[inline]
pub fn parse_opam_locked(input: &str) -> Result<Vec<LockedPackage>, DxError> {
    let text = locks::strip_bom(input);
    let tokens = tokenize(text)?;
    let mut index = depends_start(&tokens)
        .ok_or_else(|| DxError::failure("invalid opam.locked: missing depends"))?;
    let mut out = Vec::new();
    while let Some(token) = tokens.get(index) {
        let name = match *token {
            Token::Close(']') => break,
            Token::Text(ref name) => name,
            Token::Word(_) | Token::Open(_) | Token::Close(_) => {
                index = index.saturating_add(1);
                continue;
            }
        };
        index = index.saturating_add(1);
        let mut version = None;
        if tokens.get(index) == Some(&Token::Open('{')) {
            let mut depth: i32 = 0;
            let mut after_equals = false;
            while let Some(inner) = tokens.get(index) {
                match *inner {
                    Token::Open('{') => depth = depth.saturating_add(1),
                    Token::Close('}') => depth = depth.saturating_sub(1),
                    Token::Text(ref found) if after_equals && version.is_none() => {
                        version = Some(found.clone());
                    }
                    Token::Text(_) | Token::Word(_) | Token::Open(_) | Token::Close(_) => {}
                }
                after_equals = *inner == Token::Word("=".to_owned());
                index = index.saturating_add(1);
                if depth == 0i32 {
                    break;
                }
            }
        }
        if is_toolchain(name) {
            continue;
        }
        let version_checked = version.ok_or_else(|| {
            DxError::failure(format!("invalid opam.locked: {name} has no = version"))
        })?;
        out.push(LockedPackage::new("opam", name, &version_checked));
    }
    out.sort_by(|left, right| (&left.name, &left.version).cmp(&(&right.name, &right.version)));
    out.dedup_by(|later, earlier| earlier.name == later.name && earlier.version == later.version);
    Ok(out)
}

fn is_toolchain(name: &str) -> bool {
    name == "ocaml"
        || name.starts_with("base-")
        || [
            "ocaml-base-compiler",
            "ocaml-variants",
            "ocaml-system",
            "ocaml-config",
            "ocaml-options-",
        ]
        .iter()
        .any(|prefix| name.starts_with(prefix))
}

fn depends_start(tokens: &[Token]) -> Option<usize> {
    let mut depth: i32 = 0;
    for (index, token) in tokens.iter().enumerate() {
        match *token {
            Token::Open(_) => depth = depth.saturating_add(1),
            Token::Close(_) => depth = depth.saturating_sub(1),
            Token::Word(ref word) if depth == 0i32 && word == "depends:" => {
                return (tokens.get(index.saturating_add(1)) == Some(&Token::Open('[')))
                    .then_some(index.saturating_add(2));
            }
            Token::Text(_) | Token::Word(_) => {}
        }
    }
    None
}

fn tokenize(text: &str) -> Result<Vec<Token>, DxError> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(char) = chars.next() {
        match char {
            '#' => while chars.next_if(|next| *next != '\n').is_some() {},
            '(' if chars.peek() == Some(&'*') => {
                let _star = chars.next();
                let mut previous = ' ';
                loop {
                    let next = chars.next().ok_or_else(|| {
                        DxError::failure("invalid opam.locked: unterminated comment")
                    })?;
                    if previous == '*' && next == ')' {
                        break;
                    }
                    previous = next;
                }
            }
            '"' => {
                let mut value = String::new();
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') => value.extend(chars.next()),
                        Some(next) => value.push(next),
                        None => {
                            return Err(DxError::failure(
                                "invalid opam.locked: unterminated string",
                            ));
                        }
                    }
                }
                out.push(Token::Text(value));
            }
            '[' | '{' => out.push(Token::Open(char)),
            ']' | '}' => out.push(Token::Close(char)),
            current if current.is_whitespace() => {}
            first => {
                let mut word = String::from(first);
                while let Some(next) = chars.next_if(|candidate| {
                    !candidate.is_whitespace()
                        && !matches!(*candidate, '"' | '[' | ']' | '{' | '}' | '#')
                }) {
                    word.push(next);
                }
                if is_conflict_marker(&word) {
                    return Err(DxError::failure(format!(
                        "invalid opam.locked: merge conflict marker {word}; resolve the conflict, then run `dx update --apply <set>`"
                    )));
                }
                out.push(Token::Word(word));
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vuln;

    fn pins(text: &str) -> Vec<(String, String)> {
        parse_opam_locked(text)
            .expect("parsed")
            .into_iter()
            .map(|package| (package.name, package.version))
            .collect()
    }

    #[test]
    fn plain_pins_are_read() {
        let text = "opam-version: \"2.0\"\ndepends: [\n  \"astring\" {= \"0.8.5\"}\n  \"fmt\" {= \"0.9.0\"}\n]\n";
        assert_eq!(
            pins(text),
            [
                ("astring".to_owned(), "0.8.5".to_owned()),
                ("fmt".to_owned(), "0.9.0".to_owned())
            ]
        );
    }

    #[test]
    fn filtered_pins_comments_and_compiler_packages() {
        let text = "depends: [\n  # a line comment \"x\" {= \"9\"}\n  (* block\n  \"y\" {= \"8\"} *)\n  \"ocaml\" {= \"5.2.0\"}\n  \"base-threads\" {= \"base\"}\n  \"ocaml-base-compiler\" {= \"5.2.0\"}\n  \"zarith\" {= \"1.13\" & os != \"win32\"}\n  \"alcotest\" {with-test & = \"1.7.0\"}\n  \"lwt\" {>= \"5.0\" & = \"5.7.0\"}\n]\n";
        assert_eq!(
            pins(text),
            [
                ("alcotest".to_owned(), "1.7.0".to_owned()),
                ("lwt".to_owned(), "5.7.0".to_owned()),
                ("zarith".to_owned(), "1.13".to_owned())
            ]
        );
    }

    #[test]
    fn an_underlined_title_in_a_description_is_not_a_conflict_marker() {
        let text = "description: \"\"\"\nAstring\n=======\nStrings.\"\"\"\ndepends: [ \"fmt\" {= \"0.9.0\"} ]\n";
        assert_eq!(pins(text), [("fmt".to_owned(), "0.9.0".to_owned())]);
    }

    #[test]
    fn a_merge_conflict_error_says_what_to_do_next() {
        let text = "depends: [\n<<<<<<< HEAD\n  \"fmt\" {= \"0.9.0\"}\n=======\n  \"fmt\" {= \"0.10.0\"}\n>>>>>>> branch\n]\n";
        assert_eq!(
            parse_opam_locked(text).expect_err("conflict").message(),
            "invalid opam.locked: merge conflict marker <<<<<<<; resolve the conflict, then run `dx update --apply <set>`"
        );
    }

    #[test]
    fn a_pinned_package_with_a_known_advisory_is_reported() {
        let locked =
            parse_opam_locked("depends: [ \"opam-client\" {= \"2.1.4\"} ]\n").expect("parsed");
        let snapshot = r#"[{"id":"OSV-TEST-opam","modified":"2026-09-18T00:00:00Z","affected":[{"package":{"ecosystem":"opam","name":"opam-client"},"ranges":[{"type":"ECOSYSTEM","events":[{"introduced":"0"},{"fixed":"2.1.5"}]}]}]}]"#;
        let advisories = vuln::parse_snapshot(snapshot).expect("snapshot");
        let (findings, _) = vuln::match_packages(&locked, &advisories);
        assert_eq!(findings.len(), 1);
    }

    #[test]
    fn only_opam_advisories_match_opam_pins() {
        let locked =
            parse_opam_locked("depends: [ \"ghc\" {= \"9.4.1\"} \"fmt\" {= \"0.9.0\"} ]\n")
                .expect("parsed");
        let below = |fixed: &str| {
            format!(
                r#""ranges":[{{"type":"ECOSYSTEM","events":[{{"introduced":"0"}},{{"fixed":"{fixed}"}}]}}]"#
            )
        };
        let snapshot = format!(
            r#"[{{"id":"OSV-TEST-ghc","modified":"2026-09-18T00:00:00Z","affected":[{{"package":{{"ecosystem":"GHC","name":"ghc"}},{ghc}}}]}},
            {{"id":"OSV-TEST-mixed","modified":"2026-09-18T00:00:00Z","affected":[
                {{"package":{{"ecosystem":"GHC","name":"fmt"}},{ghc}}},
                {{"package":{{"ecosystem":"opam","name":"fmt"}},{fmt}}}]}}]"#,
            ghc = below("9.4.8"),
            fmt = below("0.9.1"),
        );
        let advisories = vuln::parse_snapshot(&snapshot).expect("snapshot");
        let (findings, _) = vuln::match_packages(&locked, &advisories);
        let matched: Vec<(&str, &str)> = findings
            .iter()
            .map(|finding| (finding.advisory.as_str(), finding.package.as_str()))
            .collect();
        assert_eq!(matched, [("OSV-TEST-mixed", "fmt")]);
    }

    #[test]
    fn missing_depends_is_an_error() {
        let error = parse_opam_locked("opam-version: \"2.0\"\n").expect_err("error");
        assert!(error.message().contains("missing depends"), "{error}");
    }

    #[test]
    fn an_unpinned_package_is_an_error() {
        let error = parse_opam_locked("depends: [ \"fmt\" ]\n").expect_err("error");
        assert!(error.message().contains("fmt has no = version"), "{error}");
    }
}
