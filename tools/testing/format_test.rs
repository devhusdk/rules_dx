use dx_testing::{Staged, env_file, env_rootpaths, parse_rootpaths};
use std::env;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_match_the_pinned_formatter() {
        let tool = env_file("DX_FORMAT_TOOL");
        let sources = env_rootpaths("DX_FORMAT_SRCS");
        assert!(!sources.is_empty(), "no sources were listed");
        let listed = |var| parse_rootpaths(&env::var(var).unwrap_or_default());
        let configs = listed("DX_FORMAT_CONFIG");
        let inputs = [
            sources.clone(),
            configs.clone(),
            listed("DX_FORMAT_CONFIG_DATA"),
        ]
        .concat();
        let staged = Staged::copy(&inputs);
        let config = configs
            .first()
            .map(|rel| staged.path(rel))
            .unwrap_or_default();
        let template = env::var("DX_FORMAT_ARGS").unwrap_or_default();
        let sources: Vec<String> = sources.iter().map(|rel| staged.path(rel)).collect();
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
