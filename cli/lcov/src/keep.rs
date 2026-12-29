#[inline]
#[must_use]
pub fn keep_sources(lcov: &str, sources: &[&str]) -> String {
    let mut out = String::new();
    let mut keep = false;
    for line in lcov.lines() {
        if let Some(spelled) = line.strip_prefix("SF:") {
            let path = spelled.replace('\\', "/");
            let found = sources.iter().find(|src| path == **src).or_else(|| {
                sources
                    .iter()
                    .filter(|src| {
                        path.strip_suffix(**src)
                            .and_then(|prefix| prefix.strip_suffix('/'))
                            .is_some_and(|prefix| !in_external_repository(prefix))
                    })
                    .max_by_key(|src| src.len())
            });
            keep = found.is_some();
            if let Some(src) = found {
                out.push_str("SF:");
                out.push_str(src);
                out.push('\n');
            }
            continue;
        }
        if keep {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

fn in_external_repository(prefix: &str) -> bool {
    let mut parts = prefix.split('/').peekable();
    while let Some(part) = parts.next() {
        if part == "external" && parts.peek().is_some_and(|name| name.contains('+')) {
            return true;
        }
    }
    false
}

#[cfg(test)]
#[path = "keep_tests.rs"]
mod keep_tests;
