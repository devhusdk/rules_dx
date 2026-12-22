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
        let sources: Vec<String> = env_rootpaths("DX_FORMAT_SRCS")
            .iter()
            .map(|rel| path_text(&rel.resolve()))
            .collect();
        assert!(!sources.is_empty(), "no sources were listed");
        let words: Vec<&str> = template.split_whitespace().collect();
        let per_run = if words.contains(&"{srcs}") {
            sources.len()
        } else {
            1
        };
        let mut failures = Vec::new();
        for files in sources.chunks(per_run) {
            let args: Vec<String> = words
                .iter()
                .flat_map(|&word| match word {
                    "{src}" | "{srcs}" => files.to_vec(),
                    other => vec![other.replace("{config}", &config)],
                })
                .collect();
            let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
            let run = dx_testing::run(&tool, &arg_refs, &[]).expect("formatter runs");
            if !run.status.success() {
                failures.push(format!("{}\n{}", files.join(" "), run.combined()));
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }
}
