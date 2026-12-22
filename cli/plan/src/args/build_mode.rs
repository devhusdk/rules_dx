use super::Command;
pub const DX_BUILD_MODE_ENV: &str = "DX_BUILD_MODE";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildMode {
    Debug,
    Dev,
    Release,
}

impl BuildMode {
    #[must_use]
    #[inline]
    pub const fn config(self) -> &'static str {
        match self {
            Self::Debug => "dx_build_debug",
            Self::Dev => "dx_build_dev",
            Self::Release => "dx_build_release",
        }
    }

    #[must_use]
    #[inline]
    pub fn config_flag(self) -> String {
        format!("--config={}", self.config())
    }

    #[must_use]
    #[inline]
    pub fn default_for(command: Command) -> Self {
        if command.meta().default_release {
            Self::Release
        } else {
            Self::Dev
        }
    }
    #[must_use]
    #[inline]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Debug => "debug",
            Self::Dev => "dev",
            Self::Release => "release",
        }
    }

    #[must_use]
    #[inline]
    pub fn parse_attr(value: &str) -> Option<Self> {
        match value {
            "debug" => Some(Self::Debug),
            "dev" => Some(Self::Dev),
            "release" => Some(Self::Release),
            _ => None,
        }
    }
}

#[must_use]
#[inline]
pub fn resolve_build_mode(
    flag: Option<BuildMode>,
    attr: Option<BuildMode>,
    default: BuildMode,
) -> BuildMode {
    flag.or(attr).unwrap_or(default)
}

fn is_dx_build_mode_config(value: &str) -> bool {
    [BuildMode::Debug, BuildMode::Dev, BuildMode::Release]
        .iter()
        .any(|build_mode| build_mode.config() == value)
}

pub(crate) fn split_after_last_config(options: &[String]) -> (&[String], &[String]) {
    let end = options
        .iter()
        .enumerate()
        .filter_map(|(index, option)| {
            if option.starts_with("--config=") {
                Some(index.saturating_add(1))
            } else {
                (option == "--config").then(|| index.saturating_add(2))
            }
        })
        .next_back()
        .unwrap_or(0);
    options.split_at(end.min(options.len()))
}

pub(crate) fn without_build_mode_configs(options: &[String]) -> Vec<String> {
    let mut kept = Vec::with_capacity(options.len());
    let mut index = 0;
    while let Some(arg) = options.get(index) {
        let (value, consumed) = match arg.strip_prefix("--config=") {
            Some(inline) => (Some(inline), 1),
            None if arg == "--config" => {
                (options.get(index.saturating_add(1)).map(String::as_str), 2)
            }
            None => (None, 1),
        };
        if !value.is_some_and(is_dx_build_mode_config) {
            kept.extend(options.iter().skip(index).take(consumed).cloned());
        }
        index = index.saturating_add(consumed);
    }
    kept
}

pub(crate) fn filter_build_mode_configs(
    options: &[String],
    selected: Option<BuildMode>,
) -> Result<Vec<String>, dx_error::DxError> {
    let Some(build_mode) = selected else {
        return Ok(options.to_vec());
    };
    let required = build_mode.config_flag();
    let mut kept = Vec::with_capacity(options.len());
    let mut index = 0;
    while let Some(arg) = options.get(index) {
        if arg == &required {
            index = index.saturating_add(1);
            continue;
        }
        let (value, consumed) = if let Some(inline) = arg.strip_prefix("--config=") {
            (Some(inline.to_owned()), 1)
        } else if arg == "--config" {
            options
                .get(index.saturating_add(1))
                .map_or((None, 1), |next| (Some(next.clone()), 2))
        } else {
            kept.push(arg.clone());
            index = index.saturating_add(1);
            continue;
        };
        if consumed == 2 && Some(build_mode.config()) == value.as_deref() {
            index = index.saturating_add(consumed);
            continue;
        }
        if let Some(configured) = value
            && is_dx_build_mode_config(&configured)
        {
            return Err(dx_process::conflicting_option("config"));
        }
        kept.extend(options.iter().skip(index).take(consumed).cloned());
        index = index.saturating_add(consumed);
    }
    Ok(kept)
}

#[cfg(test)]
mod tests {
    use super::super::{ArgsError, assert_usage, parse};
    use super::*;
    use crate::args::command::owners::BUILD_MODE_OWNERS;
    use clap::ValueEnum as _;
    use dx_testing::cli::strings;

    #[test]
    fn build_mode_vocabulary_maps_to_shared_configs() {
        assert_eq!(BuildMode::Debug.name(), "debug");
        assert_eq!(BuildMode::Dev.name(), "dev");
        assert_eq!(BuildMode::Release.name(), "release");
        assert_eq!(BuildMode::Debug.config(), "dx_build_debug");
        assert_eq!(BuildMode::Dev.config(), "dx_build_dev");
        assert_eq!(BuildMode::Release.config(), "dx_build_release");
        assert_eq!(BuildMode::Debug.config_flag(), "--config=dx_build_debug");
        assert_eq!(BuildMode::Dev.config_flag(), "--config=dx_build_dev");
        assert_eq!(
            BuildMode::Release.config_flag(),
            "--config=dx_build_release"
        );
        assert_eq!(DX_BUILD_MODE_ENV, "DX_BUILD_MODE");
    }

    #[test]
    fn build_mode_attr_parses_deploy_vocabulary() {
        assert_eq!(BuildMode::parse_attr("debug"), Some(BuildMode::Debug));
        assert_eq!(BuildMode::parse_attr("dev"), Some(BuildMode::Dev));
        assert_eq!(BuildMode::parse_attr("release"), Some(BuildMode::Release));
        assert_eq!(BuildMode::parse_attr("staging"), None);
        assert_eq!(BuildMode::parse_attr(""), None);
    }

    #[test]
    fn build_mode_precedence_is_flag_over_attr_over_default() {
        assert_eq!(
            resolve_build_mode(
                Some(BuildMode::Debug),
                Some(BuildMode::Release),
                BuildMode::Dev
            ),
            BuildMode::Debug
        );
        assert_eq!(
            resolve_build_mode(None, Some(BuildMode::Release), BuildMode::Dev),
            BuildMode::Release
        );
        assert_eq!(
            resolve_build_mode(None, None, BuildMode::Dev),
            BuildMode::Dev
        );
        assert_eq!(
            resolve_build_mode(None, None, BuildMode::Release),
            BuildMode::Release
        );
    }
    #[test]
    fn build_mode_flags_parse_on_build_run_test() {
        for command in ["build", "run", "test"] {
            let bare = parse(&strings(&[command])).expect("bare parse");
            assert!(!bare.debug, "{command}");
            assert!(!bare.release, "{command}");
            assert_eq!(bare.build_mode_flag(), None, "{command}");
            assert_eq!(bare.build_mode(), BuildMode::Dev, "{command}");
            let debug = parse(&strings(&[command, "--debug"])).expect("debug parse");
            assert!(debug.debug, "{command}");
            assert!(!debug.release, "{command}");
            assert_eq!(debug.build_mode_flag(), Some(BuildMode::Debug), "{command}");
            assert_eq!(debug.build_mode(), BuildMode::Debug, "{command}");
            let release = parse(&strings(&[command, "--release"])).expect("release parse");
            assert!(!release.debug, "{command}");
            assert!(release.release, "{command}");
            assert_eq!(
                release.build_mode_flag(),
                Some(BuildMode::Release),
                "{command}"
            );
            assert_eq!(release.build_mode(), BuildMode::Release, "{command}");
        }
        let bare = parse(&strings(&["deploy"])).expect("bare deploy parse");
        assert_eq!(bare.build_mode_flag(), None);
        assert_eq!(bare.build_mode(), BuildMode::Release);
        let debug = parse(&strings(&["deploy", "--debug"])).expect("deploy debug parse");
        assert_eq!(debug.build_mode_flag(), Some(BuildMode::Debug));
        assert_eq!(debug.build_mode(), BuildMode::Debug);
        let release = parse(&strings(&["deploy", "--release"])).expect("deploy release parse");
        assert_eq!(release.build_mode_flag(), Some(BuildMode::Release));
        assert_eq!(release.build_mode(), BuildMode::Release);
        let got = parse(&strings(&["build", "--debug"])).expect("parse");
        assert_eq!(got.build_mode_flag(), Some(BuildMode::Debug));
        let got_second = parse(&strings(&["test", "--release", "//a:t"])).expect("parse");
        assert_eq!(got_second.build_mode_flag(), Some(BuildMode::Release));
    }

    #[test]
    fn build_mode_flags_reject_conflicts_and_foreign_commands() {
        for command in Command::value_variants() {
            let command_second = *command;
            if !BUILD_MODE_OWNERS.contains(&command_second) {
                continue;
            }
            let words = [command_second.name(), "--debug", "--release"];
            assert_usage(words, parse(&strings(&words)).unwrap_err(), &["--debug"]);
        }
        for words in [
            vec!["coverage", "--debug"],
            vec!["coverage", "--release"],
            vec!["lint", "--debug"],
            vec!["check", "--release"],
            vec!["generate", "--debug"],
            vec!["sync", "--release"],
            vec!["status", "--debug"],
            vec!["docs", "--debug"],
            vec!["docs", "--release"],
        ] {
            assert!(
                matches!(
                    parse(&strings(&words)),
                    Err(ArgsError::UnsupportedOption {
                        command: _command,
                        option: _option
                    })
                ),
                "words: {words:?}"
            );
        }
    }

    #[test]
    fn filter_build_mode_configs_drops_the_selected_build_mode_and_rejects_others() {
        let options = strings(&[
            "--config=dx_build_dev",
            "--config",
            "dx_build_dev",
            "--keep",
        ]);
        let kept = filter_build_mode_configs(&options, Some(BuildMode::Dev)).expect("kept");
        assert_eq!(kept, strings(&["--keep"]));
        drop(filter_build_mode_configs(&options, Some(BuildMode::Release)).unwrap_err());
        assert_eq!(
            filter_build_mode_configs(&options, None).expect("all"),
            options
        );
    }
}
