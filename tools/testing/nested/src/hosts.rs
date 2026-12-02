//! Record mode analyses every nested `build`, `test`, `coverage` and `run` once per host platform,
//! so one host records the downloads of every host.

use std::ffi::OsString;
use std::path::Path;

/// The name the host platform repository is injected under.
pub const REPO: &str = "dx_record_hosts";

/// `name=constraint,constraint;...` for every host platform, from `//core/modules:platforms.bzl`.
const SPEC: &str = env!("DX_NESTED_HOST_PLATFORMS");

/// Flags that name an output file of the command, which an analysis pass must not overwrite.
const OUTPUT_FLAGS: &[&str] = &[
    "--bes",
    "--build_event",
    "--execution_log",
    "--experimental_execution_log",
    "--experimental_workspace_rules_log_file",
    "--explain",
    "--profile",
    "--script_path",
];

/// Each host platform with its constraint labels, from `spec`.
fn platforms(spec: &str) -> Vec<(&str, Vec<&str>)> {
    spec.split(';')
        .filter_map(|entry| entry.split_once('='))
        .map(|(name, constraints)| (name, constraints.split(',').collect()))
        .collect()
}

/// The `BUILD.bazel` of the injected repository: one `platform` per host platform.
#[must_use]
pub fn build_file() -> String {
    render(SPEC)
}

fn render(spec: &str) -> String {
    platforms(spec)
        .iter()
        .map(|(name, constraints)| {
            let labels: Vec<String> = constraints.iter().map(|c| format!("\"{c}\"")).collect();
            format!(
                "platform(name = \"{name}\", constraint_values = [{}])\n",
                labels.join(", ")
            )
        })
        .collect()
}

/// The argument lists that analyse the command in `forwarded` with each host platform as host and
/// default target, logging repository rules to `log(platform)`; none for any other command.
/// `startup` follows the forwarded startup flags, so it wins over them.
pub fn passes(
    forwarded: &[OsString],
    startup: &[String],
    repo: &Path,
    log: &dyn Fn(&str) -> String,
) -> Vec<Vec<OsString>> {
    passes_for(SPEC, forwarded, startup, repo, log)
}

fn passes_for(
    spec: &str,
    forwarded: &[OsString],
    extra: &[String],
    repo: &Path,
    log: &dyn Fn(&str) -> String,
) -> Vec<Vec<OsString>> {
    let at = forwarded
        .iter()
        .position(|arg| !arg.to_string_lossy().starts_with('-'))
        .unwrap_or(forwarded.len());
    let (forwarded_startup, rest) = forwarded.split_at(at);
    let Some((command, rest)) = rest.split_first() else {
        return Vec::new();
    };
    let command = command.to_string_lossy();
    let (command, run) = match command.as_ref() {
        "build" | "test" | "coverage" => (command.as_ref(), false),
        "run" => ("build", true),
        _ => return Vec::new(),
    };
    let mut kept: Vec<OsString> = Vec::new();
    let mut target = false;
    for arg in rest {
        let text = arg.to_string_lossy();
        if run && (text == "--" || (target && !text.starts_with('-'))) {
            break;
        }
        if OUTPUT_FLAGS.iter().any(|flag| text.starts_with(flag)) {
            continue;
        }
        target |= !text.starts_with('-');
        kept.push(arg.clone());
    }
    platforms(spec)
        .iter()
        .map(|(name, _)| {
            let mut args: Vec<OsString> = forwarded_startup.to_vec();
            args.extend(extra.iter().map(OsString::from));
            args.extend(
                [
                    command.to_owned(),
                    "--nobuild".to_owned(),
                    "--keep_going".to_owned(),
                    "--experimental_convenience_symlinks=ignore".to_owned(),
                    format!(
                        "--inject_repository={REPO}={}",
                        repo.display().to_string().replace('\\', "/")
                    ),
                    format!("--host_platform=@{REPO}//:{name}"),
                    format!("--experimental_workspace_rules_log_file={}", log(name)),
                ]
                .map(OsString::from),
            );
            args.extend(kept.iter().cloned());
            args
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPEC: &str = "linux_x86_64=@@platforms//os:linux,@@platforms//cpu:x86_64;\
                        windows_arm64=@@platforms//os:windows,@@platforms//cpu:aarch64";

    fn strings(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    fn passes_of(args: &[&str]) -> Vec<Vec<String>> {
        passes_for(
            SPEC,
            &strings(args),
            &["--output_base=/p".to_owned()],
            Path::new("/r"),
            &|name| format!("/logs/{name}.log"),
        )
        .into_iter()
        .map(|pass| {
            pass.into_iter()
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect()
        })
        .collect()
    }

    #[test]
    fn renders_one_platform_per_host() {
        assert_eq!(
            render(SPEC),
            "platform(name = \"linux_x86_64\", constraint_values = [\"@@platforms//os:linux\", \"@@platforms//cpu:x86_64\"])\n\
             platform(name = \"windows_arm64\", constraint_values = [\"@@platforms//os:windows\", \"@@platforms//cpu:aarch64\"])\n"
        );
    }

    #[test]
    fn the_spec_names_every_host_platform_and_its_msvc_variant() {
        let names: Vec<&str> = platforms(super::SPEC)
            .iter()
            .map(|(name, _)| *name)
            .collect();
        let hosts: Vec<&str> = names
            .iter()
            .copied()
            .filter(|name| !name.ends_with("_msvc"))
            .collect();
        assert_eq!(hosts, dx_platforms::HOST_PLATFORMS);
        for name in names.iter().filter_map(|name| name.strip_suffix("_msvc")) {
            assert!(name.starts_with("windows_"), "{name}");
        }
    }

    #[test]
    fn a_test_is_analysed_once_per_host_without_its_output_files() {
        let passes = passes_of(&[
            "--nohome_rc",
            "test",
            "--build_event_json_file=/x.json",
            "--test_output=errors",
            "//app:all",
        ]);
        assert_eq!(passes.len(), 2);
        assert_eq!(
            passes[1],
            [
                "--nohome_rc",
                "--output_base=/p",
                "test",
                "--nobuild",
                "--keep_going",
                "--experimental_convenience_symlinks=ignore",
                "--inject_repository=dx_record_hosts=/r",
                "--host_platform=@dx_record_hosts//:windows_arm64",
                "--experimental_workspace_rules_log_file=/logs/windows_arm64.log",
                "--test_output=errors",
                "//app:all",
            ]
        );
    }

    #[test]
    fn a_run_builds_its_target_without_the_program_arguments() {
        let passes = passes_of(&["run", "--config=x", "//tool", "arg", "--", "--flag"]);
        assert_eq!(passes[0][1], "build");
        assert_eq!(passes[0][8..], ["--config=x", "//tool"]);
        let passes = passes_of(&["run", "//tool", "--", "arg"]);
        assert_eq!(passes[0][8..], ["//tool"]);
    }

    #[test]
    fn other_commands_get_no_pass() {
        for args in [
            &["query", "//..."][..],
            &["mod", "deps"],
            &["--version"],
            &["shutdown"],
        ] {
            assert!(passes_of(args).is_empty(), "{args:?}");
        }
    }
}
