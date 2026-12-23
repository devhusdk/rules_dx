use std::path::{Path, PathBuf};

use quality_commands::commands;

use super::execution;
use super::split::{CheckInput, SplitCheck};

const DEFAULT_CONFIG_REL: &str = "dx-cmakelint-default/.cmakelintrc";
const DEFAULT_CONFIG_TEXT: &str = include_str!("../../../configs/cmakelint/config.cmakelintrc");

const CONFIG_KEYS: &[&str] = &["filter=", "spaces=", "linelength="];

pub(super) const SPLIT_CHECKS: &[SplitCheck] = &[SplitCheck {
    each_file: false,
    id: "cmakelint",
    invocation: Some(|input| {
        let config = match (input.config, planned_default(input)) {
            (Some(path), _) => {
                let text = input
                    .tool
                    .bound_config()
                    .map(String::from_utf8_lossy)
                    .ok_or_else(|| {
                        execution(
                            "cmakelint",
                            format!("no file stages the config {}", path.display()),
                        )
                    })?;
                check_config(&text).map_err(|err| execution("cmakelint", err))?;
                path.to_path_buf()
            }
            (None, Some((path, _))) => path,
            (None, None) => return Err(execution("cmakelint", "no config".to_owned())),
        };
        Ok(commands::cmakelint_check(
            &input.tool.binary,
            input.refs,
            &config,
        ))
    }),
    per_file_on_failure: |_| false,
}];

fn check_config(text: &str) -> Result<(), String> {
    for (index, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line == "quiet" {
            return Err(format!(
                "cmakelint config line {}: `quiet` is not supported because it drops the summary dx checks",
                index + 1
            ));
        }
        if !CONFIG_KEYS.iter().any(|key| line.starts_with(key)) {
            return Err(format!(
                "cmakelint config line {}: {line:?} is not one of {}; cmakelint would silently ignore it",
                index + 1,
                CONFIG_KEYS.join(", ")
            ));
        }
    }
    Ok(())
}

pub(super) fn planned_default(input: &CheckInput<'_>) -> Option<(PathBuf, &'static str)> {
    input.config.is_none().then(|| {
        let mut path = input.scratch_root.to_path_buf();
        path.extend(Path::new(DEFAULT_CONFIG_REL).components());
        (path, DEFAULT_CONFIG_TEXT)
    })
}

#[cfg(test)]
mod tests {
    use super::check_config;

    #[test]
    fn config_allows_comments_and_the_three_keys() {
        check_config("# c\n\nfilter=-whitespace/indent\nspaces=4\n  linelength=100\n").unwrap();
        check_config("").unwrap();
    }

    #[test]
    fn config_rejects_quiet_and_unknown_keys() {
        assert!(check_config("quiet\n").is_err());
        assert!(check_config("spaces=4\nquiet\n").is_err());
        assert!(check_config("spacs=4\n").is_err());
        assert!(check_config("filter -a\n").is_err());
    }
}
