//! The Go toolchains hub declares one SDK per exec platform. Each SDK repository `rules_go` names after
//! a download tag keeps the `_<goos>_<goarch>` suffix of its exec platform, the host's too, and the
//! host compatible SDK is the host's toolchain SDK, so SDK paths and action keys match upstream
//! `rules_go` on every host.

extern crate alloc;

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeMap;
    use std::env::consts;
    use std::path::PathBuf;

    type Sdks = BTreeMap<(String, String), Vec<String>>;

    fn quoted<'line>(line: &'line str, key: &str) -> Option<&'line str> {
        line.trim()
            .strip_prefix(key)?
            .strip_prefix(" = \"")?
            .strip_suffix("\",")
    }

    fn hub_sdks() -> (PathBuf, Sdks) {
        let build = dx_testing::env_file("DX_GO_TOOLCHAINS_BUILD");
        let text = dx_testing::read_text(&build);
        let mut sdks = Sdks::new();
        let mut repo = None;
        let mut goarch = None;
        for line in text.lines() {
            if let Some(value) = quoted(line, "go_toolchain_repo") {
                repo = Some(value.trim_start_matches('@').to_owned());
                continue;
            }
            if let Some(value) = quoted(line, "exec_goarch") {
                goarch = Some(value.to_owned());
                continue;
            }
            if let Some(goos) = quoted(line, "exec_goos")
                && let (Some(sdk_repo), Some(sdk_arch)) = (repo.take(), goarch.take())
            {
                assert!(
                    !goos.is_empty() && !sdk_arch.is_empty(),
                    "{sdk_repo} has no resolved exec platform, so a duplicate of it would go unnoticed"
                );
                sdks.entry((goos.to_owned(), sdk_arch))
                    .or_default()
                    .push(sdk_repo);
            }
        }
        assert!(!sdks.is_empty(), "{} declares no Go SDK", build.display());
        (build, sdks)
    }

    fn host_go_platform() -> Option<(String, String)> {
        let goos = match consts::OS {
            "linux" => "linux",
            "macos" => "darwin",
            "windows" => "windows",
            _ => return None,
        };
        let goarch = match consts::ARCH {
            "x86_64" => "amd64",
            "aarch64" => "arm64",
            _ => return None,
        };
        Some((goos.to_owned(), goarch.to_owned()))
    }

    #[test]
    fn each_exec_platform_has_one_sdk() {
        let (build, sdks) = hub_sdks();
        let shared: Vec<_> = sdks.iter().filter(|entry| entry.1.len() > 1).collect();
        assert!(
            shared.is_empty(),
            "{} registers several SDKs for one exec platform: {shared:?}",
            build.display()
        );
    }

    #[test]
    fn download_sdk_repos_keep_their_platform_suffix() {
        let (build, sdks) = hub_sdks();
        let host = host_go_platform();
        assert!(
            host.as_ref()
                .is_some_and(|platform| sdks.contains_key(platform)),
            "{} registers no Go SDK for the host {host:?} ({} {}): {sdks:?}",
            build.display(),
            consts::OS,
            consts::ARCH
        );
        let unsuffixed: Vec<_> = sdks
            .iter()
            .flat_map(|(platform, repos)| {
                let suffix = format!("_{}_{}", platform.0, platform.1);
                repos
                    .iter()
                    .filter(move |repo| repo.contains("_download_") && !repo.ends_with(&suffix))
            })
            .collect();
        assert!(
            unsuffixed.is_empty(),
            "{} registers download SDK repositories without their exec platform suffix: {unsuffixed:?}",
            build.display()
        );
    }

    #[test]
    fn host_compatible_sdk_is_the_hosts_toolchain_sdk() {
        let (build, sdks) = hub_sdks();
        let canonical = dx_testing::env_text("DX_GO_HOST_COMPATIBLE_SDK_REPO");
        let repo = canonical.rsplit_once('+').map(|(_, name)| name);
        let host_repos = host_go_platform().and_then(|host| sdks.get(&host));
        assert!(
            repo.is_some_and(|wanted| host_repos
                .is_some_and(|repos| repos.iter().any(|candidate| candidate == wanted))),
            "go_host_compatible_sdk_label picks {canonical:?}, but {} registers {host_repos:?} for the host",
            build.display()
        );
    }
}
