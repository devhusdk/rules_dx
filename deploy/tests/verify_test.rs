#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use dx_testing::assert_exit_code;
    use dx_testing::assert_success;
    use dx_testing::env_file;
    use dx_testing::http::{Reply, RequestLog, requests, serve as serve_with};
    use serde_json::{Value, json};
    use std::collections;
    use std::env;
    use std::ffi::OsString;
    use std::fs;
    use std::io::{self, Write as _};
    use std::path::{Path, PathBuf};
    use std::process;
    use std::thread;

    macro_rules! note {
        ($($arg:tt)*) => {
            let _ignored: io::Result<()> = writeln!(io::stdout(), $($arg)*);
        };
    }

    fn run_deploy(
        prog: &Path,
        config_var: &str,
        args: &[&str],
        env: &[(&str, &str)],
    ) -> io::Result<dx_testing::Run> {
        let config_file = env_file(config_var);
        let config = config_file.to_string_lossy();
        let mut vars = env.to_vec();
        vars.push(("DX_DEPLOY_CONFIG", config.as_ref()));
        dx_testing::run(prog, args, &vars)
    }

    fn archive_case() {
        let tarball = env_file("DX_ARCHIVE_TARBALL");
        let checksum = env_file("DX_ARCHIVE_CHECKSUM");
        let member = format!(
            "{}{}",
            env::var("DX_ARCHIVE_MEMBER").expect("DX_ARCHIVE_MEMBER must name the member"),
            env::consts::EXE_SUFFIX
        );

        let listing = tar_listing(&fs::read(&tarball).expect("read tarball"));
        assert!(
            listing.contains(&member),
            "archive member '{member}' not found in {}\ntarball contents:\n{listing:?}",
            tarball.display()
        );

        let checksum_text = fs::read_to_string(&checksum).expect("read checksum");
        let expected = checksum_text
            .split_whitespace()
            .next()
            .expect("checksum field");
        let actual = dx_testing::sha256_file(&tarball).expect("hash tarball");
        assert_eq!(
            expected,
            actual,
            "checksum mismatch for {}\n  expected: {expected}\n  actual:   {actual}",
            tarball.display()
        );
    }

    fn homebrew_case() {
        let prog = env_file("DX_HOMEBREW_PROG");
        let outdir_dir = dx_test_scratch::tempdir("homebrew-out");
        let outdir = outdir_dir.path();
        let run = run_deploy(
            &prog,
            "DX_HOMEBREW_CONFIG",
            &[outdir.to_str().expect("utf8 outdir")],
            &[],
        )
        .expect("homebrew launcher must execute");
        let out = run.combined();
        assert_eq!(run.status.code(), Some(0i32), "{out}");
        let mac = dx_testing::sha256_file(&env_file("DX_HOMEBREW_MAC")).expect("hash mac asset");
        let linux =
            dx_testing::sha256_file(&env_file("DX_HOMEBREW_LINUX")).expect("hash linux asset");
        let formula_path = outdir
            .join("homebrew_demo-tap")
            .join("Formula")
            .join("homebrew-demo.rb");
        assert_eq!(
            out.lines().collect::<Vec<_>>(),
            [
                "homebrew_tap_deploy: staged formula, pushing nothing:".to_owned(),
                "  tap: example/homebrew-tap".to_owned(),
                "  tag: v1.2.3".to_owned(),
                format!("  asset: homebrew_demo-darwin-arm64.tar.gz sha256:{mac}"),
                format!("  asset: homebrew_demo-linux-x86_64.tar.gz sha256:{linux}"),
                "  command: gh api -X PUT repos/example/homebrew-tap/contents/Formula/homebrew-demo.rb -f message=... -f content=<base64 formula>".to_owned(),
                format!("  formula: {}", formula_path.display()),
                "  syntax: ruby -c ok".to_owned(),
            ],
            "homebrew report"
        );
        let formula = fs::read_to_string(&formula_path).expect("staged formula");
        let release = "https://github.com/example/homebrew-demo/releases/download/v1.2.3";
        assert_eq!(
            formula,
            format!(
                r#"class HomebrewDemo < Formula
  desc "homebrew-demo"
  homepage "https://github.com/example/homebrew-demo"
  version "1.2.3"

  on_macos do
    on_arm do
      url "{release}/homebrew_demo-darwin-arm64.tar.gz"
      sha256 "{mac}"
    end
  end

  on_linux do
    on_intel do
      url "{release}/homebrew_demo-linux-x86_64.tar.gz"
      sha256 "{linux}"
    end
  end

  def install
    bin.install "homebrew-demo"
  end
end
"#
            ),
            "staged formula"
        );
    }

    fn report_values<'a>(out: &'a str, key: &str) -> Vec<&'a str> {
        let prefix = format!("  {key}: ");
        out.lines()
            .filter_map(|line| line.strip_prefix(prefix.as_str()))
            .collect()
    }

    fn github_case() {
        let prog = env_file("DX_GITHUB_PROG");
        let want_tag = env::var("DX_GITHUB_TAG").expect("DX_GITHUB_TAG must name the tag");
        let assets = env::var("DX_GITHUB_ASSETS").expect("DX_GITHUB_ASSETS must list assets");

        let run =
            run_deploy(&prog, "DX_GITHUB_CONFIG", &[], &[]).expect("github launcher must execute");
        let out = run.combined();
        assert_eq!(
            out.lines().next(),
            Some("github_deploy: staged draft release, publishing nothing:"),
            "{out}"
        );
        assert_eq!(report_values(&out, "tag"), [want_tag.as_str()], "{out}");
        let staged: Vec<&str> = report_values(&out, "asset")
            .into_iter()
            .map(|asset| asset.split_once(" (").map_or(asset, |(name, _path)| name))
            .collect();
        let mut want_assets: Vec<&str> = assets.split_whitespace().collect();
        want_assets.sort_unstable();
        assert_eq!(staged, want_assets, "{out}");
        let want_sbom = env::var("DX_GITHUB_SBOM").expect("DX_GITHUB_SBOM must describe the SBOM");
        assert_eq!(report_values(&out, "sbom"), [want_sbom.as_str()], "{out}");
        assert_eq!(
            report_values(&out, "command"),
            [format!(
                "gh release create {want_tag} {} --draft --verify-tag",
                want_assets.join(" ")
            )],
            "{out}"
        );

        let bare = dx_testing::run(&prog, &[], &[]).expect("unconfigured run must execute");
        assert_exit_code(&bare, 2);
        assert_eq!(
            bare.stderr.lines().collect::<Vec<_>>(),
            ["deploy_tool: DX_DEPLOY_CONFIG not set: run with bazel run or dx deploy"],
            "unconfigured run"
        );
    }

    fn cloudflare_case() {
        let prog = env_file("DX_CLOUDFLARE_PROG");
        let production = env_file("DX_CLOUDFLARE_PRODUCTION_PROG");
        let token = "dx-test-token-123";
        let env = [
            ("DX_DEPLOY_LIVE", "1"),
            ("CLOUDFLARE_PUBLISH_APPROVED", "1"),
            ("CLOUDFLARE_API_TOKEN", token),
            ("AMBIENT_SECRET", "ambient"),
            ("DX_BUILD_MODE", "release"),
        ];

        let preview = run_deploy(&prog, "DX_CLOUDFLARE_CONFIG", &[], &env)
            .expect("preview deploy must execute");
        let preview_out = preview.combined();
        assert!(
            preview.status.success(),
            "preview deploy failed\n{preview_out}"
        );
        assert_eq!(
            preview_out.lines().collect::<Vec<_>>(),
            [
                "cloudflare_pages_deploy: deployed dx-demo (branch feature/demo, preview, build_mode: release)",
                "  account: 0123456789abcdef0123456789abcdef",
                "  project: dx-demo",
                "  branch: feature/demo",
                "  intent: preview",
                "  files: 3 (167 bytes)",
                "  deployment: dep-clean",
                "  url: https://feature-demo.dx-demo.pages.dev",
            ],
            "preview report"
        );

        let folder = dx_test_scratch::tempdir("dx-pages-folder-");
        dx_testing::write(&folder.path().join("index.html"), b"<html></html>");
        let folder_arg = folder.path().to_string_lossy();
        let named = run_deploy(
            &env_file("DX_CLOUDFLARE_FOLDER_PROG"),
            "DX_CLOUDFLARE_FOLDER_CONFIG",
            &[folder_arg.as_ref()],
            &[],
        )
        .expect("folder check must execute");
        let named_out = named.combined();
        assert!(named.status.success(), "folder check failed\n{named_out}");
        assert!(
            named_out.contains("  files: 1 (13 bytes)\n"),
            "folder check\n{named_out}"
        );

        let live = run_deploy(
            &production,
            "DX_CLOUDFLARE_PRODUCTION_CONFIG",
            &[],
            &[
                ("DX_DEPLOY_LIVE", "1"),
                ("CLOUDFLARE_PUBLISH_APPROVED", "1"),
                ("CLOUDFLARE_API_TOKEN", token),
            ],
        )
        .expect("production deploy must execute");
        let live_out = live.combined();
        assert!(
            live.status.success(),
            "production deploy failed\n{live_out}"
        );
        assert_eq!(
            live_out.lines().collect::<Vec<_>>(),
            [
                "cloudflare_pages_deploy: deployed dx-demo (branch main, production, build_mode: <unset>)",
                "  account: 0123456789abcdef0123456789abcdef",
                "  project: dx-demo",
                "  branch: main",
                "  intent: production",
                "  files: 3 (167 bytes)",
                "  deployment: dep-clean",
                "  url: https://main.dx-demo.pages.dev",
            ],
            "production report"
        );

        let pinned = env_file("DX_CLOUDFLARE_DEFAULT_PROG");
        let real = run_deploy(
            &pinned,
            "DX_CLOUDFLARE_DEFAULT_CONFIG",
            &[],
            &[
                ("DX_DEPLOY_LIVE", "1"),
                ("CLOUDFLARE_PUBLISH_APPROVED", "1"),
                ("CLOUDFLARE_API_TOKEN", "bogus-token"),
            ],
        )
        .expect("pinned wrangler run must execute");
        let real_out = real.combined();
        assert!(!real.status.success(), "{real_out}");
        assert_eq!(
            real_out.lines().next(),
            Some(
                "cloudflare_pages_deploy: cloudflare_default_wrangler: wrangler failed with exit 1; nothing is confirmed published"
            ),
            "the pinned wrangler must start and fail on the bogus token\n{real_out}"
        );
        assert!(
            !real_out.contains("bogus-token"),
            "token leaked\n{real_out}"
        );
    }

    fn resources_case() {
        let by_base = |var: &str| {
            let mut found = collections::BTreeMap::new();
            for rel in dx_testing::env_rootpaths(var) {
                let _unused = found.insert(rel.file_name().to_owned(), rel.resolve());
            }
            found
        };
        let plain_files = by_base("DX_RESOURCES_PLAIN");
        let processed_files = by_base("DX_RESOURCES_PROCESSED");
        let logo = fs::read_to_string(&plain_files["logo.txt"]).expect("read staged logo");
        assert_eq!(logo, "dx resources demo logo v1\n", "logo contents");
        let sprite = fs::read_to_string(&plain_files["sprite.bin"]).expect("read staged sprite");
        assert_eq!(sprite, "dx-generated-sprite-v1", "sprite contents");
        let staged_logo =
            fs::read_to_string(&processed_files["logo.txt"]).expect("read processed logo");
        assert_eq!(
            staged_logo, "DX-RESOURCES-DEMO-V1\ndx resources demo logo v1\n",
            "staged logo contents"
        );
        let staged_sprite =
            fs::read_to_string(&processed_files["sprite.bin"]).expect("read processed sprite");
        assert_eq!(
            staged_sprite, "DX-RESOURCES-DEMO-V1\ndx-generated-sprite-v1",
            "staged sprite contents"
        );
    }

    fn helm_case() {
        let outdir_dir = dx_test_scratch::tempdir("helm-demo");
        let outdir = outdir_dir.path();
        let run = run_deploy(
            &env_file("DX_HELM_PROG"),
            "DX_HELM_CONFIG",
            &[outdir.to_string_lossy().as_ref()],
            &[],
        )
        .expect("helm_chart_deploy must execute");
        let out = run.combined();
        assert!(run.status.success(), "helm_chart_deploy failed\n{out}");
        let package = outdir
            .join("helm_demo-package")
            .join("dx-helm-demo-1.2.3.tgz");
        assert!(package.is_file(), "{out}");
        assert_eq!(
            out.lines()
                .skip_while(|line| !line.starts_with("helm_chart_deploy: "))
                .collect::<Vec<_>>(),
            [
                "helm_chart_deploy: staged dx-helm-demo-1.2.3.tgz (build_mode: <unset>)".to_owned(),
                format!("  package: {}", package.display()),
            ],
            "helm report"
        );
    }

    fn rubygems_case() {
        let outdir_dir = dx_test_scratch::tempdir("rubygems-demo");
        let outdir = outdir_dir.path();
        let run = run_deploy(
            &env_file("DX_RUBYGEMS_PROG"),
            "DX_RUBYGEMS_CONFIG",
            &[outdir.to_string_lossy().as_ref()],
            &[("PATH", "/nonexistent")],
        )
        .expect("rubygems_deploy must execute");
        let out = run.combined();
        assert!(run.status.success(), "rubygems_deploy failed\n{out}");
        let gem = outdir.join("rubygems_demo-0.0.0.gem");
        assert!(gem.is_file(), "{out}");
        assert_eq!(
            out.lines().collect::<Vec<_>>(),
            [
                "rubygems_deploy: staged rubygems_demo 0.0.0 (build_mode: <unset>)".to_owned(),
                format!("  gem: {}", gem.display()),
            ],
            "rubygems report"
        );
    }

    fn demo_case() {
        let outdir_dir = dx_test_scratch::tempdir("demo-dry-run");
        let outdir = outdir_dir.path();
        let want = env::var("DX_DEMO_WANT").expect("DX_DEMO_WANT must name the report header");
        let run = run_deploy(
            &env_file("DX_DEMO_PROG"),
            "DX_DEMO_CONFIG",
            &[outdir.to_string_lossy().as_ref()],
            &[],
        )
        .expect("deploy launcher must execute");
        let out = run.combined();
        assert!(run.status.success(), "dry run failed\n{out}");
        assert!(
            out.lines().any(|line| line == want),
            "no report header '{want}'\n{out}"
        );
    }

    fn oci_stage(prog: &Path, config_var: &str, name: &str) -> (dx_test_scratch::TempDir, PathBuf) {
        let outdir = dx_test_scratch::tempdir(name);
        let run = run_deploy(
            prog,
            config_var,
            &[outdir.path().to_string_lossy().as_ref()],
            &[],
        )
        .expect("oci deploy must execute");
        let out = run.combined();
        assert!(run.status.success(), "oci deploy failed\n{out}");
        let layout = out
            .lines()
            .find_map(|line| line.strip_prefix("  layout: "))
            .map_or_else(|| panic!("no layout line\n{out}"), PathBuf::from);
        (outdir, layout)
    }

    fn oci_case() {
        let (_layout_guard, layout) =
            oci_stage(&env_file("DX_OCI_PROG"), "DX_OCI_CONFIG", "oci-demo");
        let blobs = layout.join("blobs").join("sha256");
        for entry in fs::read_dir(&blobs).expect("read blobs") {
            let path = entry.expect("blob entry").path();
            let name = path
                .file_name()
                .expect("blob name")
                .to_string_lossy()
                .into_owned();
            assert_eq!(
                dx_testing::sha256_file(&path).expect("hash blob"),
                name,
                "blob digest names the blob"
            );
        }
        let blob = |reference: &Value| {
            let digest = reference.as_str().expect("digest string");
            let hex = digest.strip_prefix("sha256:").expect("sha256 digest");
            dx_testing::read_json(&blobs.join(hex)).expect("blob json")
        };
        let index = dx_testing::read_json(&layout.join("index.json")).expect("index");
        assert_eq!(
            index["manifests"][0]["annotations"]["org.opencontainers.image.ref.name"],
            env::var("DX_OCI_REF").unwrap_or_else(|_| "ghcr.io/oci_demo:latest".to_owned()),
            "index ref name"
        );
        let manifest = blob(&index["manifests"][0]["digest"]);
        if env::var_os("DX_OCI_BASE_PROG").is_some() {
            let (_base_guard, base) = oci_stage(
                &env_file("DX_OCI_BASE_PROG"),
                "DX_OCI_BASE_CONFIG",
                "oci-demo-base",
            );
            let base_index = dx_testing::read_json(&base.join("index.json")).expect("base index");
            let base_blobs = base.join("blobs").join("sha256");
            let digest = base_index["manifests"][0]["digest"]
                .as_str()
                .expect("base digest");
            let base_manifest = dx_testing::read_json(
                &base_blobs.join(digest.get(7..).expect("string slice within bounds")),
            )
            .expect("base manifest");
            assert_eq!(
                manifest["config"], base_manifest["config"],
                "manifest config"
            );
            assert_eq!(
                manifest["layers"], base_manifest["layers"],
                "manifest layers"
            );
        }
        let layers = manifest["layers"].as_array().expect("layers");
        assert!(!layers.is_empty(), "{manifest}");
        for layer in layers {
            let hex = layer["digest"].as_str().expect("layer digest");
            assert!(
                blobs
                    .join(hex.get(7..).expect("string slice within bounds"))
                    .is_file(),
                "{hex}"
            );
        }
        let config = blob(&manifest["config"]["digest"]);
        assert_eq!(
            config["config"]["Entrypoint"],
            json!(["/app/hello"]),
            "image entrypoint"
        );
        assert_eq!(config["os"], "linux", "image os");
        assert_eq!(config["architecture"], "amd64", "image architecture");
        assert_eq!(
            config["rootfs"]["diff_ids"].as_array().map(Vec::len),
            Some(layers.len()),
            "{config}"
        );
    }

    fn serve(root: PathBuf) -> (String, RequestLog) {
        serve_with(move |target| {
            let path = target.split(['?', '#']).next().unwrap_or_default();
            let segments: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
            let mut file = root.clone();
            for segment in &segments {
                file.push(segment);
            }
            if path.ends_with('/') || file.is_dir() {
                file.push("index.html");
            }
            if segments.contains(&"..") || !file.is_file() {
                return None;
            }
            let content_type = if file.extension().is_some_and(|ext| ext == "html") {
                "text/html"
            } else {
                "application/octet-stream"
            };
            Some(Reply {
                content_type,
                body: fs::read(&file).unwrap_or_default(),
            })
        })
        .expect("start loopback server")
    }

    fn stage(
        var: &str,
        config_var: &str,
        house_name: &str,
        project: &str,
        target_name: &str,
    ) -> (dx_test_scratch::TempDir, PathBuf) {
        let prog = env_file(var);
        let outdir = dx_test_scratch::tempdir("pypi-out");
        let run = run_deploy(
            &prog,
            config_var,
            &[outdir.path().to_string_lossy().as_ref()],
            &[],
        )
        .expect("pypi_deploy program must execute");
        assert_success(&run);
        let house = outdir.path().join(house_name);
        let index = house.join("simple-index");
        assert!(
            index.join(project).join("index.html").is_file(),
            "{}",
            run.combined()
        );
        assert!(!index.join(target_name).exists(), "{}", house.display());
        (outdir, house)
    }

    fn kept_env(command: &mut process::Command) {
        let mut vars: Vec<(String, OsString)> = Vec::new();
        if let Some(path) = env::var_os("PATH") {
            let kept: Vec<PathBuf> = env::split_paths(&path)
                .filter(|dir| {
                    let text = dir.to_string_lossy();
                    !text.contains("Visual Studio") && !text.contains("Windows Kits")
                })
                .collect();
            vars.push(("PATH".to_owned(), env::join_paths(kept).expect("join PATH")));
        }
        for key in ["SYSTEMROOT", "TEMP", "TMP", "HOME", "USERPROFILE"] {
            if let Some(value) = env::var_os(key) {
                vars.push((key.to_owned(), value));
            }
        }
        let _cleared = command.env_clear().envs(vars);
    }

    fn install_output(url: &str, spelling: &str) -> (process::Output, dx_test_scratch::TempDir) {
        let uv = env_file("DX_PYPI_UV");
        let python = env_file("DX_PYPI_PYTHON");
        let cache = dx_test_scratch::tempdir("pypi-uv-cache");
        let target = dx_test_scratch::tempdir("pypi-target");
        let mut command = process::Command::new(&uv);
        kept_env(&mut command);
        let _configured = command
            .env("UV_CACHE_DIR", cache.path())
            .env("UV_NO_CONFIG", "1")
            .env("UV_PYTHON_DOWNLOADS", "never")
            .args([
                "pip",
                "install",
                "--no-config",
                "--no-cache",
                "--no-build",
                "--no-deps",
                "--strict",
                "--python",
            ])
            .arg(&python)
            .arg("--default-index")
            .arg(format!("{url}/simple-index/"))
            .arg("--target")
            .arg(target.path())
            .arg(spelling);
        let output = command.run_output().expect("uv must execute");
        (output, target)
    }

    fn install(url: &str, spelling: &str) -> dx_test_scratch::TempDir {
        let (output, target) = install_output(url, spelling);
        assert!(
            output.status.success(),
            "uv pip install {spelling} failed\n{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        target
    }

    fn run_module(target: &Path, module: &str) -> process::Output {
        let mut command = process::Command::new(env_file("DX_PYPI_PYTHON"));
        kept_env(&mut command);
        let _configured = command.env("PYTHONPATH", target).args(["-m", module]);
        command.run_output().expect("python must execute")
    }

    fn check_module(target: &Path, module: &str, expected: &str) {
        let output = run_module(target, module);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout).trim(),
            expected,
            "{module}"
        );
    }

    fn pypi_case() {
        let wheel = "dx_pypi_probe-1.0-py3-none-any.whl";
        let (_house_guard, house) = stage(
            "DX_PYPI_PROG",
            "DX_PYPI_CONFIG",
            "dx_pypi_probe-wheelhouse",
            "dx-pypi-probe",
            "dx_pypi_probe",
        );
        let (url, log) = serve(house.clone());
        thread::scope(|scope| {
            let url = url.as_str();
            let installs: Vec<_> = [
                "Dx_Pypi.Probe",
                "dx_pypi_probe",
                "DX.PYPI.PROBE",
                "dx--pypi__probe",
                "dx-pypi-probe",
            ]
            .into_iter()
            .map(|spelling| {
                scope.spawn(move || {
                    let target_dir = install(url, spelling);
                    check_module(target_dir.path(), "dx_pypi_probe", "dx-pypi-probe ok");
                })
            })
            .collect();
            for install in installs {
                install.join().expect("install thread");
            }
        });
        let seen = requests(&log);
        assert!(
            seen.iter()
                .any(|path| path == "/simple-index/dx-pypi-probe/"),
            "{seen:?}"
        );
        assert!(
            seen.iter().any(|path| path.ends_with(&format!("/{wheel}"))),
            "{seen:?}"
        );
        let sdist = "dx_pypi_probe-1.0.tar.gz";
        let link = |file: &str| {
            let digest = dx_testing::sha256_file(&house.join(file)).expect("hash release file");
            format!("<a href=\"../../{file}#sha256={digest}\">{file}</a><br/>")
        };
        let index = fs::read_to_string(
            house
                .join("simple-index")
                .join("dx-pypi-probe")
                .join("index.html"),
        )
        .expect("read index");
        assert_eq!(
            index.lines().collect::<Vec<_>>(),
            [
                "<!DOCTYPE html>".to_owned(),
                "<html><body>".to_owned(),
                link(wheel),
                link(sdist),
                "</body></html>".to_owned(),
            ],
            "simple index"
        );

        let legacy = "Dx_Pypi.Probe-1.0-py3-none-any.whl";
        let (_legacy_guard, legacy_house) = stage(
            "DX_PYPI_RENAMED_PROG",
            "DX_PYPI_RENAMED_CONFIG",
            "pypi_probe_release-wheelhouse",
            "dx-pypi-probe",
            "pypi_probe_release",
        );
        assert!(
            legacy_house.join(legacy).is_file(),
            "{}",
            legacy_house.display()
        );
        let (legacy_url, legacy_log) = serve(legacy_house);
        let target_dir = install(&legacy_url, "Dx_Pypi.Probe");
        let target = target_dir.path();
        check_module(target, "dx_pypi_probe", "dx-pypi-probe ok");
        let legacy_seen = requests(&legacy_log);
        assert!(
            legacy_seen
                .iter()
                .any(|path| path.ends_with(&format!("/{legacy}"))),
            "{legacy_seen:?}"
        );

        let prog = env_file("DX_PYPI_MISMATCH_PROG");
        let outdir_dir = dx_test_scratch::tempdir("pypi-mismatch");
        let outdir = outdir_dir.path();
        let run = run_deploy(
            &prog,
            "DX_PYPI_MISMATCH_CONFIG",
            &[outdir.to_string_lossy().as_ref()],
            &[],
        )
        .expect("pypi_deploy program must execute");
        assert!(!run.status.success(), "{}", run.combined());
        assert_eq!(
            run.stderr.lines().collect::<Vec<_>>(),
            [
                "pypi_deploy: wheel dx_pypi_probe-1.0-py3-none-any.whl is dx-pypi-probe 1.0 but sdist dx_other-1.0.tar.gz is dx-other 1.0"
            ],
            "mismatched sdist"
        );

        typed_case();
    }

    fn typed_case() {
        let (_house_guard, house) = stage(
            "DX_TYPED_PROG",
            "DX_TYPED_CONFIG",
            "dx_typed_probe-wheelhouse",
            "dx-typed-probe",
            "dx_typed_probe",
        );
        let (url, _log) = serve(house);
        let target_dir = install(&url, "dx_typed_probe");
        let target = target_dir.path();
        check_module(target, "dx_ns.typed_probe", "dx-typed-probe hello");
        let package = target.join("dx_ns").join("typed_probe");
        assert!(
            package.join("py.typed").is_file(),
            "typed package ships py.typed and stubs"
        );
        assert!(
            package.join("__init__.pyi").is_file(),
            "typed package ships stubs"
        );
        assert!(
            !target.join("dx_ns").join("__init__.py").exists(),
            "namespace package has no __init__.py"
        );

        let (_nodata_guard, nodata_house) = stage(
            "DX_TYPED_NODATA_PROG",
            "DX_TYPED_NODATA_CONFIG",
            "typed_probe_nodata-wheelhouse",
            "dx-typed-probe",
            "typed_probe_nodata",
        );
        let (nodata_url, _nodata_log) = serve(nodata_house);
        let nodata_dir = install(&nodata_url, "dx_typed_probe");
        let nodata_target = nodata_dir.path();
        let output = run_module(nodata_target, "dx_ns.typed_probe");
        assert!(!output.status.success(), "probe import must fail");
        assert_eq!(
            String::from_utf8_lossy(&output.stderr)
                .lines()
                .collect::<Vec<_>>(),
            ["dx-typed-probe: missing data/greeting.txt"],
            "probe without its data file"
        );
    }

    fn probe(python: &Path, code: &str) -> String {
        let output = process::Command::new(python)
            .args(["-I", "-c", code])
            .run_output()
            .expect("python must execute");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    fn no_compilers(command: &mut process::Command) -> Option<dx_test_scratch::TempDir> {
        if cfg!(windows) {
            return None;
        }
        let empty = dx_test_scratch::tempdir("pypi-empty-path");
        let _path = command.env("PATH", empty.path());
        Some(empty)
    }

    fn import_from(target: &Path, cwd: &Path) -> process::Output {
        let mut command = process::Command::new(env_file("DX_PYPI_PYTHON"));
        kept_env(&mut command);
        let _empty = no_compilers(&mut command);
        let _configured = command.current_dir(cwd).env("PYTHONPATH", target).args([
            "-c",
            "import dx_native_probe; print(dx_native_probe.greet())",
        ]);
        command.run_output().expect("python must execute")
    }

    fn native_files(root: &Path, found: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(root).expect("read dir").flatten() {
            let path = entry.path();
            if path.is_dir() {
                native_files(&path, found);
            } else {
                found.push(path);
            }
        }
    }

    fn elf_dynamic(library: &Path) -> dx_testing_artifacts::elf::Dynamic {
        let dynamic = dx_testing_artifacts::elf::dynamic(library)
            .unwrap_or_else(|| panic!("{} is not ELF", library.display()));
        note!("{}: {dynamic:?}", library.display());
        dynamic
    }

    fn not_relative(dynamic: &dx_testing_artifacts::elf::Dynamic) -> Vec<&str> {
        dynamic
            .rpath
            .iter()
            .chain(&dynamic.runpath)
            .map(String::as_str)
            .filter(|path| !path.starts_with("$ORIGIN"))
            .collect()
    }

    fn assert_native_links(core: &Path) {
        let dynamic = elf_dynamic(core);
        let libpython: Vec<&String> = dynamic
            .needed
            .iter()
            .filter(|name| name.starts_with("libpython"))
            .collect();
        assert_eq!(libpython, Vec::<&String>::new(), "{dynamic:?}");
        assert_eq!(not_relative(&dynamic), Vec::<&str>::new(), "{dynamic:?}");
    }

    fn pypi_native_case() {
        let python = env_file("DX_PYPI_PYTHON");
        let version = probe(
            &python,
            "import sys; print('cp%d%d' % sys.version_info[:2])",
        );
        let suffix = probe(
            &python,
            "import sysconfig; print(sysconfig.get_config_var('EXT_SUFFIX'))",
        );
        assert_eq!(version, "cp312", "native probe wheel is built for cp312");
        let (platform, ext_name) = if cfg!(windows) {
            ("win_amd64", "pyd")
        } else {
            ("linux_x86_64", "so")
        };
        let wheel = format!("dx_native_probe-1.0-{version}-{version}-{platform}.whl");
        let (_house_guard, house) = stage(
            "DX_NATIVE_PROG",
            "DX_NATIVE_CONFIG",
            "dx_native_probe-wheelhouse",
            "dx-native-probe",
            "dx_native_probe",
        );
        assert!(house.join(&wheel).is_file(), "{}", house.display());
        let (url, _log) = serve(house.clone());
        let target_dir = install(&url, "dx_native_probe");
        let target = target_dir.path();

        let mut files = Vec::new();
        native_files(target, &mut files);
        let natives: Vec<&PathBuf> = files
            .iter()
            .filter(|path| path.extension().is_some_and(|found| found == ext_name))
            .collect();
        assert_eq!(natives.len(), 1, "{files:?}");
        assert_eq!(
            *natives[0],
            target
                .join("dx_native_probe")
                .join(format!("ext_core{suffix}")),
            "native extension location"
        );
        for path in &files {
            let extension = path
                .extension()
                .and_then(|found| found.to_str())
                .unwrap_or("");
            assert!(!["h", "a", "o"].contains(&extension), "{}", path.display());
        }

        for typed in ["py.typed", "__init__.pyi"] {
            assert!(
                target.join("dx_native_probe").join(typed).is_file(),
                "{typed} missing from {files:?}"
            );
        }
        if cfg!(target_os = "linux") {
            assert_native_links(natives[0]);
        }

        let cwd_dir = dx_test_scratch::tempdir("pypi-native-cwd");
        let cwd = cwd_dir.path();
        let output = import_from(target, cwd);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout).trim(),
            "dx-native-probe native",
            "native probe output"
        );
        let moved = target.with_file_name(format!(
            "{}-moved",
            target
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("t")
        ));
        fs::rename(target, &moved).expect("rename install dir");
        let moved_output = import_from(&moved, cwd);
        assert!(
            moved_output.status.success(),
            "{}",
            String::from_utf8_lossy(&moved_output.stderr)
        );
        check_module(&moved, "dx_native_probe", "dx-native-probe native");

        let digest = dx_testing::sha256_file(&house.join(&wheel)).expect("hash wheel");
        note!("python {version} wheel {wheel} sha256 {digest}");

        pypi_wrong_abi(platform, &suffix);
    }

    fn pypi_wrong_abi(platform: &str, suffix: &str) {
        let outdir_dir = dx_test_scratch::tempdir("pypi-wrongabi");
        let outdir = outdir_dir.path();
        let run = run_deploy(
            &env_file("DX_NATIVE_WRONGABI_PROG"),
            "DX_NATIVE_WRONGABI_CONFIG",
            &[outdir.to_string_lossy().as_ref()],
            &[],
        )
        .expect("pypi_deploy program must execute");
        assert!(!run.status.success(), "{}", run.combined());
        assert_eq!(
            run.stderr.lines().collect::<Vec<_>>(),
            [format!(
                "pypi_deploy: wheel dx_native_probe-1.0-cp311-cp311-{platform}.whl is tagged cp311 but contains dx_native_probe/ext_core{suffix} built for cp312"
            )],
            "wrong-abi wheel"
        );

        let (_house_guard, house) = stage(
            "DX_NATIVE_NOCORE_PROG",
            "DX_NATIVE_NOCORE_CONFIG",
            "native_probe_nocore-wheelhouse",
            "dx-native-probe",
            "native_probe_nocore",
        );
        let (url, _log) = serve(house);
        let (output, target_dir) = install_output(&url, "dx_native_probe");
        let target = target_dir.path();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let cwd_dir = dx_test_scratch::tempdir("pypi-native-nocore-cwd");
        let nocore_output = import_from(target, cwd_dir.path());
        assert!(!nocore_output.status.success(), "import must fail");
        assert_eq!(
            String::from_utf8_lossy(&nocore_output.stderr)
                .lines()
                .last(),
            Some("ModuleNotFoundError: No module named 'dx_native_probe.ext_core'"),
            "{}",
            String::from_utf8_lossy(&nocore_output.stderr)
        );
    }

    fn archiver_imports(
        members: &[(String, PathBuf)],
        check: &str,
        provides: &[&str],
    ) -> process::Output {
        let out_dir = dx_test_scratch::tempdir("pypi-imports");
        let out = out_dir.path().join("ok");
        let mut command = process::Command::new(env_file("DX_ARCHIVER"));
        let _unused = command
            .args(["archiver", "--imports"])
            .arg(out)
            .args(["--check", check]);
        for name in provides {
            let _provided = command.args(["--provides", name]);
        }
        for (name, path) in members {
            let _member = command.arg(format!("{name}={}", path.display()));
        }
        command.run_output().expect("archiver must execute")
    }

    fn installed_binaries(target: &Path) -> Vec<(String, PathBuf)> {
        let mut found = Vec::new();
        native_files(&target.join("dx_native_probe"), &mut found);
        found
            .into_iter()
            .filter_map(|path| {
                let name = path.file_name()?.to_str()?.to_owned();
                let lower = name.to_ascii_lowercase();
                let ext = lower.rsplit_once('.').map(|(_, suffix)| suffix);
                matches!(ext, Some("dll" | "pyd")).then_some((name, path))
            })
            .collect()
    }

    fn unresolved_imports(refusal: &process::Output, core: &str) -> Vec<String> {
        let stderr = String::from_utf8_lossy(&refusal.stderr);
        assert!(!refusal.status.success(), "{stderr}");
        let prefix = format!("archiver: {core}: not shipped and not a system import: ");
        let lines: Vec<&str> = stderr.lines().collect();
        let list = match lines.as_slice() {
            [line, _advice] => line.strip_prefix(prefix.as_str()),
            _ => None,
        }
        .unwrap_or_else(|| {
            panic!("one '{prefix}[...]' refusal and its advice expected:\n{stderr}")
        });
        let mut names: Vec<String> = serde_json::from_str::<Vec<String>>(list)
            .unwrap_or_else(|error| panic!("{error}: {stderr}"))
            .iter()
            .map(|name| name.to_ascii_lowercase())
            .collect();
        names.sort();
        names
    }

    fn pypi_native_msvc_case() {
        let core = |members: &[(String, PathBuf)]| {
            members
                .iter()
                .find(|(name, _)| {
                    name.rsplit_once('.')
                        .is_some_and(|(_, found)| found == "pyd")
                })
                .map(|(name, _)| name.clone())
                .expect("wheel must contain the extension")
        };
        let (_house_guard, house) = stage(
            "DX_MSVC_PROG",
            "DX_MSVC_CONFIG",
            "native_probe_msvc-wheelhouse",
            "dx-native-probe",
            "native_probe_msvc",
        );
        let (url, _log) = serve(house);
        let target_dir = install(&url, "dx_native_probe");
        let target = target_dir.path();
        let members = installed_binaries(target);
        note!("wheel binaries:");
        for (name, path) in &members {
            note!("  {name} {}", path.display());
        }
        let core = core(&members);
        let mut shipped: Vec<String> = members
            .iter()
            .map(|(name, _)| name.to_ascii_lowercase())
            .collect();
        shipped.sort();
        assert_eq!(
            shipped,
            [
                core.to_ascii_lowercase().as_str(),
                "msvcp140.dll",
                "msvcp140_1.dll",
                "msvcp140_2.dll",
                "vcruntime140.dll",
                "vcruntime140_1.dll",
            ],
            "wheel binaries"
        );
        let notice = target.join("dx_native_probe-1.4.dist-info/licenses/msvc_vcruntime");
        assert_eq!(
            fs::read(&notice).expect("wheel must ship the runtime notice"),
            fs::read(env_file("DX_MSVC_NOTICE")).expect("declared notice must be readable"),
            "runtime notice contents"
        );
        let full = archiver_imports(&members, &core, &["python3*"]);
        assert!(
            full.status.success(),
            "{}",
            String::from_utf8_lossy(&full.stderr)
        );
        let alone: Vec<_> = members
            .iter()
            .filter(|(name, _)| *name == core)
            .cloned()
            .collect();
        let runtime = ["vcruntime140.dll", "vcruntime140_1.dll"];
        assert_eq!(
            unresolved_imports(&archiver_imports(&alone, &core, &[]), &core),
            ["python312.dll", "vcruntime140.dll", "vcruntime140_1.dll"],
            "{core} alone, nothing provided"
        );
        assert_eq!(
            unresolved_imports(&archiver_imports(&alone, &core, &["python3*"]), &core),
            runtime,
            "{core} without the shipped runtime"
        );

        let cwd_dir = dx_test_scratch::tempdir("pypi-native-msvc-cwd");
        let cwd = cwd_dir.path();
        let imported = import_from(target, cwd);
        assert!(
            imported.status.success(),
            "{}",
            String::from_utf8_lossy(&imported.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&imported.stdout).trim(),
            "dx-native-probe native",
            "native probe output"
        );
        let moved = target.with_file_name(format!(
            "{}-moved",
            target
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("t")
        ));
        fs::rename(target, &moved).expect("rename install dir");
        let moved_output = import_from(&moved, cwd);
        assert!(
            moved_output.status.success(),
            "{}",
            String::from_utf8_lossy(&moved_output.stderr)
        );
        check_module(&moved, "dx_native_probe", "dx-native-probe native");
    }

    fn linked_import(target: &Path, code: &str) -> process::Output {
        let mut command = process::Command::new(env_file("DX_PYPI_PYTHON"));
        kept_env(&mut command);
        let _configured = command
            .env_remove("LD_LIBRARY_PATH")
            .env("PYTHONPATH", target)
            .args(["-c", code]);
        let _empty = no_compilers(&mut command);
        command.run_output().expect("python must execute")
    }

    fn pypi_native_linked_case() {
        let call = "from dx_native_probe import ext_linked; print(ext_linked.add(2, 3))";
        let (_house_guard, house) = stage(
            "DX_LINKED_PROG",
            "DX_LINKED_CONFIG",
            "native_probe_linked-wheelhouse",
            "dx-native-probe",
            "native_probe_linked",
        );
        let (url, _log) = serve(house);
        let target_dir = install(&url, "dx_native_probe");
        let target = target_dir.path();
        let package = target.join("dx_native_probe");
        let mut found = Vec::new();
        native_files(&package, &mut found);
        let libs: Vec<&PathBuf> = found
            .iter()
            .filter(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| {
                        name.starts_with("ext_linked")
                            && name
                                .rsplit_once('.')
                                .is_some_and(|(_, suffix)| suffix == "so")
                    })
            })
            .collect();
        assert_eq!(libs.len(), 1, "{found:?}");
        assert!(package.join("libdx_probe_helper.so").is_file(), "{found:?}");
        let notice = target.join("dx_native_probe-1.2.dist-info/licenses/dx_probe_helper_runtime");
        note!("{}", notice.display());
        assert_eq!(
            fs::read(&notice).expect("wheel must ship the helper notice"),
            fs::read(env_file("DX_LINKED_NOTICE")).expect("declared notice must be readable"),
            "helper notice contents"
        );
        let dynamic = elf_dynamic(libs[0]);
        assert!(
            dynamic
                .needed
                .iter()
                .any(|name| name == "libdx_probe_helper.so"),
            "{dynamic:?}"
        );
        assert!(
            dynamic.runpath.iter().any(|path| path == "$ORIGIN"),
            "{dynamic:?}"
        );
        assert_eq!(not_relative(&dynamic), Vec::<&str>::new(), "{dynamic:?}");

        let moved = target.with_file_name("moved-linked-target");
        fs::rename(target, &moved).expect("move install dir");
        let moved_output = linked_import(&moved, call);
        assert!(
            moved_output.status.success(),
            "{}",
            String::from_utf8_lossy(&moved_output.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&moved_output.stdout).trim(),
            "5",
            "linked probe output"
        );

        let (_nolib_guard, nolib_house) = stage(
            "DX_NOLIB_PROG",
            "DX_NOLIB_CONFIG",
            "native_probe_nolib-wheelhouse",
            "dx-native-probe",
            "native_probe_nolib",
        );
        let (nolib_url, _nolib_log) = serve(nolib_house);
        let nolib_dir = install(&nolib_url, "dx_native_probe");
        let nolib_target = nolib_dir.path();
        assert!(
            !nolib_target
                .join("dx_native_probe/libdx_probe_helper.so")
                .exists(),
            "helper library is not shipped"
        );
        let nolib_output = linked_import(nolib_target, call);
        assert!(!nolib_output.status.success(), "import must fail");
        assert_eq!(
            String::from_utf8_lossy(&nolib_output.stderr).lines().last(),
            Some(
                "ImportError: libdx_probe_helper.so: cannot open shared object file: No such file or directory"
            ),
            "{}",
            String::from_utf8_lossy(&nolib_output.stderr)
        );
    }

    fn tar_listing(bytes: &[u8]) -> Vec<String> {
        tar_modes(bytes).into_iter().map(|(name, _)| name).collect()
    }

    fn tar_modes(bytes: &[u8]) -> Vec<(String, usize)> {
        use flate2::read;
        let source: Box<dyn io::Read + '_> = if bytes.starts_with(&[0x1f, 0x8b]) {
            Box::new(read::MultiGzDecoder::new(bytes))
        } else {
            Box::new(bytes)
        };
        let mut archive = tar::Archive::new(source);
        archive.set_ignore_zeros(true);
        let mut names = Vec::new();
        for item in archive.entries().expect("read tar entries") {
            let entry = item.expect("read tar entry");
            let kind = entry.header().entry_type();
            if !(kind.is_file() || kind.is_symlink() || kind.is_hard_link()) {
                continue;
            }
            let raw = String::from_utf8_lossy(&entry.path_bytes()).into_owned();
            let path = raw.trim_start_matches("./");
            if !path.starts_with('.') {
                let mode = entry.header().mode().expect("tar entry mode");
                let bits = usize::try_from(mode & 0o7777).expect("tar mode fits in usize");
                names.push((path.to_owned(), bits));
            }
        }
        names.sort();
        names
    }

    fn deb_files(deb: &[u8]) -> Vec<(String, usize)> {
        assert!(deb.starts_with(b"!<arch>\n"), "deb is not an ar archive");
        let mut rest = deb.get(8..).expect("ar magic");
        while rest.len() >= 60 {
            let (header, after) = rest.split_at(60);
            let member = String::from_utf8_lossy(header.get(..16).expect("member name"))
                .trim()
                .to_owned();
            let size: usize = String::from_utf8_lossy(header.get(48..58).expect("member size"))
                .trim()
                .parse()
                .expect("ar member size");
            let body = after.get(..size).expect("member body");
            if member.starts_with("data.tar") {
                return tar_modes(body);
            }
            let padded = size.saturating_add(size.rem_euclid(2));
            rest = after.get(padded..).unwrap_or_default();
        }
        panic!("deb has no data.tar member");
    }

    const RPM_BUILDHOST: u32 = 1007;
    const RPM_FILEMODES: u32 = 1030;
    const RPM_DIRINDEXES: u32 = 1116;
    const RPM_BASENAMES: u32 = 1117;
    const RPM_DIRNAMES: u32 = 1118;

    fn be32(bytes: &[u8], at: usize) -> usize {
        let field = bytes
            .get(at..at.saturating_add(4))
            .and_then(|field| <[u8; 4]>::try_from(field).ok())
            .expect("rpm field within the file");
        usize::try_from(u32::from_be_bytes(field)).expect("rpm field fits in usize")
    }

    fn be16(bytes: &[u8], at: usize) -> usize {
        let field = bytes
            .get(at..at.saturating_add(2))
            .and_then(|field| <[u8; 2]>::try_from(field).ok())
            .expect("rpm field within the file");
        usize::from(u16::from_be_bytes(field))
    }

    fn rpm_header(
        rpm: &[u8],
        start: usize,
    ) -> (usize, collections::BTreeMap<u32, (usize, usize)>, &[u8]) {
        assert_eq!(
            rpm.get(start..start.saturating_add(4)),
            Some(&[0x8e, 0xad, 0xe8, 0x01][..]),
            "rpm header magic at {start}"
        );
        let count = be32(rpm, start.saturating_add(8));
        let size = be32(rpm, start.saturating_add(12));
        let index = start.saturating_add(16);
        let store = index.saturating_add(count.saturating_mul(16));
        let end = store.saturating_add(size);
        let tags = (0..count)
            .map(|entry| {
                let at = index.saturating_add(entry.saturating_mul(16));
                let tag = u32::try_from(be32(rpm, at)).expect("rpm tag");
                (
                    tag,
                    (
                        be32(rpm, at.saturating_add(8)),
                        be32(rpm, at.saturating_add(12)),
                    ),
                )
            })
            .collect();
        (end, tags, rpm.get(store..end).expect("rpm header store"))
    }

    fn rpm_strings(store: &[u8], (offset, count): (usize, usize)) -> Vec<String> {
        store
            .get(offset..)
            .expect("rpm string array")
            .split(|byte| *byte == 0)
            .take(count)
            .map(|name| String::from_utf8_lossy(name).into_owned())
            .collect()
    }

    struct RpmPackage {
        build_host: Vec<String>,
        files: Vec<(String, usize)>,
    }

    fn rpm_package(rpm: &[u8]) -> RpmPackage {
        assert_eq!(
            rpm.get(..4),
            Some(&[0xed, 0xab, 0xee, 0xdb][..]),
            "rpm lead magic"
        );
        let (signature_end, _, _) = rpm_header(rpm, 96);
        let (_, tags, store) = rpm_header(rpm, signature_end.next_multiple_of(8));
        let tag = |id: u32| {
            *tags
                .get(&id)
                .unwrap_or_else(|| panic!("rpm header has no tag {id}"))
        };
        let basenames = rpm_strings(store, tag(RPM_BASENAMES));
        let dirnames = rpm_strings(store, tag(RPM_DIRNAMES));
        let (modes, _) = tag(RPM_FILEMODES);
        let (indexes, count) = tag(RPM_DIRINDEXES);
        let mut files: Vec<(String, usize)> = (0..count)
            .map(|entry| {
                let dir = &dirnames[be32(store, indexes.saturating_add(entry.saturating_mul(4)))];
                let path = format!("{dir}{}", basenames[entry])
                    .trim_start_matches('/')
                    .to_owned();
                let mode = be16(store, modes.saturating_add(entry.saturating_mul(2)));
                (path, mode & 0o7777)
            })
            .collect();
        files.sort();
        RpmPackage {
            build_host: rpm_strings(store, tag(RPM_BUILDHOST)),
            files,
        }
    }

    fn linux_package_case() {
        github_case();
        let want: Vec<(String, usize)> = {
            let mut files: Vec<(String, usize)> = env::var("DX_PKG_FILES")
                .expect("DX_PKG_FILES must list the installed files")
                .split_whitespace()
                .map(|file| {
                    let (path, mode) = file.split_once('=').expect("<path>=<octal mode>");
                    let bits = usize::from_str_radix(mode, 8).expect("octal mode");
                    (path.to_owned(), bits)
                })
                .collect();
            files.sort();
            files
        };
        let deb = fs::read(env_file("DX_PKG_DEB")).expect("read deb");
        assert_eq!(deb_files(&deb), want, "deb contents");

        let apk = fs::read(env_file("DX_PKG_APK")).expect("read apk");
        assert_eq!(tar_modes(&apk), want, "apk contents");

        let rpm = rpm_package(&fs::read(env_file("DX_PKG_RPM")).expect("read rpm"));
        assert_eq!(rpm.files, want, "rpm contents");
        assert_eq!(rpm.build_host, ["localhost"], "rpm build host");
    }

    #[test]
    fn deploy_verify() {
        let mode = env::var("DX_VERIFY_MODE").expect("DX_VERIFY_MODE must select the harness");
        match mode.as_str() {
            "archive" => archive_case(),
            "cloudflare" => cloudflare_case(),
            "demo" => demo_case(),
            "github" => github_case(),
            "helm" => helm_case(),
            "homebrew" => homebrew_case(),
            "linux_package" => linux_package_case(),
            "oci" => oci_case(),
            "pypi" => pypi_case(),
            "pypi_native" => pypi_native_case(),
            "pypi_native_linked" => pypi_native_linked_case(),
            "pypi_native_msvc" => pypi_native_msvc_case(),
            "resources" => resources_case(),
            "rubygems" => rubygems_case(),
            other => panic!("unknown DX_VERIFY_MODE: {other}"),
        }
    }
}
