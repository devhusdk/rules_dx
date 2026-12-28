const SHELL_VALUE: &str = "get_ipython()";

#[derive(Default)]
struct Statements {
    brackets: usize,
    quote: Option<(char, bool)>,
    continued: bool,
}

impl Statements {
    const fn at_start(&self) -> bool {
        self.brackets == 0 && self.quote.is_none() && !self.continued
    }

    fn read<'line>(&mut self, line: &'line str) -> &'line str {
        let mut end = line.len();
        let mut chars = line.char_indices();
        while let Some((at, ch)) = chars.next() {
            let triple = || {
                line.get(at..)
                    .is_some_and(|rest| rest.chars().take_while(|&next| next == ch).count() >= 3)
            };
            match self.quote {
                Some(_) if ch == '\\' => {
                    let _escaped = chars.next();
                }
                Some((quote, long)) if ch == quote && (!long || triple()) => {
                    if long {
                        let _rest = chars.nth(1);
                    }
                    self.quote = None;
                }
                Some(_) => {}
                None => match ch {
                    '#' => {
                        end = at;
                        break;
                    }
                    '\'' | '"' => {
                        let long = triple();
                        if long {
                            let _rest = chars.nth(1);
                        }
                        self.quote = Some((ch, long));
                    }
                    '(' | '[' | '{' => self.brackets = self.brackets.saturating_add(1),
                    ')' | ']' | '}' => self.brackets = self.brackets.saturating_sub(1),
                    _ => {}
                },
            }
        }
        let code = line.get(..end).unwrap_or(line);
        self.continued = code.ends_with('\\');
        if matches!(self.quote, Some((_, false))) && !self.continued {
            self.quote = None;
        }
        code
    }
}

fn is_target(text: &str) -> bool {
    !text.trim().is_empty()
        && text
            .chars()
            .all(|ch| ch.is_alphanumeric() || "_.,:[]() \t".contains(ch))
}

fn without_ipython(line: &str) -> Option<String> {
    let trimmed = line.trim_start();
    let mut alone = Statements::default();
    let asks_for_help = alone.read(line).trim_end().ends_with('?') && alone.quote.is_none();
    if trimmed.starts_with(['%', '!', '?']) || asks_for_help {
        let indent = line.strip_suffix(trimmed).unwrap_or_default();
        return Some(format!("{indent}pass"));
    }
    let (target, value) = line.split_once('=')?;
    (is_target(target) && value.trim_start().starts_with(['%', '!']))
        .then(|| format!("{target}= {SHELL_VALUE}"))
}

pub(crate) fn python_lines(cell: &str) -> impl Iterator<Item = String> {
    let cell_magic = cell.trim_start().starts_with("%%");
    let mut statements = Statements::default();
    let mut in_magic = false;
    cell.split('\n').map(move |line| {
        if cell_magic {
            return String::new();
        }
        let replaced = if in_magic {
            Some(String::new())
        } else if statements.at_start() {
            without_ipython(line)
        } else {
            None
        };
        in_magic = replaced.is_some() && line.ends_with('\\');
        replaced.unwrap_or_else(|| {
            let _code = statements.read(line);
            line.to_owned()
        })
    })
}
