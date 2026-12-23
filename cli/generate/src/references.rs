#[must_use]
#[inline]
pub fn dx_paths(text: &str) -> Vec<String> {
    let is_path = |ch: char| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | '/' | '-');
    let mut out = Vec::new();
    let mut rest = text;
    while let Some((before, after)) = rest.find(".dx/").and_then(|at| rest.split_at_checked(at)) {
        let start = before
            .char_indices()
            .rfind(|entry| {
                let ch = &entry.1;
                !is_path(*ch)
            })
            .map_or(0, |(i, ch)| i + ch.len_utf8());
        let end = after
            .find(|ch: char| !is_path(ch))
            .map_or(rest.len(), |i| before.len() + i);
        let Some(token) = rest.get(start..end) else {
            break;
        };
        let relative = token.strip_prefix("./").unwrap_or(token);
        let bare = relative.trim_end_matches(['/', '.']);
        if bare.starts_with(".dx/") && !out.iter().any(|path| path == bare) {
            out.push(bare.to_owned());
        }
        rest = rest.get(end..).unwrap_or_default();
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn dx_paths_finds_each_dx_token_once() {
        let text = "export { default } from \"./.dx/config/eslint/extra.mjs\";\n\
                    extend = '.dx/config/ruff/base.toml' # .dx/config/ruff/base.toml\n\
                    other.dx/x ../.dx/up \u{e9}.dx/bazelrc";
        assert_eq!(
            super::dx_paths(text),
            [
                ".dx/config/eslint/extra.mjs",
                ".dx/config/ruff/base.toml",
                ".dx/bazelrc"
            ]
        );
    }
}
