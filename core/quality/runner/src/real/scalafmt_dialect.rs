pub(super) fn declares_scala_2(hocon: &[u8]) -> bool {
    declared(&String::from_utf8_lossy(hocon)).is_some_and(|dialect| {
        let dialect = dialect.to_ascii_lowercase();
        dialect.starts_with("scala2") && !dialect.contains("source3")
    })
}

fn declared(hocon: &str) -> Option<String> {
    let mut scopes: Vec<String> = Vec::new();
    let mut key = String::new();
    let mut valued = false;
    let mut found = None;
    for token in tokens(hocon) {
        match token.as_str() {
            "{" | "[" => {
                scopes.push(std::mem::take(&mut key));
                valued = false;
            }
            "}" | "]" => {
                scopes.truncate(scopes.len().saturating_sub(1));
                key.clear();
                valued = false;
            }
            "=" | ":" => valued = true,
            "," | "\n" => {
                if !valued {
                    continue;
                }
                key.clear();
                valued = false;
            }
            word if valued => {
                let path = scopes
                    .iter()
                    .map(String::as_str)
                    .chain([key.as_str()])
                    .filter(|part| !part.is_empty())
                    .collect::<Vec<_>>()
                    .join(".");
                if path == "runner.dialect" {
                    found = Some(word.to_owned());
                }
                key.clear();
                valued = false;
            }
            word => word.clone_into(&mut key),
        }
    }
    found
}

fn tokens(hocon: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    let mut chars = hocon.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(next) = chars.next() {
        let comment = next == '#' || (next == '/' && chars.peek() == Some(&'/'));
        let punctuation = "{}[]=:,\n".contains(next);
        if !(comment || punctuation || next.is_whitespace() || next == '"') {
            word.push(next);
            continue;
        }
        if !word.is_empty() {
            out.push(std::mem::take(&mut word));
        }
        if comment {
            while chars.next_if(|skipped| *skipped != '\n').is_some() {}
        } else if next == '"' {
            let mut quoted = String::new();
            while let Some(inner) = chars.next().filter(|inner| *inner != '"') {
                quoted.push(inner);
                if inner == '\\' {
                    quoted.extend(chars.next());
                }
            }
            out.push(quoted);
        } else if punctuation {
            out.push(next.to_string());
        }
    }
    if !word.is_empty() {
        out.push(word);
    }
    out.push("\n".to_owned());
    out
}

#[cfg(test)]
#[path = "scalafmt_dialect_tests.rs"]
mod tests;
