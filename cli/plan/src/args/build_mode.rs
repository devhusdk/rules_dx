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
    use super::super::{assert_usage, parse};
    use super::*;
    use crate::args::command::owners::BUILD_MODE_OWNERS;
    use dx_testing::cli::strings;

    #[test]
    fn an_unknown_deploy_build_mode_is_refused() {
        for mode in [BuildMode::Debug, BuildMode::Dev, BuildMode::Release] {
            assert_eq!(BuildMode::parse_attr(mode.name()), Some(mode));
        }
        for unknown in ["", "staging", "Release"] {
            assert_eq!(BuildMode::parse_attr(unknown), None, "{unknown:?}");
        }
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
    fn build_mode_flags_override_the_default_of_the_command() {
        for (words, flag, mode) in [
            (&["build"][..], None, BuildMode::Dev),
            (&["run"], None, BuildMode::Dev),
            (&["test"], None, BuildMode::Dev),
            (&["deploy"], None, BuildMode::Release),
            (
                &["build", "--debug"],
                Some(BuildMode::Debug),
                BuildMode::Debug,
            ),
            (
                &["test", "--release", "//a:t"],
                Some(BuildMode::Release),
                BuildMode::Release,
            ),
            (
                &["deploy", "--debug"],
                Some(BuildMode::Debug),
                BuildMode::Debug,
            ),
        ] {
            let got = parse(&strings(words)).unwrap_or_else(|error| panic!("{words:?}: {error}"));
            assert_eq!(got.build_mode_flag(), flag, "{words:?}");
            assert_eq!(got.build_mode(), mode, "{words:?}");
        }
    }

    #[test]
    fn debug_and_release_refuse_each_other() {
        for command in BUILD_MODE_OWNERS {
            for flags in [["--debug", "--release"], ["--release", "--debug"]] {
                let words = [command.name(), flags[0], flags[1]];
                assert_usage(
                    words,
                    parse(&strings(&words)).unwrap_err(),
                    &["--debug", "--release", "cannot be used with"],
                );
            }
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
