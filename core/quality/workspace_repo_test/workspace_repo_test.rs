#[cfg(test)]
mod tests {
    use dx_nested_core as nested;
    use std::collections::BTreeSet;
    use std::fs;

    const MODULE: &str = r#"module(name = "rules_dx")

dx_langs = use_extension("//core/modules:extensions.bzl", "dx_langs")
use_repo(dx_langs, "dx_langs")

dx = use_extension("//core:extensions.bzl", "dx")
dx.tools(language = "markdown", format = [], lint = ["vale"])
dx.tools(language = "python", format = [], lint = ["ruff"], typecheck = [])
use_repo(dx, "dx_workspace")
"#;

    const EXTENSIONS: &str = r#"load("//core/quality:workspace_extension.bzl", _dx = "dx")

dx = _dx
"#;

    const CORE_DEFS: &str = r#"load("//core/quality:native_config.bzl", _dx_tool_config = "dx_tool_config")

dx_tool_config = _dx_tool_config

def dx_generated_policy(name, **_kwargs):
    native.filegroup(name = name)
"#;

    const FAMILIES: &str = "--repo_env=DX_FAMILIES=markdown,python";

    struct Step {
        edits: &'static [(&'static str, &'static str)],
        name: &'static str,
        ruff: Result<&'static [&'static str], &'static str>,
        vale: &'static [&'static str],
    }

    const STEPS: [Step; 5] = [
        Step {
            edits: &[
                ("ruff.toml", "extend = \"configs/base.toml\"\n"),
                (".vale.ini", "StylesPath = styles\n"),
                ("styles/Dx/First.yml", "extends: existence\n"),
            ],
            name: "a reference to a missing file",
            ruff: Err("configs/base.toml"),
            vale: &[".vale.ini", "styles/Dx/First.yml"],
        },
        Step {
            edits: &[("configs/base.toml", "line-length = 100\n")],
            name: "the missing file is written",
            ruff: Ok(&["configs/base.toml", "ruff.toml"]),
            vale: &[".vale.ini", "styles/Dx/First.yml"],
        },
        Step {
            edits: &[("styles/Dx/Second.yml", "extends: existence\n")],
            name: "a new file under the vale styles",
            ruff: Ok(&["configs/base.toml", "ruff.toml"]),
            vale: &[".vale.ini", "styles/Dx/First.yml", "styles/Dx/Second.yml"],
        },
        Step {
            edits: &[("configs/BUILD.bazel", ""), ("styles/Dx/BUILD.bazel", "")],
            name: "a package around the referenced files",
            ruff: Ok(&["configs/base.toml", "ruff.toml"]),
            vale: &[".vale.ini", "styles/Dx/First.yml", "styles/Dx/Second.yml"],
        },
        Step {
            edits: &[("ruff.toml", "extend = \"../shared/ruff.toml\"\n")],
            name: "a reference to a file outside the repo",
            ruff: Err("../shared/ruff.toml"),
            vale: &[".vale.ini", "styles/Dx/First.yml", "styles/Dx/Second.yml"],
        },
    ];

    #[track_caller]
    fn bound(case: &nested::Case, tool: &str, step: &str) -> BTreeSet<String> {
        let target = format!("@dx_workspace//:{tool}");
        let files = case.bazel(&["cquery", FAMILIES, "--output=files", &target]);
        assert!(
            files.status.success(),
            "{step}: {target}:\n{}",
            files.combined()
        );
        files
            .stdout
            .lines()
            .filter_map(|line| line.split_once("+dx_workspace/"))
            .map(|(_, path)| path.to_owned())
            .collect()
    }

    fn set(paths: &[&str]) -> BTreeSet<String> {
        paths.iter().map(|path| (*path).to_owned()).collect()
    }

    #[test]
    fn root_configs_follow_the_workspace_and_a_bad_reference_fails_only_its_own_tool() {
        let case = nested::case("workspace_repo");
        case.write("BUILD.bazel", "");
        case.write("MODULE.bazel", MODULE);
        for source in dx_testing::env_rootpaths("DX_WORKSPACE_REPO_SOURCES") {
            let text = dx_testing::must(fs::read_to_string(source.resolve()), source.as_str());
            case.write(source.as_str(), &text);
            let package = source.parent().expect("a source inside a package");
            case.write(package.join("BUILD.bazel").as_str(), "");
        }
        case.write("core/BUILD.bazel", "");
        case.write("core/defs.bzl", CORE_DEFS);
        case.write("core/extensions.bzl", EXTENSIONS);

        for step in STEPS {
            for (path, text) in step.edits {
                case.write(path, text);
            }
            let name = step.name;
            assert_eq!(bound(&case, "vale", name), set(step.vale), "{name}: vale");
            let vale = case.bazel(&["build", FAMILIES, "@dx_workspace//:vale"]);
            assert!(vale.status.success(), "{name}:\n{}", vale.combined());
            let files = bound(&case, "ruff", name);
            let ruff = case.bazel(&["build", FAMILIES, "@dx_workspace//:ruff"]);
            match step.ruff {
                Ok(paths) => {
                    assert_eq!(files, set(paths), "{name}: ruff");
                    assert!(ruff.status.success(), "{name}:\n{}", ruff.combined());
                }
                Err(reference) => {
                    assert!(!ruff.status.success(), "{name}: ruff builds");
                    assert!(
                        ruff.combined().contains(reference),
                        "{name}: the error does not name `{reference}`:\n{}",
                        ruff.combined()
                    );
                }
            }
        }

        let tag = "dx.tools(language = \"pythn\")\n";
        case.write("MODULE.bazel", &format!("{MODULE}{tag}"));
        let bad = case.bazel(&["build", FAMILIES, "@dx_workspace//:vale"]);
        let place = format!("MODULE.bazel:{}:", MODULE.lines().count() + 1);
        assert!(!bad.status.success(), "a bad tag builds");
        for want in [place.as_str(), "unknown language `pythn`; choose from"] {
            assert!(
                bad.combined().contains(want),
                "no `{want}`:\n{}",
                bad.combined()
            );
        }
    }
}
