use crate::Os;
use core::fmt::Write as _;
use std::path::Path;

pub const PATH_TOOLS_DIR: &str = "dx-path-tools";

fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

fn unix_wrapper(binary: &str, args: &[String], env: &[(String, String)]) -> String {
    let mut out = String::from("#!/bin/sh\n");
    for (key, value) in env {
        writeln!(out, "{key}={}\nexport {key}", quote(value)).unwrap_or_default();
    }
    out.push_str("unset PATH\n");
    write!(out, "exec {}", quote(binary)).unwrap_or_default();
    for arg in args {
        write!(out, " {}", quote(arg)).unwrap_or_default();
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
    for (key, value) in env {
        if bad(key) || bad(value) {
            return Err(format!("unsafe character in {key} value"));
        }
        writeln!(out, "set \"{key}={value}\"\r").unwrap_or_default();
    }
    if bad(binary) {
        return Err("unsafe character in launcher path".to_owned());
    }
    out.push_str("set \"PATH=\"\r\n");
    write!(out, "\"{binary}\"").unwrap_or_default();
    for arg in args {
        if bad(arg) || arg.is_empty() || arg.contains([' ', '\t']) {
            return Err(format!("unsafe wrapper argument {arg:?}"));
        }
        write!(out, " {arg}").unwrap_or_default();
    }
    out.push_str(" %*\r\n");
    Ok(out)
}

fn path_wrapper(
    os: Os,
    name: &str,
    binary: &str,
    args: &[String],
    env: &[(String, String)],
) -> Result<(String, String), String> {
    if os.is_windows() {
        Ok((format!("{name}.cmd"), windows_wrapper(binary, args, env)?))
    } else {
        Ok((name.to_owned(), unix_wrapper(binary, args, env)))
    }
}

#[inline]
pub fn write_path_wrapper(
    dir: &Path,
    name: &str,
    binary: &str,
    args: &[String],
    env: &[(String, String)],
) -> Result<(), String> {
    let (file, body) = path_wrapper(Os::HOST, name, binary, args, env)?;
    crate::spawn::write_executable(&dir.join(file), body.as_bytes()).map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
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
    fn the_wrapper_file_and_body_follow_the_os() {
        let env = [("K".to_owned(), "v".to_owned())];
        for os in [super::Os::Linux, super::Os::Macos, super::Os::Windows] {
            let (file, body) = super::path_wrapper(os, "tool", "/b/t", &[], &env).expect("wrapper");
            if os.is_windows() {
                assert_eq!(file, "tool.cmd", "{os:?}");
                assert_eq!(
                    body,
                    super::windows_wrapper("/b/t", &[], &env).expect("cmd")
                );
            } else {
                assert_eq!(file, "tool", "{os:?}");
                assert_eq!(body, super::unix_wrapper("/b/t", &[], &env));
            }
        }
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
        let body = super::unix_wrapper(
            "/w/dx",
            &["quality_parse".to_owned(), "a b".to_owned()],
            &[],
        );
        assert_eq!(
            body.strip_prefix("#!/bin/sh\n"),
            Some("unset PATH\nexec '/w/dx' 'quality_parse' 'a b' \"$@\"\n")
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
        let body = super::windows_wrapper("C:\\dx.exe", &["quality_parse".to_owned()], &[])
            .expect("wrapper");
        assert_eq!(
            body,
            "@echo off\r\nset \"PATH=\"\r\n\"C:\\dx.exe\" quality_parse %*\r\n"
        );
        for bad in ["a b", "", "a%b", "a\tb"] {
            assert!(
                super::windows_wrapper("C:\\dx.exe", &[bad.to_owned()], &[]).is_err(),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn write_path_wrapper_writes_the_host_file_and_body() {
        let scratch = dx_test_scratch::tempdir("path_wrapper_host");
        let env = [("K".to_owned(), "v".to_owned())];
        let args = ["quality_parse".to_owned()];
        super::write_path_wrapper(scratch.path(), "tool", "/b/t", &args, &env).expect("wrapper");
        let (file, body) =
            super::path_wrapper(super::Os::HOST, "tool", "/b/t", &args, &env).expect("body");
        assert_eq!(
            fs::read_to_string(scratch.path().join(file)).expect("read"),
            body
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_path_wrapper_runs_the_launcher_with_its_env() {
        let scratch = dx_test_scratch::tempdir("path_wrapper");
        let dir = scratch.path().to_path_buf();
        let launcher = dir.join("fake");
        crate::spawn::write_executable(&launcher, b"#!/bin/sh\necho \"$1:$K\"\n").expect("write");
        let binary = launcher.to_str().expect("utf8");
        let env = [("K".to_owned(), "v".to_owned())];
        super::write_path_wrapper(&dir, "rst2html", binary, &[], &env).expect("wrapper");
        let out = run_stdout(&dir, &[&dir.join("rst2html"), Path::new("arg")], &[]);
        assert_eq!(out, "arg:v\n");
        super::write_path_wrapper(&dir, "diff", binary, &["quality_parse".to_owned()], &env)
            .expect("wrapper");
        let diff_out = run_stdout(&dir, &[&dir.join("diff"), Path::new("arg")], &[]);
        assert_eq!(diff_out, "quality_parse:v\n");
    }

    #[cfg(unix)]
    #[test]
    fn a_path_wrapper_lets_env_shebang_launchers_find_their_interpreter() {
        let scratch = dx_test_scratch::tempdir("path_wrapper_shebang");
        let dir = scratch.path().to_path_buf();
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
        let scratch = dx_test_scratch::tempdir("path_wrapper_race");
        let dir = scratch.path().to_path_buf();
        let failures: Vec<String> = std::thread::scope(|scope| {
            let mut handles = Vec::new();
            for worker in 0..16 {
                let dir = dir.clone();
                handles.push(scope.spawn(move || {
                    let mut failed = Vec::new();
                    for round in 0..40 {
                        let name = format!("tool{worker}_{round}");
                        let wrote =
                            super::write_path_wrapper(&dir, &name, "/usr/bin/true", &[], &[]);
                        let ran = wrote.map_err(std::io::Error::other).and_then(|()| {
                            crate::spawn::run(
                                &[dir.join(&name).into_os_string()],
                                &dir,
                                &[],
                                crate::spawn::TIMEOUT,
                            )
                            .map(|out| (out.exit, out.stderr))
                        });
                        match ran {
                            Ok((Ok(0), _stderr)) => {}
                            Ok((exit, stderr)) => failed.push(format!(
                                "{name}: {exit:?}, stderr {:?}",
                                String::from_utf8_lossy(&stderr)
                            )),
                            Err(err) => failed.push(format!("{name}: {err}")),
                        }
                    }
                    failed
                }));
            }
            handles
                .into_iter()
                .flat_map(|handle| handle.join().expect("worker"))
                .collect()
        });
        assert!(
            failures.is_empty(),
            "{} failures, first: {:?}",
            failures.len(),
            failures.first()
        );
    }
}
