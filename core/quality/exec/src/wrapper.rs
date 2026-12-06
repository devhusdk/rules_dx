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
            .any(|ch| matches!(ch, '%' | '"' | '^' | '!' | '\n' | '\r'))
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
        crate::spawn::write_executable(&dir.join(format!("{name}.cmd")), body.as_bytes())
            .map_err(|err| err.to_string())
    } else {
        crate::spawn::write_executable(&dir.join(name), unix_wrapper(binary, args, env).as_bytes())
            .map_err(|err| err.to_string())
    }
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    use std::fs;
    #[cfg(unix)]
    use std::path::Path;

    #[cfg(unix)]
    fn run_stdout(dir: &Path, argv: &[&Path], env: &[(&str, &Path)]) -> String {
        let argv: Vec<_> = argv
            .iter()
            .map(|part| part.as_os_str().to_owned())
            .collect();
        let env: Vec<_> = env
            .iter()
            .map(|&(key, value)| (key.into(), value.as_os_str().to_owned()))
            .collect();
        let out = crate::spawn::run(&argv, dir, &env, crate::spawn::TIMEOUT).expect("run");
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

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
        let dir = crate::tests::temp("path_wrapper");
        let launcher = dir.join("fake");
        crate::spawn::write_executable(&launcher, b"#!/bin/sh\necho \"$1:$K\"\n").expect("write");
        let binary = launcher.to_str().expect("utf8");
        let env = [("K".to_owned(), "v".to_owned())];
        super::write_path_wrapper(&dir, "rst2html", binary, &[], &env).expect("wrapper");
        let out = run_stdout(&dir, &[&dir.join("rst2html"), Path::new("arg")], &[]);
        assert_eq!(out, "arg:v\n");
        super::write_path_wrapper(&dir, "diff", binary, &["buf_diff".to_owned()], &env)
            .expect("wrapper");
        let diff_out = run_stdout(&dir, &[&dir.join("diff"), Path::new("arg")], &[]);
        assert_eq!(diff_out, "buf_diff:v\n");
    }

    #[cfg(unix)]
    #[test]
    fn a_path_wrapper_lets_env_shebang_launchers_find_their_interpreter() {
        let dir = crate::tests::temp("path_wrapper_shebang");
        let launcher = dir.join("fake");
        crate::spawn::write_executable(&launcher, b"#!/usr/bin/env sh\necho ok\n").expect("write");
        super::write_path_wrapper(&dir, "tool", launcher.to_str().expect("utf8"), &[], &[])
            .expect("wrapper");
        let body = fs::read_to_string(dir.join("tool")).expect("read");
        assert!(body.contains("unset PATH\n"), "{body}");
        let out = run_stdout(&dir, &[&dir.join("tool")], &[("PATH", &dir)]);
        assert_eq!(out, "ok\n");
    }

    #[cfg(unix)]
    #[test]
    fn concurrent_wrapper_writes_and_spawns_never_hit_a_busy_executable() {
        let dir = crate::tests::temp("path_wrapper_race");
        let failures: Vec<String> = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..16)
                .map(|worker| {
                    let dir = dir.clone();
                    scope.spawn(move || {
                        let mut failed = Vec::new();
                        for round in 0..40 {
                            let name = format!("tool{worker}_{round}");
                            let wrote =
                                super::write_path_wrapper(&dir, &name, "/bin/true", &[], &[]);
                            let ran = wrote.map_err(std::io::Error::other).and_then(|()| {
                                crate::spawn::run(
                                    &[dir.join(&name).into_os_string()],
                                    &dir,
                                    &[],
                                    crate::spawn::TIMEOUT,
                                )
                                .map(|out| out.code)
                            });
                            match ran {
                                Ok(Some(0)) => {}
                                Ok(code) => failed.push(format!("{name}: exit {code:?}")),
                                Err(err) => failed.push(format!("{name}: {err}")),
                            }
                        }
                        failed
                    })
                })
                .collect();
            handles
                .into_iter()
                .flat_map(|handle| handle.join().expect("worker"))
                .collect()
        });
        assert!(failures.is_empty(), "{failures:?}");
    }
}
