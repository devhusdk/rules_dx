use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const CTX_NAMES: [&str; 2] = ["module_ctx", "mctx"];
const HOST_CALLS: [&str; 3] = [".which(", ".execute(", ".getenv("];
const METADATA_FLAGS: [&str; 2] = ["os_dependent", "arch_dependent"];
const EXTENSION_CALL: &str = "module_extension";

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Hit {
    pub path: String,
    pub line: usize,
    pub function: String,
    pub found: String,
}

impl Hit {
    #[must_use]
    pub fn describe(&self) -> String {
        format!(
            "{}:{} {} uses {}",
            self.path, self.line, self.function, self.found
        )
    }
}

struct Function {
    name: String,
    params: Vec<String>,
    start: usize,
    end: usize,
}

struct Call {
    callee: String,
    args: Vec<(Option<String>, String)>,
}

struct Raw {
    line: usize,
    function: String,
    found: String,
}

fn is_ident(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn blank_char(c: char) -> char {
    if c == '\n' { '\n' } else { ' ' }
}

fn blank(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '#' {
            while i < chars.len() && chars[i] != '\n' {
                out.push(' ');
                i += 1;
            }
        } else if c == '"' || c == '\'' {
            let width = if chars[i..].starts_with(&[c, c, c]) {
                3
            } else {
                1
            };
            let quote = vec![c; width];
            out.extend(&quote);
            i += width;
            while i < chars.len() {
                if chars[i] == '\\' {
                    out.push(' ');
                    i += 1;
                    if i < chars.len() {
                        out.push(blank_char(chars[i]));
                        i += 1;
                    }
                } else if chars[i..].starts_with(&quote) {
                    out.extend(&quote);
                    i += width;
                    break;
                } else if width == 1 && chars[i] == '\n' {
                    break;
                } else {
                    out.push(blank_char(chars[i]));
                    i += 1;
                }
            }
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

fn split_top_level(text: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut depth = 0i32;
    for c in text.chars() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            _ => {}
        }
        if c == ',' && depth == 0 {
            parts.push(std::mem::take(&mut current));
        } else {
            current.push(c);
        }
    }
    parts.push(current);
    parts
        .into_iter()
        .map(|part| part.trim().to_owned())
        .filter(|part| !part.is_empty())
        .collect()
}

fn balanced(text: &str, open: usize) -> Option<usize> {
    let mut depth = 0i32;
    for (offset, c) in text[open..].char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(open + offset);
                }
            }
            _ => {}
        }
    }
    None
}

fn param_name(param: &str) -> String {
    param
        .trim_start_matches('*')
        .chars()
        .take_while(|c| is_ident(*c))
        .collect()
}

fn functions(lines: &[&str]) -> Vec<Function> {
    let mut found: Vec<Function> = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let Some(rest) = line.strip_prefix("def ") else {
            continue;
        };
        let name: String = rest.chars().take_while(|c| is_ident(*c)).collect();
        let header_end = (index..lines.len())
            .find(|end| {
                let text = lines[index..=*end].join("\n");
                text.find('(')
                    .and_then(|open| balanced(&text, open))
                    .is_some()
            })
            .unwrap_or(index);
        let header = lines[index..=header_end].join("\n");
        let params = header
            .find('(')
            .and_then(|open| balanced(&header, open).map(|close| (open, close)))
            .map(|(open, close)| split_top_level(&header[open + 1..close]))
            .unwrap_or_default()
            .iter()
            .map(|param| param_name(param))
            .collect();
        let end = (header_end + 1..lines.len())
            .find(|next| {
                lines[*next]
                    .chars()
                    .next()
                    .is_some_and(|c| !c.is_whitespace() && !")]}".contains(c))
            })
            .unwrap_or(lines.len());
        found.push(Function {
            name,
            params,
            start: index,
            end,
        });
    }
    found
}

fn identifiers(text: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    let mut start: Option<usize> = None;
    for (offset, c) in text.char_indices().chain([(text.len(), ' ')]) {
        match (start, is_ident(c)) {
            (None, true) => start = Some(offset),
            (Some(begin), false) => {
                found.push((begin, text[begin..offset].to_owned()));
                start = None;
            }
            _ => {}
        }
    }
    found
}

fn calls(body: &str) -> Vec<Call> {
    let mut found = Vec::new();
    for (begin, name) in identifiers(body) {
        let after = begin + name.len();
        let rest = body[after..].trim_start();
        let attribute = body[..begin].trim_end().ends_with('.');
        if !rest.starts_with('(') || attribute || name == "def" {
            continue;
        }
        let open = body.len() - rest.len();
        let Some(close) = balanced(body, open) else {
            continue;
        };
        let args = split_top_level(&body[open + 1..close])
            .into_iter()
            .map(|arg| match arg.split_once('=') {
                Some((key, value))
                    if !key.is_empty()
                        && key.trim().chars().all(is_ident)
                        && !value.starts_with('=') =>
                {
                    (Some(key.trim().to_owned()), value.trim().to_owned())
                }
                _ => (None, arg),
            })
            .collect();
        found.push(Call { callee: name, args });
    }
    found
}

fn extension_calls(code: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(at) = code[from..].find(EXTENSION_CALL) {
        let begin = from + at;
        from = begin + EXTENSION_CALL.len();
        let preceded = code[..begin].chars().next_back().is_some_and(is_ident);
        let open = code[from..]
            .starts_with('(')
            .then_some(from)
            .filter(|_| !preceded);
        if let Some(close) = open.and_then(|open| balanced(code, open)) {
            found.push((begin, code[from + 1..close].to_owned()));
        }
    }
    found
}

fn implementation_of(call: &str) -> Option<String> {
    let squeezed: String = call.chars().filter(|c| !c.is_whitespace()).collect();
    let at = squeezed.find("implementation=")?;
    let name: String = squeezed[at + "implementation=".len()..]
        .chars()
        .take_while(|c| is_ident(*c))
        .collect();
    Some(name).filter(|name| !name.is_empty())
}

fn flag_set(text: &str, flag: &str) -> bool {
    let squeezed: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    squeezed.contains(&format!("{flag}=True"))
}

fn uses_attribute(line: &str, name: &str, attribute: &str) -> bool {
    let pattern = format!("{name}.{attribute}");
    line.match_indices(&pattern).any(|(at, _)| {
        let before = line[..at].chars().next_back().is_none_or(|c| !is_ident(c));
        let after = line[at + pattern.len()..]
            .chars()
            .next()
            .is_none_or(|c| !is_ident(c));
        before && after
    })
}

fn reachable(all: &[Function], lines: &[&str], roots: BTreeSet<String>) -> BTreeSet<String> {
    let known: BTreeSet<&str> = all.iter().map(|function| function.name.as_str()).collect();
    let mut reached = roots;
    let mut queue: Vec<String> = reached.iter().cloned().collect();
    while let Some(name) = queue.pop() {
        for function in all.iter().filter(|function| function.name == name) {
            let body = lines[function.start + 1..function.end].join("\n");
            for (_, word) in identifiers(&body) {
                if known.contains(word.as_str()) && reached.insert(word.clone()) {
                    queue.push(word);
                }
            }
        }
    }
    reached
}

fn tainted_names(
    all: &[Function],
    lines: &[&str],
    reached: &BTreeSet<String>,
    impls: &BTreeSet<String>,
) -> BTreeMap<String, BTreeSet<String>> {
    let mut names: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for function in all.iter().filter(|f| reached.contains(&f.name)) {
        let entry = names.entry(function.name.clone()).or_default();
        entry.extend(CTX_NAMES.map(str::to_owned));
        if impls.contains(&function.name) {
            entry.extend(function.params.first().cloned());
        }
    }
    let mut changed = true;
    while changed {
        changed = false;
        for function in all.iter().filter(|f| reached.contains(&f.name)) {
            let body = lines[function.start + 1..function.end].join("\n");
            let mine = names[&function.name].clone();
            let mut learned: Vec<(String, String)> = Vec::new();
            for line in body.lines() {
                if let Some((left, right)) = line.trim().split_once('=')
                    && left.trim().chars().all(is_ident)
                    && !left.trim().is_empty()
                    && mine.contains(right.trim())
                {
                    learned.push((function.name.clone(), left.trim().to_owned()));
                }
            }
            for call in calls(&body) {
                for target in all.iter().filter(|f| f.name == call.callee) {
                    for (position, (key, value)) in call.args.iter().enumerate() {
                        if !mine.contains(value) {
                            continue;
                        }
                        let param = match key {
                            Some(key) => target.params.contains(key).then(|| key.clone()),
                            None => target.params.get(position).cloned(),
                        };
                        learned.extend(param.map(|param| (target.name.clone(), param)));
                    }
                }
            }
            for (owner, name) in learned {
                if let Some(entry) = names.get_mut(&owner) {
                    changed |= entry.insert(name);
                }
            }
        }
    }
    names
}

fn analyse(text: &str, params_are_roots: bool) -> Vec<Raw> {
    let code = blank(text);
    let lines: Vec<&str> = code.lines().collect();
    let all = functions(&lines);
    let mut hits = Vec::new();
    let extensions = extension_calls(&code);
    let mut impls: BTreeSet<String> = extensions
        .iter()
        .filter_map(|(_, call)| implementation_of(call))
        .collect();
    for (begin, call) in &extensions {
        let line = code[..*begin].matches('\n').count();
        for flag in METADATA_FLAGS.iter().filter(|flag| flag_set(call, flag)) {
            hits.push(Raw {
                line,
                function: EXTENSION_CALL.to_owned(),
                found: format!("{flag} = True"),
            });
        }
    }
    if params_are_roots {
        impls.extend(
            all.iter()
                .filter(|f| f.params.iter().any(|p| CTX_NAMES.contains(&p.as_str())))
                .map(|f| f.name.clone()),
        );
    }
    let reached = reachable(&all, &lines, impls.clone());
    let tainted = tainted_names(&all, &lines, &reached, &impls);
    for function in all.iter().filter(|f| reached.contains(&f.name)) {
        for (line, text) in lines
            .iter()
            .enumerate()
            .take(function.end)
            .skip(function.start)
        {
            let mut found: Vec<String> = HOST_CALLS
                .iter()
                .filter(|call| text.contains(**call))
                .map(|call| (*call).to_owned())
                .collect();
            found.extend(
                tainted[&function.name]
                    .iter()
                    .filter(|name| uses_attribute(text, name, "os"))
                    .map(|name| format!("{name}.os")),
            );
            found.extend(
                METADATA_FLAGS
                    .iter()
                    .filter(|flag| flag_set(text, flag))
                    .map(|flag| format!("{flag} = True")),
            );
            hits.extend(found.into_iter().map(|found| Raw {
                line,
                function: function.name.clone(),
                found,
            }));
        }
    }
    hits
}

#[must_use]
pub fn scan_starlark(path: &str, text: &str) -> BTreeSet<Hit> {
    analyse(text, false)
        .into_iter()
        .map(|raw| Hit {
            path: path.to_owned(),
            line: raw.line + 1,
            function: raw.function,
            found: raw.found,
        })
        .collect()
}

struct Hunk {
    context: String,
    lines: Vec<(String, bool, usize)>,
}

fn hunks(patch: &str) -> Vec<Hunk> {
    let lines: Vec<&str> = patch.lines().collect();
    let mut found = Vec::new();
    let mut is_starlark = false;
    let mut index = 0;
    while index < lines.len() {
        let line = lines[index];
        index += 1;
        if let Some(target) = line.strip_prefix("+++ ") {
            is_starlark = target.trim_end().ends_with(".bzl");
        } else if is_starlark && line.starts_with("@@") {
            let context = line
                .rsplit_once("@@")
                .map_or("", |(_, tail)| tail)
                .trim()
                .to_owned();
            let mut body = Vec::new();
            while index < lines.len()
                && !lines[index].starts_with("@@")
                && !lines[index].starts_with("diff ")
            {
                let text = lines[index];
                match text.chars().next() {
                    Some('+') => body.push((text[1..].to_owned(), true, index + 1)),
                    Some('-' | '\\') => {}
                    _ => body.push((text.get(1..).unwrap_or("").to_owned(), false, index + 1)),
                }
                index += 1;
            }
            found.push(Hunk {
                context,
                lines: body,
            });
        }
    }
    found
}

#[must_use]
pub fn scan_patch(path: &str, patch: &str) -> BTreeSet<Hit> {
    let mut found = BTreeSet::new();
    for hunk in hunks(patch) {
        let lead = usize::from(hunk.context.starts_with("def "));
        let mut text = String::new();
        if lead == 1 {
            text.push_str(&hunk.context);
            text.push('\n');
        }
        for (line, _, _) in &hunk.lines {
            text.push_str(line);
            text.push('\n');
        }
        for raw in analyse(&text, true) {
            let Some(index) = raw.line.checked_sub(lead) else {
                continue;
            };
            if let Some((_, true, number)) = hunk.lines.get(index) {
                found.insert(Hit {
                    path: path.to_owned(),
                    line: *number,
                    function: raw.function,
                    found: raw.found,
                });
            }
        }
    }
    found
}

pub fn scan_tree(root: &Path) -> std::io::Result<BTreeSet<Hit>> {
    let mut found = BTreeSet::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(&directory)? {
            let path = entry?.path();
            if path.is_dir() {
                pending.push(path);
                continue;
            }
            let relative = path.strip_prefix(root).map_or_else(
                |_| String::new(),
                |rest| rest.to_string_lossy().replace('\\', "/"),
            );
            let in_patches = relative.starts_with("patches/") && relative.ends_with(".patch");
            if relative.ends_with(".bzl") {
                found.extend(scan_starlark(&relative, &std::fs::read_to_string(&path)?));
            } else if in_patches {
                found.extend(scan_patch(&relative, &std::fs::read_to_string(&path)?));
            }
        }
    }
    Ok(found)
}

pub fn parse_allowlist(text: &str) -> Result<BTreeSet<(String, String)>, String> {
    let mut entries = BTreeSet::new();
    for (index, line) in text.lines().enumerate() {
        let words: Vec<&str> = line.split_whitespace().collect();
        match words.as_slice() {
            [] => {}
            [path, function] => {
                entries.insert(((*path).to_owned(), (*function).to_owned()));
            }
            _ => return Err(format!("line {}: want `<path> <function>`", index + 1)),
        }
    }
    Ok(entries)
}
