use dx_testing::{env_file, env_rootpaths, path_text};
use std::env;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_match_the_pinned_formatter() {
        let tool = env_file("DX_FORMAT_TOOL");
        let config = env::var("DX_FORMAT_CONFIG")
            .map(|rel| path_text(&dx_testing::resolve_runfiles(&rel)))
            .unwrap_or_default();
        let template = env::var("DX_FORMAT_ARGS").unwrap_or_default();
        let sources = env_rootpaths("DX_FORMAT_SRCS");
        let mut checked = 0usize;
        let mut failures = Vec::new();
        for rel in &sources {
            let file = path_text(&rel.resolve());
            let args: Vec<String> = template
                .split_whitespace()
                .map(|word| word.replace("{config}", &config).replace("{src}", &file))
                .collect();
            let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
            let run = dx_testing::run(&tool, &arg_refs, &[]).expect("formatter runs");
            checked += 1usize;
            if !run.status.success() {
                failures.push(format!("{rel}\n{}", run.combined()));
            }
        }
        assert!(checked > 0usize, "no sources were listed");
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }
}
