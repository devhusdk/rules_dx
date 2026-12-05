//! The shim runs the binaries that `tools/dx` and the adopt pins describe.

#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]
#[cfg(test)]
#[path = "support/server.rs"]
mod release_server;

#[cfg(test)]
mod tests {
    use core::fmt::Write as _;
    use std::env;
    use std::fs;
    #[cfg(unix)]
    use std::os::unix::fs::symlink;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output};

    use dx_shim::fetch::{self, ChecksumSource, Request};
    use dx_shim::protocol;

    use super::release_server;

    const VERSION: &str = "1.2.3";

    fn fake_dx() -> Vec<u8> {
        fs::read(env::var("DX_FAKE_BIN").expect("DX_FAKE_BIN")).expect("fake dx")
    }

    fn shim_bin() -> PathBuf {
        let raw = env::var("DX_SHIM_BIN")
            .ok()
            .or_else(|| option_env!("CARGO_BIN_EXE_dx").map(str::to_owned))
            .expect("DX_SHIM_BIN");
        fs::canonicalize(raw).expect("shim binary")
    }

    fn pins_text(fake: &[u8]) -> String {
        let sha = dx_digest::sha256_hex(fake);
        let mut manifest = String::new();
        for asset in [
            "dx-linux-arm64",
            "dx-linux-x86_64",
            "dx-macos-arm64",
            "dx-macos-x86_64",
            "dx-windows-arm64",
            "dx-windows-x86_64",
        ] {
            writeln!(manifest, "{sha}  {asset}").expect("write");
        }
        dx_adopt::LauncherPins::from_sha256sums(&manifest)
            .expect("pins")
            .to_lines(VERSION)
    }

    fn workspace(fake: &[u8]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("workspace");
        fs::create_dir_all(dir.path().join(".dx")).expect("mkdir");
        fs::create_dir_all(dir.path().join("tools")).expect("mkdir");
        fs::write(
            dir.path().join("MODULE.bazel"),
            format!("bazel_dep(name = \"rules_dx\", version = \"{VERSION}\")\n"),
        )
        .expect("module");
        let pins = pins_text(fake);
        if cfg!(windows) {
            fs::write(dir.path().join(".dx/pins"), pins.replace('\n', "\r\n")).expect("pin");
            fs::write(
                dir.path().join("tools/dx.cmd"),
                dx_adopt::render_launcher_cmd(),
            )
            .expect("launcher");
        } else {
            fs::write(dir.path().join(".dx/pins"), pins).expect("pin");
            fs::write(dir.path().join("tools/dx"), dx_adopt::render_launcher_sh())
                .expect("launcher");
        }
        dir
    }

    fn system_path() -> String {
        let root = env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
        format!("{root}\\System32")
    }

    fn tools_dx(workspace: &Path, env: &[(&str, &Path)]) -> Output {
        let mut command = if cfg!(windows) {
            let mut command = Command::new(workspace.join("tools/dx.cmd"));
            let _configured = command
                .arg("hello")
                .env("PATH", system_path())
                .env("USERPROFILE", "C:\\nonexistent-home");
            command
        } else {
            let mut command = Command::new("/bin/sh");
            let applets = dx_testing::env_files("DX_COREUTILS");
            let applet_dir = applets
                .first()
                .and_then(|applet| applet.parent())
                .expect("applet directory");
            let _configured = command
                .arg(workspace.join("tools/dx"))
                .arg("hello")
                .env("PATH", applet_dir);
            command
        };
        let _scrubbed = command
            .env_remove("DX_CACHE_DIR")
            .env_remove("XDG_CACHE_HOME")
            .env("HOME", "/nonexistent-home");
        for &(name, value) in env {
            let _set = command.env(name, value);
        }
        command.output().expect("run tools/dx")
    }

    #[test]
    fn tools_dx_runs_a_binary_the_shim_downloaded() {
        let server = release_server::Server::start();
        let (asset, file) = release_server::host_asset();
        let fake = fake_dx();
        server.release(VERSION, &asset, &fake, &fake);
        let cache = tempfile::tempdir().expect("cache");
        let dest = protocol::bin_dir(cache.path(), VERSION).join(file);
        let _installed = fetch::install(&Request::new(
            VERSION,
            &asset,
            &server.url(VERSION, &asset),
            &dest,
            &ChecksumSource::Sidecar,
        ))
        .expect("shim installs");
        let ws = workspace(&fake);
        let output = tools_dx(ws.path(), &[("DX_CACHE_DIR", cache.path())]);
        assert!(
            String::from_utf8_lossy(&output.stdout).ends_with("arg=[hello]\n"),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let xdg = tempfile::tempdir().expect("xdg");
        let xdg_dest = protocol::bin_dir(&xdg.path().join("dx"), VERSION);
        fs::create_dir_all(&xdg_dest).expect("mkdir");
        let _copied =
            fs::copy(&dest, xdg_dest.join(dest.file_name().expect("name"))).expect("copy");
        let xdg_output = tools_dx(ws.path(), &[("XDG_CACHE_HOME", xdg.path())]);
        assert!(String::from_utf8_lossy(&xdg_output.stdout).ends_with("arg=[hello]\n"));
    }

    #[test]
    fn shim_runs_a_binary_in_the_tools_dx_layout() {
        let home = tempfile::tempdir().expect("home");
        let (_, file) = release_server::host_asset();
        let fake = fake_dx();
        let dir = home.path().join(".cache/dx/bin").join(VERSION);
        fs::create_dir_all(&dir).expect("mkdir");
        let bin = dir.join(file);
        #[cfg(unix)]
        symlink(
            fs::canonicalize(env::var("DX_FAKE_BIN").expect("DX_FAKE_BIN")).expect("fake"),
            &bin,
        )
        .expect("seed");
        #[cfg(not(unix))]
        fs::write(&bin, &fake).expect("seed");
        let ws = workspace(&fake);
        let mut command = Command::new(shim_bin());
        let _configured = command
            .arg("hello")
            .current_dir(ws.path())
            .env_clear()
            .env("HOME", home.path())
            .env("DX_RELEASE_BASE_URL", release_server::dead_base());
        if cfg!(windows) {
            let _profile = command.env("USERPROFILE", home.path());
            if let Some(root) = env::var_os("SystemRoot") {
                let _root = command.env("SystemRoot", root);
            }
        }
        let output = command.output().expect("run shim");
        assert!(
            String::from_utf8_lossy(&output.stdout).ends_with("arg=[hello]\n"),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn shim_reads_the_pins_adopt_writes() {
        let (asset, _) = release_server::host_asset();
        let fake = fake_dx();
        let text = pins_text(&fake);
        assert_eq!(
            protocol::pinned_hash(&text, VERSION, &asset),
            Some(dx_digest::sha256_hex(&fake))
        );
        let crlf = text.replace('\n', "\r\n");
        assert_eq!(
            protocol::pinned_hash(&crlf, VERSION, &asset),
            Some(dx_digest::sha256_hex(&fake))
        );
    }
}
