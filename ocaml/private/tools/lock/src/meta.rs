#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Section {
    pub archives: Vec<String>,
    pub name: String,
    pub requires: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
enum Token {
    Mark(char),
    Text(String),
    Word(String),
}

fn tokens(text: &str) -> Vec<Token> {
    let mut found = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '#' => while chars.next_if(|&next| next != '\n').is_some() {},
            '"' => {
                let mut value = String::new();
                while let Some(next) = chars.next() {
                    match next {
                        '"' => break,
                        '\\' => value.extend(chars.next()),
                        _ => value.push(next),
                    }
                }
                found.push(Token::Text(value));
            }
            _ if ch.is_alphanumeric() || ch == '_' => {
                let mut word = String::from(ch);
                while let Some(next) =
                    chars.next_if(|&next| next.is_alphanumeric() || matches!(next, '_' | '-' | '.'))
                {
                    word.push(next);
                }
                found.push(Token::Word(word));
            }
            _ if ch.is_whitespace() => {}
            _ => found.push(Token::Mark(ch)),
        }
    }
    found
}

pub(crate) fn sections(package: &str, text: &str) -> Vec<Section> {
    let named = |name: &str| Section {
        name: name.to_owned(),
        ..Section::default()
    };
    let mut done = Vec::new();
    let mut open = vec![named(package)];
    let mut key = String::new();
    let mut in_predicates = false;
    for token in tokens(text) {
        match token {
            Token::Word(word) if !in_predicates => key = word,
            Token::Mark('(') if key.is_empty() => {}
            Token::Mark('(') => in_predicates = true,
            Token::Mark(')') if in_predicates => in_predicates = false,
            Token::Mark(')') => done.extend(open.pop()),
            Token::Word(_) | Token::Mark(_) => {}
            Token::Text(value) => {
                let Some(section) = open.last_mut() else {
                    break;
                };
                let words = value
                    .split([' ', ',', '\n', '\t'])
                    .filter(|word| !word.is_empty())
                    .map(str::to_owned);
                match key.as_str() {
                    "archive" => section.archives.extend(words),
                    "requires" => section.requires.extend(words),
                    "package" => {
                        let inner = named(&format!("{}.{value}", section.name));
                        open.push(inner);
                    }
                    _ => {}
                }
                key.clear();
            }
        }
    }
    done.extend(open.into_iter().rev());
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_packages_are_read_with_their_archives_and_requires() {
        let text = r#"# comment (
requires = ""
archive(byte) = "fmt.cma"
archive(native) = "fmt.cmxa"
exists_if = "fmt.cma fmt.cmxa"
package "tty" (
  requires = "unix fmt"
  archive(native) = "fmt_tty.cmxa"
  package "os" ( requires(byte,mt) = "fmt.tty" )
)
"#;
        let section = |name: &str, archives: &[&str], requires: &[&str]| Section {
            archives: archives.iter().map(|&item| item.to_owned()).collect(),
            name: name.to_owned(),
            requires: requires.iter().map(|&item| item.to_owned()).collect(),
        };
        assert_eq!(
            sections("fmt", text),
            [
                section("fmt.tty.os", &[], &["fmt.tty"]),
                section("fmt.tty", &["fmt_tty.cmxa"], &["unix", "fmt"]),
                section("fmt", &["fmt.cma", "fmt.cmxa"], &[]),
            ]
        );
    }
}
