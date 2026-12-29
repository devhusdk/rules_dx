use crate::Env;
use crate::archive::basename;
use crate::config::GithubConfig;
use crate::config::{stderr_line, stdout_line};
use crate::run::{
    DeployRun, OwnerGate, PUBLISH_CHILD_ENV_KEEP, exit_text, pages_redact, run_publish,
    scrubbed_command,
};
use crate::stage::private_dir;
use base64::Engine as _;
use base64::engine::general_purpose;
use core::fmt::Write as _;
use std::fs;
use std::io;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

pub(crate) const HOMEBREW_TAP_GATE: OwnerGate = OwnerGate {
    tool: "homebrew_tap_deploy",
    action: "publish",
    credentials: &["HOMEBREW_TAP_API_TOKEN"],
    approved: "HOMEBREW_TAP_PUBLISH_APPROVED",
};

const GH_CHILD_ENV_EXTRA: &[&str] = &[
    "GH_HOST",
    "GH_CONFIG_DIR",
    "GH_PROMPT_DISABLED",
    "XDG_CONFIG_HOME",
];

pub(crate) struct HomebrewLaunch<'input> {
    pub(crate) binary: &'input str,
    pub(crate) deploy_name: &'input str,
    pub(crate) desc: &'input str,
    pub(crate) formula: &'input str,
    pub(crate) gh_rloc: &'input str,
    pub(crate) homepage: &'input str,
    pub(crate) release_rloc: &'input str,
    pub(crate) repo: &'input str,
    pub(crate) ruby_rloc: &'input str,
    pub(crate) tap: &'input str,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct FormulaAsset {
    pub(crate) arch: &'static str,
    pub(crate) name: String,
    pub(crate) os: &'static str,
    pub(crate) sha256: String,
}

pub(crate) fn homebrew_asset_platform(base: &str) -> Option<(&'static str, &'static str)> {
    let lower = base.to_ascii_lowercase();
    let single = Path::new(&lower)
        .extension()
        .is_some_and(|ext| ext == "tgz" || ext == "zip");
    if !(lower.ends_with(".tar.gz") || single) {
        return None;
    }
    let has = |words: &[&str]| words.iter().any(|word| lower.contains(word));
    let os = if has(&["darwin", "macos", "apple"]) {
        "macos"
    } else if has(&["linux"]) {
        "linux"
    } else {
        return None;
    };
    let arch = if has(&["arm64", "aarch64"]) {
        "arm"
    } else if has(&["x86_64", "amd64", "x64"]) {
        "intel"
    } else {
        return None;
    };
    Some((os, arch))
}

pub(crate) fn homebrew_class_name(formula: &str) -> String {
    let mut out = String::new();
    let mut upper = true;
    for ch in formula.chars() {
        if ch == '-' || ch == '_' {
            upper = true;
        } else if upper {
            out.push(ch.to_ascii_uppercase());
            upper = false;
        } else {
            out.push(ch);
        }
    }
    out
}

fn ruby_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '\\' | '"' | '#' => {
                out.push('\\');
                out.push(ch);
            }
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            _ => out.push(ch),
        }
    }
    out
}

pub(crate) fn homebrew_render_formula(
    launch: &HomebrewLaunch<'_>,
    tag: &str,
    assets: &[FormulaAsset],
) -> String {
    let version = tag.strip_prefix('v').unwrap_or(tag);
    let mut out = format!(
        "class {} < Formula\n  desc \"{}\"\n  homepage \"{}\"\n  version \"{version}\"\n",
        homebrew_class_name(launch.formula),
        ruby_escape(launch.desc),
        ruby_escape(launch.homepage),
    );
    for os in ["macos", "linux"] {
        let in_os: Vec<&FormulaAsset> = assets.iter().filter(|asset| asset.os == os).collect();
        if in_os.is_empty() {
            continue;
        }
        write!(out, "\n  on_{os} do\n").unwrap_or_default();
        for arch in ["arm", "intel"] {
            for asset in in_os.iter().filter(|asset| asset.arch == arch) {
                write!(
                    out,
                    "    on_{arch} do\n      url \"https://github.com/{}/releases/download/{tag}/{}\"\n      sha256 \"{}\"\n    end\n",
                    launch.repo, asset.name, asset.sha256
                )
                .unwrap_or_default();
            }
        }
        out.push_str("  end\n");
    }
    write!(
        out,
        "\n  def install\n    bin.install \"{}\"\n  end\nend\n",
        ruby_escape(launch.binary)
    )
    .unwrap_or_default();
    out
}

pub(crate) fn homebrew_collect_assets(assets: &[PathBuf]) -> io::Result<Vec<FormulaAsset>> {
    let invalid = |message: String| io::Error::new(io::ErrorKind::InvalidInput, message);
    let mut found: Vec<FormulaAsset> = Vec::new();
    for path in assets {
        let base = basename(path)?;
        let Some((os, arch)) = homebrew_asset_platform(&base) else {
            continue;
        };
        if let Some(first) = found
            .iter()
            .find(|asset| asset.os == os && asset.arch == arch)
        {
            return Err(invalid(format!(
                "assets {} and {base} are both {os} {arch}",
                first.name
            )));
        }
        let sha256 = dx_digest::sha256_file_hex(path)?;
        let listed = path.with_file_name(format!("{base}.sha256"));
        if listed.is_file() {
            let text = fs::read_to_string(&listed)?;
            if text.split_whitespace().next() != Some(sha256.as_str()) {
                return Err(invalid(format!(
                    "{base} does not match its checksum file {}",
                    listed.display()
                )));
            }
        }
        found.push(FormulaAsset {
            os,
            arch,
            name: base,
            sha256,
        });
    }
    if found.is_empty() {
        return Err(invalid(
            "the release has no .tar.gz or .zip asset named for a platform (darwin or linux, arm64 or x86_64)"
                .to_owned(),
        ));
    }
    found.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(found)
}

pub(crate) fn homebrew_build_staging(
    launch: &HomebrewLaunch<'_>,
    formula_text: &str,
    outdir: &Path,
) -> io::Result<PathBuf> {
    let staging = outdir.join(format!("{}-tap", launch.deploy_name));
    let formula_dir = staging.join("Formula");
    fs::create_dir_all(&formula_dir)?;
    fs::write(
        formula_dir.join(format!("{}.rb", launch.formula)),
        formula_text.as_bytes(),
    )?;
    let manifest = format!(
        "# would-run manifest for homebrew_tap_deploy\n{}\n",
        homebrew_api_command(launch)
    );
    fs::write(staging.join("would-run.txt"), manifest.as_bytes())?;
    Ok(staging)
}

fn homebrew_formula_path(launch: &HomebrewLaunch<'_>) -> String {
    format!(
        "repos/{}/contents/Formula/{}.rb",
        launch.tap, launch.formula
    )
}

pub(crate) fn homebrew_api_command(launch: &HomebrewLaunch<'_>) -> String {
    format!(
        "gh api -X PUT {} -f message=... -f content=<base64 formula>",
        homebrew_formula_path(launch)
    )
}

fn homebrew_commit_message(launch: &HomebrewLaunch<'_>, tag: &str) -> String {
    format!("{} {tag}", launch.formula)
}

fn homebrew_push(
    env: &Env,
    launch: &HomebrewLaunch<'_>,
    gh_bin: &Path,
    tag: &str,
    formula: &str,
    token: &str,
) -> i32 {
    let gh = |args: &[&str]| {
        let mut cmd = scrubbed_command(
            env,
            gh_bin,
            &[PUBLISH_CHILD_ENV_KEEP, GH_CHILD_ENV_EXTRA],
            &[("GH_TOKEN", token)],
        );
        let _: &mut Command = cmd.arg("api").args(args);
        run_publish(&mut cmd)
    };
    let path = homebrew_formula_path(launch);
    let existing = match gh(&[&path, "--jq", ".sha"]) {
        Ok(out) if out.success() => Some(String::from_utf8_lossy(&out.stdout).trim().to_owned()),
        Ok(out) if String::from_utf8_lossy(&out.stderr).contains("(HTTP 404)") => None,
        Ok(out) => {
            stderr_line(format_args!(
                "homebrew_tap_deploy: gh failed with {}: {}",
                exit_text(&out),
                pages_redact(&String::from_utf8_lossy(&out.stderr), token).trim_end()
            ));
            return 1;
        }
        Err(error) => {
            stderr_line(format_args!("homebrew_tap_deploy: {error}"));
            return 1;
        }
    };
    let content = general_purpose::STANDARD.encode(formula);
    let message = format!("message={}", homebrew_commit_message(launch, tag));
    let content_field = format!("content={content}");
    let mut args = vec![
        "-X",
        "PUT",
        path.as_str(),
        "-f",
        message.as_str(),
        "-f",
        content_field.as_str(),
    ];
    let sha_field = existing.map(|sha| format!("sha={sha}"));
    if let Some(ref field) = sha_field {
        args.extend(["-f", field.as_str()]);
    }
    match gh(&args) {
        Ok(out) if out.success() => {
            stdout_line(format_args!(
                "homebrew_tap_deploy: pushed Formula/{}.rb to {}",
                launch.formula, launch.tap
            ));
            0
        }
        Ok(out) => {
            stderr_line(format_args!(
                "homebrew_tap_deploy: gh failed with {}: {}",
                exit_text(&out),
                pages_redact(&String::from_utf8_lossy(&out.stderr), token).trim_end()
            ));
            1
        }
        Err(error) => {
            stderr_line(format_args!("homebrew_tap_deploy: {error}"));
            1
        }
    }
}

fn homebrew_syntax_check(env: &Env, ruby: &Path, formula: &Path) -> bool {
    let mut cmd = scrubbed_command(env, ruby, &[PUBLISH_CHILD_ENV_KEEP], &[]);
    match run_publish(cmd.arg("-c").arg(formula)) {
        Ok(out) if out.success() => {
            stdout_line(format_args!("  syntax: ruby -c ok"));
            true
        }
        Ok(out) => {
            io::stderr().write_all(&out.stderr).unwrap_or_default();
            stderr_line(format_args!(
                "homebrew_tap_deploy: ruby -c failed with {}",
                exit_text(&out)
            ));
            false
        }
        Err(error) => {
            stderr_line(format_args!("homebrew_tap_deploy: {error}"));
            false
        }
    }
}

pub(crate) fn homebrew_tap_main(env: &Env, launch: &HomebrewLaunch<'_>, argv: &[String]) -> i32 {
    let Some(run) = DeployRun::start(
        env,
        "homebrew_tap_deploy",
        "the formula is rendered from the pinned release",
        argv,
    ) else {
        return 1;
    };
    let Some(release_path) = run.resolve(launch.release_rloc) else {
        return 1;
    };
    let release: GithubConfig = match fs::read_to_string(&release_path)
        .map_err(|error| error.to_string())
        .and_then(|text| {
            serde_json::from_str::<serde_json::Value>(&text).map_err(|error| error.to_string())
        })
        .and_then(|value| {
            serde_json::from_value(
                value
                    .get("config")
                    .cloned()
                    .unwrap_or(serde_json::Value::Null),
            )
            .map_err(|error| error.to_string())
        }) {
        Ok(release) => release,
        Err(error) => {
            stderr_line(format_args!(
                "homebrew_tap_deploy: cannot read release config {}: {error}",
                release_path.display()
            ));
            return 1;
        }
    };
    let mut assets = Vec::new();
    for rloc in &release.asset_rlocs {
        let Some(path) = run.resolve(rloc) else {
            return 1;
        };
        assets.push(path);
    }
    let formula_assets = match homebrew_collect_assets(&assets) {
        Ok(found) => found,
        Err(error) => {
            stderr_line(format_args!("homebrew_tap_deploy: {error}"));
            return 1;
        }
    };
    let formula = homebrew_render_formula(launch, &release.tag, &formula_assets);
    if OwnerGate::requested(|key: &str| env.or_empty(key)) {
        let Some(secrets) =
            HOMEBREW_TAP_GATE.live_secrets(|key: &str| env.or_empty(key), Some(&release.tag))
        else {
            return 1;
        };
        let scratch = match private_dir("dx-homebrew-tap-") {
            Ok(scratch) => scratch,
            Err(error) => {
                stderr_line(format_args!(
                    "homebrew_tap_deploy: cannot create a private directory: {error}"
                ));
                return 1;
            }
        };
        let checked = scratch.path().join(format!("{}.rb", launch.formula));
        if let Err(error) = fs::write(&checked, formula.as_bytes()) {
            stderr_line(format_args!(
                "homebrew_tap_deploy: cannot write {}: {error}",
                checked.display()
            ));
            return 1;
        }
        let Some(ruby) = run.resolve(launch.ruby_rloc) else {
            return 1;
        };
        if !homebrew_syntax_check(env, &ruby, &checked) {
            return 1;
        }
        let Some(gh) = run.resolve(launch.gh_rloc) else {
            return 1;
        };
        return homebrew_push(
            env,
            launch,
            &gh,
            &release.tag,
            &formula,
            secrets.get("HOMEBREW_TAP_API_TOKEN"),
        );
    }
    match homebrew_build_staging(launch, &formula, run.outdir()) {
        Ok(staging) => {
            let file = staging
                .join("Formula")
                .join(format!("{}.rb", launch.formula));
            stdout_line(format_args!(
                "homebrew_tap_deploy: staged formula, pushing nothing:"
            ));
            stdout_line(format_args!("  tap: {}", launch.tap));
            stdout_line(format_args!("  tag: {}", release.tag));
            for asset in &formula_assets {
                stdout_line(format_args!(
                    "  asset: {} sha256:{}",
                    asset.name, asset.sha256
                ));
            }
            stdout_line(format_args!("  command: {}", homebrew_api_command(launch)));
            stdout_line(format_args!("  formula: {}", file.display()));
            let Some(ruby) = run.resolve(launch.ruby_rloc) else {
                return 1;
            };
            i32::from(!homebrew_syntax_check(env, &ruby, &file))
        }
        Err(error) => {
            stderr_line(format_args!("homebrew_tap_deploy: {error}"));
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolve_runfile;
    use crate::test_support::*;
    use std::env;

    fn launch() -> HomebrewLaunch<'static> {
        HomebrewLaunch {
            release_rloc: "release.json",
            deploy_name: "brew_demo",
            repo: "org/tool",
            tap: "org/homebrew-tap",
            formula: "my-tool",
            binary: "my-tool",
            desc: "Does things",
            homepage: "https://github.com/org/tool",
            ruby_rloc: "",
            gh_rloc: "",
        }
    }

    fn pinned_ruby() -> String {
        let rloc = env::var("DX_TEST_RUBY").expect("DX_TEST_RUBY");
        resolve_runfile(&runfiles_env(&[]), &rloc)
            .expect("pinned ruby")
            .to_string_lossy()
            .into_owned()
    }

    #[test]
    fn render_escapes_ruby_metacharacters() {
        let mut fixture = launch();
        fixture.desc = "A \"fast\" #{x} tool\\";
        fixture.binary = "b\"#{y}";
        let out = homebrew_render_formula(&fixture, "v1", &[]);
        assert!(
            out.contains("desc \"A \\\"fast\\\" \\#{x} tool\\\\\""),
            "{out}"
        );
        assert!(out.contains("bin.install \"b\\\"\\#{y}\""), "{out}");
    }

    #[test]
    fn platforms_come_from_archive_names() {
        assert_eq!(
            homebrew_asset_platform("t-aarch64-apple-darwin.tar.gz"),
            Some(("macos", "arm"))
        );
        assert_eq!(
            homebrew_asset_platform("t-linux-x86_64.tar.gz"),
            Some(("linux", "intel"))
        );
        assert_eq!(
            homebrew_asset_platform("t-linux-x86_64.tar.gz.sha256"),
            None
        );
        assert_eq!(homebrew_asset_platform("t-windows-x86_64.zip"), None);
    }

    #[test]
    fn class_names_follow_homebrew() {
        assert_eq!(homebrew_class_name("my-tool"), "MyTool");
        assert_eq!(homebrew_class_name("tool_2"), "Tool2");
    }

    #[test]
    fn formula_lists_each_platform_with_its_digest() {
        let assets = [
            FormulaAsset {
                os: "linux",
                arch: "intel",
                name: "t-linux-x86_64.tar.gz".to_owned(),
                sha256: "bb".to_owned(),
            },
            FormulaAsset {
                os: "macos",
                arch: "arm",
                name: "t-darwin-arm64.tar.gz".to_owned(),
                sha256: "aa".to_owned(),
            },
        ];
        let text = homebrew_render_formula(&launch(), "v1.2.3", &assets);
        assert!(text.starts_with("class MyTool < Formula"), "{text}");
        assert!(text.contains("version \"1.2.3\""), "{text}");
        let block = |scope: &str, name: &str, sha: &str| {
            let url = format!(
                "url \"https://github.com/org/tool/releases/download/v1.2.3/{name}\"\n      sha256 \"{sha}\""
            );
            let (_, rest) = text
                .split_once(scope)
                .unwrap_or_else(|| panic!("{scope}: {text}"));
            let (section, _) = rest.split_once("\n  end").expect("scope end");
            assert!(section.contains(&url), "{scope} {name}: {text}");
        };
        block("on_macos do", "t-darwin-arm64.tar.gz", "aa");
        block("on_linux do", "t-linux-x86_64.tar.gz", "bb");
        assert!(text.contains("bin.install \"my-tool\""), "{text}");
    }

    #[test]
    fn collect_checks_the_listed_checksum() {
        let scratch = scratch_dir();
        let archive = scratch.path().join("t-darwin-arm64.tar.gz");
        fs::write(&archive, b"bytes").expect("write archive");
        let digest = dx_digest::sha256_file_hex(&archive).expect("digest");
        let sums = scratch.path().join("t-darwin-arm64.tar.gz.sha256");
        fs::write(&sums, format!("{digest}  t-darwin-arm64.tar.gz\n")).expect("write sums");
        let found = homebrew_collect_assets(&[archive.clone(), sums.clone()]).expect("collect");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].sha256, digest);
        fs::write(&sums, "00  t-darwin-arm64.tar.gz\n").expect("write bad sums");
        let error = homebrew_collect_assets(&[archive, sums]).expect_err("mismatch");
        assert!(error.to_string().contains("does not match"), "{error}");
    }

    #[test]
    fn collect_refuses_a_release_without_platform_archives() {
        let error = homebrew_collect_assets(&[]).expect_err("empty");
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    }

    #[test]
    fn collect_refuses_two_archives_for_one_platform() {
        let scratch = scratch_dir();
        let assets = ["a-darwin-arm64.tar.gz", "b-macos-aarch64.zip"].map(|name| {
            let path = scratch.path().join(name);
            fs::write(&path, name).expect("write archive");
            path
        });
        let error = homebrew_collect_assets(&assets).expect_err("two");
        assert!(error.to_string().contains("are both macos arm"), "{error}");
    }

    #[cfg(unix)]
    #[test]
    fn a_live_run_writes_the_tap_only_when_every_gate_and_the_lookup_pass() {
        let approved = [
            ("HOMEBREW_TAP_PUBLISH_APPROVED", "1"),
            ("HOMEBREW_TAP_API_TOKEN", "tok"),
        ];
        let found = "[ \"$2\" = -X ] || echo abc123";
        for (case, tag, vars, gh_body, code, want) in [
            (
                "replaced",
                "v1.2.3",
                &approved[..],
                found,
                0,
                &["GET", "PUT abc123"][..],
            ),
            (
                "lookup fails",
                "v1.2.3",
                &approved,
                "echo 'gh: Server Error (HTTP 500)' >&2; exit 1",
                1,
                &["GET"],
            ),
            (
                "write fails",
                "v1.2.3",
                &approved,
                "[ \"$2\" != -X ] && echo abc123",
                1,
                &["GET", "PUT abc123"],
            ),
            ("placeholder", "v0.0.0", &approved, found, 1, &[]),
            ("no approval", "v1.2.3", &approved[1..], found, 1, &[]),
            ("no token", "v1.2.3", &approved[..1], found, 1, &[]),
        ] {
            let scratch = scratch_dir();
            let dir = scratch.path();
            drop(dx_testing::write_at(dir, "t-darwin-arm64.tar.gz", "mac"));
            drop(dx_testing::write_at(
                dir,
                "release.json",
                format!(
                    r#"{{"kind":"github","config":{{"deploy_name":"r","tag":"{tag}","asset_rlocs":["t-darwin-arm64.tar.gz"],"sign":"off"}}}}"#
                ),
            ));
            logging_script(&dir.join("ruby"), "exit 0");
            let gh = dir.join("gh");
            logging_script(&gh, gh_body);
            let mut launch = launch();
            launch.gh_rloc = "gh";
            launch.ruby_rloc = "ruby";
            let argv = ["prog".to_owned(), dx_testing::path_text(&dir.join("out"))];
            assert_eq!(
                homebrew_tap_main(&live_env(dir, dir, vars), &launch, &argv),
                code,
                "{case}"
            );
            let calls: Vec<String> = script_calls(&gh)
                .iter()
                .map(|call| {
                    let sha = call
                        .split_once("-f sha=")
                        .map_or("no sha", |(_, sent)| sent);
                    if call.starts_with("api -X PUT ") {
                        format!("PUT {sha}")
                    } else {
                        "GET".to_owned()
                    }
                })
                .collect();
            assert_eq!(calls, want, "{case}");
        }
    }

    #[test]
    fn live_run_pushes_the_formula_through_gh_api() {
        let scratch = scratch_dir();
        let runfiles = scratch.path().join("runfiles");
        fs::create_dir_all(&runfiles).expect("runfiles");
        fs::write(runfiles.join("t-darwin-arm64.tar.gz"), b"mac").expect("write asset");
        fs::write(
            runfiles.join("release.json"),
            r#"{"kind":"github","config":{"deploy_name":"r","tag":"v1.2.3","asset_rlocs":["t-darwin-arm64.tar.gz"],"sign":"off"}}"#,
        )
        .expect("write release");
        drop(stub_tool(&runfiles, "gh-api-put"));
        let gh_rloc = dx_path::host::host_filename("gh-api-put");
        let log = runfiles.join("gh.log");
        let outdir = scratch.path().join("out");
        let argv = vec!["prog".to_owned(), outdir.to_string_lossy().into_owned()];
        let ruby = pinned_ruby();
        let code = {
            let env = fake_env(&[
                ("RUNFILES_DIR", Some(runfiles.to_string_lossy().as_ref())),
                ("DX_DEPLOY_LIVE", Some("1")),
                ("HOMEBREW_TAP_PUBLISH_APPROVED", Some("1")),
                ("HOMEBREW_TAP_API_TOKEN", Some("tok")),
            ]);
            let mut launch = launch();
            launch.gh_rloc = &gh_rloc;
            launch.ruby_rloc = &ruby;
            homebrew_tap_main(&env, &launch, &argv)
        };
        assert_eq!(code, 0i32);
        let logged = fs::read_to_string(&log).expect("gh log");
        let lines: Vec<&str> = logged.lines().collect();
        assert_eq!(lines.len(), 2, "{logged}");
        assert_eq!(
            lines[0],
            "tok api repos/org/homebrew-tap/contents/Formula/my-tool.rb --jq .sha"
        );
        assert!(
            lines[1].starts_with(
                "tok api -X PUT repos/org/homebrew-tap/contents/Formula/my-tool.rb -f message=my-tool v1.2.3 -f content="
            ),
            "{logged}"
        );
        assert!(!lines[1].contains("sha="), "{logged}");
        assert_eq!(
            fs::read_dir(&outdir).expect("outdir").count(),
            0,
            "a live run wrote into the output tree"
        );
    }

    #[test]
    fn live_run_pushes_nothing_when_the_formula_fails_the_syntax_check() {
        let scratch = scratch_dir();
        let runfiles = scratch.path().join("runfiles");
        fs::create_dir_all(&runfiles).expect("runfiles");
        fs::write(runfiles.join("t-darwin-arm64.tar.gz"), b"mac").expect("write asset");
        fs::write(
            runfiles.join("release.json"),
            r#"{"kind":"github","config":{"deploy_name":"r","tag":"v1.2.3","asset_rlocs":["t-darwin-arm64.tar.gz"],"sign":"off"}}"#,
        )
        .expect("write release");
        drop(stub_tool(&runfiles, "gh-api-put"));
        drop(stub_tool(&runfiles, "record-1"));
        let gh_rloc = dx_path::host::host_filename("gh-api-put");
        let ruby_rloc = dx_path::host::host_filename("record-1");
        let log = runfiles.join("gh.log");
        let outdir = scratch.path().join("out");
        let argv = vec!["prog".to_owned(), outdir.to_string_lossy().into_owned()];
        let code = {
            let env = fake_env(&[
                ("RUNFILES_DIR", Some(runfiles.to_string_lossy().as_ref())),
                ("DX_DEPLOY_LIVE", Some("1")),
                ("HOMEBREW_TAP_PUBLISH_APPROVED", Some("1")),
                ("HOMEBREW_TAP_API_TOKEN", Some("tok")),
            ]);
            let mut launch = launch();
            launch.gh_rloc = &gh_rloc;
            launch.ruby_rloc = &ruby_rloc;
            homebrew_tap_main(&env, &launch, &argv)
        };
        assert_eq!(code, 1i32);
        assert!(!log.exists(), "gh ran");
    }

    #[test]
    fn dry_run_writes_the_formula_into_the_output_tree() {
        let ruby = pinned_ruby();
        let scratch = scratch_dir();
        let runfiles = scratch.path().join("runfiles");
        fs::create_dir_all(&runfiles).expect("runfiles");
        fs::write(runfiles.join("t-linux-amd64.tar.gz"), b"lin").expect("write asset");
        fs::write(
            runfiles.join("release.json"),
            r#"{"kind":"github","config":{"deploy_name":"r","tag":"v1.2.3","asset_rlocs":["t-linux-amd64.tar.gz"],"sign":"off"}}"#,
        )
        .expect("write release");
        let outdir = scratch.path().join("out");
        let argv = vec!["prog".to_owned(), outdir.to_string_lossy().into_owned()];
        let mut launch = launch();
        launch.ruby_rloc = &ruby;
        let env = fake_env(&[("RUNFILES_DIR", Some(runfiles.to_string_lossy().as_ref()))]);
        let code = homebrew_tap_main(&env, &launch, &argv);
        assert_eq!(code, 0i32);
        let text =
            fs::read_to_string(outdir.join("brew_demo-tap/Formula/my-tool.rb")).expect("formula");
        assert!(text.contains("on_linux do"), "{text}");
        assert!(outdir.join("brew_demo-tap/would-run.txt").is_file());
    }

    #[test]
    fn syntax_check_accepts_a_formula_and_rejects_a_malformed_one() {
        let ruby = PathBuf::from(pinned_ruby());
        let scratch = scratch_dir();
        let good = scratch.path().join("good.rb");
        let bad = scratch.path().join("bad.rb");
        fs::write(&good, "class Good < Formula\nend\n").expect("write good");
        fs::write(&bad, "class Bad < Formula\n  def\n").expect("write bad");
        assert!(homebrew_syntax_check(&Env::default(), &ruby, &good));
        assert!(!homebrew_syntax_check(&Env::default(), &ruby, &bad));
    }

    #[test]
    fn syntax_check_fails_when_ruby_cannot_run() {
        let scratch = scratch_dir();
        let formula = scratch.path().join("f.rb");
        fs::write(&formula, "class F < Formula\nend\n").expect("write");
        assert!(!homebrew_syntax_check(
            &Env::default(),
            &scratch.path().join("missing-ruby"),
            &formula
        ));
    }
}
