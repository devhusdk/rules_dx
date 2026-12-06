//! Writes the scripts that put a tool on `PATH` under its own name.

use std::path::Path;

/// The directory under a scratch root that holds the path tool wrappers.
pub const PATH_TOOLS_DIR: &str = "dx-path-tools";

fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

fn unix_wrapper(binary: &str, args: &[String], env: &[(String, String)]) -> String {
    let mut out = String::from("#!/bin/sh\n");
    for &(ref key, ref value) in env {
        out.push_str(&format!("{key}={}\nexport {key}\n", quote(value)));
    }
    out.push_str("unset PATH\n");
    out.push_str(&format!("exec {}", quote(binary)));
    for arg in args {
        out.push_str(&format!(" {}", quote(arg)));
    }
    out.push_str(" \"$@\"\n");
    out
}

fn windows_wrapper(
    binary: &str,
    args: &[String],
    env: &[(String, String)],
) -> Result<String, String> {
    let bad = |text: &str| {
        text.chars()
            .any(|c| matches!(c, '%' | '"' | '^' | '!' | '\n' | '\r'))
    };
    let mut out = String::from("@echo off\r\n");
    for &(ref key, ref value) in env {
        if bad(key) || bad(value) {
            return Err(format!("unsafe character in {key} value"));
        }
        out.push_str(&format!("set \"{key}={value}\"\r\n"));
    }
    if bad(binary) {
        return Err("unsafe character in launcher path".to_owned());
    }
    out.push_str("set \"PATH=\"\r\n");
    out.push_str(&format!("\"{binary}\""));
    for arg in args {
        if bad(arg) || arg.is_empty() || arg.contains([' ', '\t']) {
            return Err(format!("unsafe wrapper argument {arg:?}"));
        }
        out.push_str(&format!(" {arg}"));
    }
    out.push_str(" %*\r\n");
    Ok(out)
}

/// Writes the wrapper that runs the absolute `binary` with `args` first and `env` set, as `name` (`name.cmd` on Windows) in `dir`.
///
/// The wrapper clears `PATH`, so a launcher that needs an interpreter finds none it was not given.
///
/// # Errors
///
/// Returns an error when the wrapper cannot be written, or when a Windows wrapper would need a character `cmd` expands.
#[inline]
pub fn write_path_wrapper(
    dir: &Path,
    name: &str,
    binary: &str,
    args: &[String],
    env: &[(String, String)],
) -> Result<(), String> {
    if cfg!(windows) {
        let body = windows_wrapper(binary, args, env)?;
        std::fs::write(dir.join(format!("{name}.cmd")), body).map_err(|err| err.to_string())
    } else {
        let path = dir.join(name);
        std::fs::write(&path, unix_wrapper(binary, args, env)).map_err(|err| err.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                .map_err(|err| err.to_string())?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    #[test]
    fn unix_shims_export_env_then_exec_the_quoted_launcher() {
        let body = super::unix_wrapper(
            "/w/it's/bin",
            &[],
            &[("RUNFILES_MANIFEST_FILE".to_owned(), "/w/m".to_owned())],
        );
        assert_eq!(
            body.strip_prefix("#!/bin/sh\n"),
            Some(
                "RUNFILES_MANIFEST_FILE='/w/m'\nexport RUNFILES_MANIFEST_FILE\nunset PATH\nexec '/w/it'\\''s/bin' \"$@\"\n"
            )
        );
    }

    #[test]
    fn unix_shims_pass_quoted_leading_args_before_the_callers() {
        let body = super::unix_wrapper("/w/dx", &["buf_diff".to_owned(), "a b".to_owned()], &[]);
        assert_eq!(
            body.strip_prefix("#!/bin/sh\n"),
            Some("unset PATH\nexec '/w/dx' 'buf_diff' 'a b' \"$@\"\n")
        );
    }

    #[test]
    fn windows_shims_use_crlf_and_refuse_cmd_metacharacters() {
        let body =
            super::windows_wrapper("C:\\t\\bin.bat", &[], &[("K".to_owned(), "V".to_owned())])
                .expect("wrapper");
        assert_eq!(
            body,
            "@echo off\r\nset \"K=V\"\r\nset \"PATH=\"\r\n\"C:\\t\\bin.bat\" %*\r\n"
        );
        for bad in ["a%b", "a\"b", "a^b", "a!b", "a\nb"] {
            assert!(super::windows_wrapper(bad, &[], &[]).is_err(), "{bad}");
        }
    }

    #[test]
    fn windows_shims_pass_leading_args_and_refuse_ones_cmd_would_split() {
        let body =
            super::windows_wrapper("C:\\dx.exe", &["buf_diff".to_owned()], &[]).expect("wrapper");
        assert_eq!(
            body,
            "@echo off\r\nset \"PATH=\"\r\n\"C:\\dx.exe\" buf_diff %*\r\n"
        );
        for bad in ["a b", "", "a%b", "a\tb"] {
            assert!(
                super::windows_wrapper("C:\\dx.exe", &[bad.to_owned()], &[]).is_err(),
                "{bad:?}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_path_wrapper_runs_the_launcher_with_its_env() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = crate::tests::temp("path_wrapper");
        let launcher = dir.join("fake");
        fs::write(&launcher, "#!/bin/sh\necho \"$1:$K\"\n").expect("write");
        fs::set_permissions(&launcher, fs::Permissions::from_mode(0o755)).expect("mode");
        let binary = launcher.to_str().expect("utf8");
        let env = [("K".to_owned(), "v".to_owned())];
        super::write_path_wrapper(&dir, "rst2html", binary, &[], &env).expect("wrapper");
        let out = std::process::Command::new(dir.join("rst2html"))
            .arg("arg")
            .output()
            .expect("run");
        assert_eq!(String::from_utf8_lossy(&out.stdout), "arg:v\n");
        super::write_path_wrapper(&dir, "diff", binary, &["buf_diff".to_owned()], &env)
            .expect("wrapper");
        let diff_out = std::process::Command::new(dir.join("diff"))
            .arg("arg")
            .output()
            .expect("run");
        assert_eq!(String::from_utf8_lossy(&diff_out.stdout), "buf_diff:v\n");
    }

    #[cfg(unix)]
    #[test]
    fn a_path_wrapper_lets_env_shebang_launchers_find_their_interpreter() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = crate::tests::temp("path_wrapper_shebang");
        let launcher = dir.join("fake");
        fs::write(&launcher, "#!/usr/bin/env sh\necho ok\n").expect("write");
        fs::set_permissions(&launcher, fs::Permissions::from_mode(0o755)).expect("mode");
        super::write_path_wrapper(&dir, "tool", launcher.to_str().expect("utf8"), &[], &[])
            .expect("wrapper");
        let body = fs::read_to_string(dir.join("tool")).expect("read");
        assert!(body.contains("unset PATH\n"), "{body}");
        let out = std::process::Command::new(dir.join("tool"))
            .env("PATH", &dir)
            .output()
            .expect("run");
        assert_eq!(String::from_utf8_lossy(&out.stdout), "ok\n");
    }
}
