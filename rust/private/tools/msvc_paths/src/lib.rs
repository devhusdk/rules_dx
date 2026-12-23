#![deny(clippy::indexing_slicing, clippy::string_slice)]
#[cfg(test)]
mod tests {
    use super::*;
    use core::slice;
    use std::path::MAIN_SEPARATOR_STR;

    const ROOT: &str = r"C:\b\out\execroot\_main";

    #[test]
    fn rewrites_backslash_paths() {
        let rewriter = Rewriter::new(ROOT, "");
        assert_eq!(
            rewriter.rewrite(r"/LIBPATH:c:\b\out\execroot\_main\bazel-out\x\ring.out_dir"),
            r"/LIBPATH:bazel-out\x\ring.out_dir"
        );
    }

    #[test]
    fn rewrites_forward_and_mixed_paths() {
        let rewriter = Rewriter::new(ROOT, "");
        assert_eq!(
            rewriter.rewrite("C:/b/out/execroot/_main/bazel-out/x/libdx_cli.rlib"),
            "bazel-out/x/libdx_cli.rlib"
        );
        assert_eq!(
            rewriter.rewrite(r"C:\b\out\execroot\_main\bazel-out/x/cli\rustcPNODW9\symbols.o"),
            r"bazel-out/x/cli\rustcPNODW9\symbols.o"
        );
    }

    #[test]
    fn rewrites_verbatim_paths_with_a_prefix() {
        let rewriter = Rewriter::new(&format!("{ROOT}\\"), "../../");
        assert_eq!(
            rewriter
                .rewrite(r"\\?\C:\b\out\execroot\_main\bazel-out\a.o C:\b\out\execroot\_main\b.o"),
            r"../../bazel-out\a.o ../../b.o"
        );
    }

    #[test]
    fn keeps_siblings_and_relative_paths() {
        let rewriter = Rewriter::new(ROOT, "");
        for text in [
            r"C:\b\out\execroot\_main2\a.o",
            "bazel-out/a.o",
            "C:/b/out/execroot/_main",
        ] {
            assert_eq!(rewriter.rewrite(text), text);
        }
    }

    #[test]
    fn response_files_keep_their_encoding() {
        let scratch = dx_test_scratch::tempdir("rsp");
        let dir = scratch.path();
        let rewriter = Rewriter::new(ROOT, "");
        let text = "\"C:\\b\\out\\execroot\\_main\\bazel-out\\a.rlib\"\r\n\"/OUT:say \\\"hi\\\"\"\r\nkernel32.lib\n";
        let want = "\"bazel-out\\a.rlib\"\r\n\"/OUT:say \\\"hi\\\"\"\r\nkernel32.lib\n";
        for encoding in [Encoding::Utf8, Encoding::Utf8Bom, Encoding::Utf16Le] {
            let path = dir.join(format!("{encoding:?}.rsp"));
            fs::write(&path, encode(text, encoding)).unwrap();
            let mut seen = Vec::new();
            let mut args = vec![format!("@{}", path.display())];
            edit_args(&mut args, |arg| {
                seen.push(arg.to_owned());
                Ok(rewriter.rewrite(arg))
            })
            .unwrap();
            assert_eq!(seen[1], "/OUT:say \"hi\"");
            assert_eq!(
                decode(&fs::read(&path).unwrap()).unwrap(),
                (want.to_owned(), encoding)
            );
        }
    }

    #[test]
    fn rustc_temp_files_move_next_to_the_output() {
        let arg = r"bazel-out/x/bin/cli/cli\rustcPNODW9\symbols.o";
        assert_eq!(split_option(arg), ("", arg));
        assert_eq!(rustc_temp_file(arg), Some("symbols.o"));
        let (option, value) = split_option(r"/DEF:bazel-out\x\rustcAb12Cd\lib.def");
        assert_eq!((option, rustc_temp_file(value)), ("/DEF:", Some("lib.def")));
        assert_eq!(rustc_temp_file("bazel-out/x/rustc_ast/lib.o"), None);
        assert_eq!(
            link_copy_dir("bazel-out/x/bin/cli/cli/dx.exe"),
            "bazel-out/x/bin/cli/cli/_dx_link/dx"
        );
        assert_eq!(link_copy_dir("dx.dll"), "_dx_link/dx");
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_inputs_are_rewritten_by_their_resolved_root() {
        let scratch = dx_test_scratch::tempdir("resolved");
        let real = scratch.path().join("out").join("execroot").join("_main");
        let sandbox = scratch
            .path()
            .join("sandbox")
            .join("execroot")
            .join("_main");
        let file = Path::new("bazel-out").join("bin").join("a.rlib");
        fs::create_dir_all(real.join(file.parent().unwrap())).unwrap();
        fs::write(real.join(&file), "").unwrap();
        fs::create_dir_all(sandbox.join(file.parent().unwrap())).unwrap();
        std::os::unix::fs::symlink(real.join(&file), sandbox.join(&file)).unwrap();
        let mut rewriter = Rewriter::new(&sandbox.to_string_lossy(), "");
        let resolved = fs::canonicalize(&real).unwrap();
        let text = format!("{}/bazel-out/bin/a.rlib", resolved.display());
        assert_eq!(rewriter.rewrite(&text), text);
        let args = vec![
            "/OUT:bazel-out/bin/missing.exe".to_owned(),
            "kernel32.lib".to_owned(),
            "bazel-out/bin/a.rlib".to_owned(),
        ];
        rewriter.learn_resolved_roots(&sandbox, &args);
        assert_eq!(rewriter.rewrite(&text), "bazel-out/bin/a.rlib");
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_to_a_different_tail_teaches_no_root() {
        let scratch = dx_test_scratch::tempdir("retargeted");
        let real = scratch.path().join("out").join("execroot").join("_main");
        let sandbox = scratch.path().join("sandbox");
        fs::create_dir_all(real.join("bazel-out/bin/x/y")).unwrap();
        fs::write(real.join("bazel-out/bin/x/y/a.lib"), "").unwrap();
        fs::create_dir_all(sandbox.join("bazel-out/bin")).unwrap();
        std::os::unix::fs::symlink(
            real.join("bazel-out/bin/x/y/a.lib"),
            sandbox.join("bazel-out/bin/a.lib"),
        )
        .unwrap();
        let mut rewriter = Rewriter::new(&sandbox.to_string_lossy(), "");
        rewriter.learn_resolved_root(&sandbox, "bazel-out/bin/a.lib");
        let resolved = fs::canonicalize(&real).unwrap();
        let text = format!("{}/bazel-out/bin/x/y/a.lib", resolved.display());
        assert_eq!(rewriter.rewrite(&text), text);
    }

    #[test]
    fn canonical_inputs_map_to_the_local_config_dir() {
        let scratch = dx_test_scratch::tempdir("mapped");
        let real = scratch.path().join("out").join("execroot").join("_main");
        let sandbox = scratch.path().join("sandbox").join("_main");
        let bin = Path::new("bazel-out").join("k8-fastbuild").join("bin");
        fs::create_dir_all(real.join(&bin).join("linked")).unwrap();
        fs::write(real.join(&bin).join("linked").join("a.rlib"), "a").unwrap();
        fs::write(real.join(&bin).join("b.rlib"), "b").unwrap();
        fs::create_dir_all(sandbox.join("bazel-out").join("cfg").join("bin")).unwrap();
        fs::create_dir_all(sandbox.join("bazel-out").join("empty")).unwrap();
        dx_os_sys_core::fs::link_dir(
            &real.join(&bin).join("linked"),
            &sandbox
                .join("bazel-out")
                .join("cfg")
                .join("bin")
                .join("linked"),
        )
        .unwrap();
        let resolved = fs::canonicalize(real.join(&bin)).unwrap();
        let a = resolved
            .join("linked")
            .join("a.rlib")
            .to_string_lossy()
            .into_owned();
        let b = resolved.join("b.rlib").to_string_lossy().into_owned();
        let mut rewriter = Rewriter::new(&sandbox.to_string_lossy(), "../");
        rewriter.learn_resolved_roots(&sandbox, &[b.clone(), "/NOLOGO".to_owned()]);
        assert_eq!(rewriter.rewrite(&b), b);
        rewriter.learn_resolved_roots(&sandbox, slice::from_ref(&a));
        assert_eq!(
            rewriter.rewrite(&a).replace('\\', "/"),
            "../bazel-out/cfg/bin/linked/a.rlib"
        );
        assert_eq!(
            rewriter.rewrite(&b).replace('\\', "/"),
            "../bazel-out/cfg/bin/b.rlib"
        );
    }

    #[test]
    fn execroot_is_the_nearest_dir_with_bazel_out() {
        let scratch = dx_test_scratch::tempdir("execroot");
        let dir = scratch.path();
        let cwd = dir.join("external").join("ring");
        fs::create_dir_all(dir.join("bazel-out")).unwrap();
        fs::create_dir_all(&cwd).unwrap();
        assert_eq!(execroot(&cwd).unwrap(), dir);
        assert_eq!(up_prefix(&cwd, dir), "../../");
        assert_eq!(up_prefix(dir, dir), "");
    }

    #[test]
    fn missing_execroot_is_an_error() {
        let root = Path::new(MAIN_SEPARATOR_STR);
        let err = execroot(root).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
        assert!(err.to_string().contains("no bazel-out"), "{err}");
    }
}

use core::error::Error;
use core::time::Duration;
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::{self, Path, PathBuf};
use std::process::{Command, ExitCode, ExitStatus};
use std::thread;
use std::time::Instant;

#[derive(Debug)]
pub struct Rewriter {
    prefix: String,
    roots: Vec<(String, String)>,
}

impl Rewriter {
    #[inline]
    pub fn from_cwd() -> io::Result<Self> {
        let cwd = env::current_dir()?;
        let root = execroot(&cwd)?;
        Ok(Self::new(&root.to_string_lossy(), &up_prefix(&cwd, &root)))
    }

    #[inline]
    pub fn learn_resolved_root(&mut self, cwd: &Path, relative: &str) {
        let Ok(resolved) = fs::canonicalize(cwd.join(relative)) else {
            return;
        };
        if !resolved.ends_with(relative) {
            return;
        }
        let depth = Path::new(relative).components().count();
        let Some(root) = resolved.ancestors().nth(depth) else {
            return;
        };
        let replacement = self.prefix.clone();
        self.learn_root(root, replacement);
    }

    #[inline]
    pub fn learn_mapped_root(&mut self, cwd: &Path, absolute: &str) {
        let path = Path::new(absolute);
        if !path.is_absolute() || self.rewrite(absolute) != absolute {
            return;
        }
        let (Ok(target), Some(parent)) = (fs::canonicalize(path), path.parent()) else {
            return;
        };
        let (Ok(theirs), Ok(ours)) = (execroot(parent), execroot(cwd)) else {
            return;
        };
        let Ok(tail) = path.strip_prefix(theirs.join("bazel-out")) else {
            return;
        };
        let mut parts = tail.components();
        let (Some(config), rest) = (parts.next(), parts.as_path()) else {
            return;
        };
        let Ok(entries) = fs::read_dir(ours.join("bazel-out")) else {
            return;
        };
        let mut configs: Vec<_> = entries
            .filter_map(|entry| Some(entry.ok()?.file_name()))
            .collect();
        configs.sort();
        let Some(local) = configs.into_iter().find(|name| {
            fs::canonicalize(ours.join("bazel-out").join(name).join(rest))
                .is_ok_and(|found| found == target)
        }) else {
            return;
        };
        let replacement = format!("{}bazel-out/{}/", self.prefix, local.to_string_lossy());
        self.learn_root(&theirs.join("bazel-out").join(config), replacement);
    }

    fn learn_root(&mut self, root: &Path, replacement: String) {
        let spelled = root.to_string_lossy();
        let plain = spelled.strip_prefix(r"\\?\").unwrap_or(&spelled);
        let trimmed = plain.trim_end_matches(is_sep_char);
        if !self.roots.iter().any(|(known, _)| known == trimmed) {
            self.roots.push((trimmed.to_owned(), replacement));
        }
    }

    #[inline]
    pub fn learn_resolved_roots(&mut self, cwd: &Path, args: &[String]) {
        for arg in args {
            let (_, value) = split_option(arg);
            if value.starts_with("bazel-out/") || value.starts_with(r"bazel-out\") {
                self.learn_resolved_root(cwd, value);
            }
        }
        for arg in args {
            self.learn_mapped_root(cwd, split_option(arg).1);
        }
    }

    #[inline]
    pub fn new(root: &str, prefix: &str) -> Self {
        let bare = root.strip_prefix(r"\\?\").unwrap_or(root);
        Self {
            prefix: prefix.to_owned(),
            roots: vec![(
                bare.trim_end_matches(is_sep_char).to_owned(),
                prefix.to_owned(),
            )],
        }
    }

    #[must_use]
    #[inline]
    pub fn rewrite(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        'scan: loop {
            for (i, _) in rest.char_indices() {
                let Some((head, tail)) = rest.split_at_checked(i) else {
                    continue;
                };
                if let Some((replacement, after)) = self.strip_root(tail) {
                    out.push_str(head.strip_suffix(r"\\?\").unwrap_or(head));
                    out.push_str(replacement);
                    rest = after;
                    continue 'scan;
                }
            }
            break;
        }
        out.push_str(rest);
        out
    }

    fn strip_root<'this, 'text>(&'this self, text: &'text str) -> Option<(&'this str, &'text str)> {
        self.roots
            .iter()
            .filter_map(|(candidate, replacement)| {
                let root = candidate.as_bytes();
                let bytes = text.as_bytes();
                if root.is_empty() || !is_sep(*bytes.get(root.len())?) {
                    return None;
                }
                let same = root.iter().zip(bytes.get(..root.len())?).all(|(lhs, rhs)| {
                    lhs.eq_ignore_ascii_case(rhs) || (is_sep(*lhs) && is_sep(*rhs))
                });
                if same {
                    Some((
                        replacement.as_str(),
                        text.get(root.len().saturating_add(1)..)?,
                    ))
                } else {
                    None
                }
            })
            .min_by_key(|(_, rest)| rest.len())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Encoding {
    Utf16Le,
    Utf8,
    Utf8Bom,
}

#[inline]
pub fn execroot(cwd: &Path) -> io::Result<PathBuf> {
    cwd.ancestors()
        .find(|dir| dir.join("bazel-out").is_dir())
        .map(Path::to_path_buf)
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("no bazel-out in {} or above", cwd.display()),
            )
        })
}

#[must_use]
#[inline]
pub fn up_prefix(cwd: &Path, root: &Path) -> String {
    let depth = cwd
        .components()
        .count()
        .saturating_sub(root.components().count());
    "../".repeat(depth)
}

const fn is_sep(byte: u8) -> bool {
    byte == b'/' || byte == b'\\'
}

const fn is_sep_char(ch: char) -> bool {
    ch == '/' || ch == '\\'
}

#[inline]
pub fn decode(bytes: &[u8]) -> io::Result<(String, Encoding)> {
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let units: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&[low, high]| u16::from(low) | (u16::from(high) << 8u32))
            .collect();
        let text = String::from_utf16(&units).map_err(invalid)?;
        return Ok((text, Encoding::Utf16Le));
    }
    let (rest, encoding) = bytes
        .strip_prefix(&[0xEF, 0xBB, 0xBF])
        .map_or((bytes, Encoding::Utf8), |rest| (rest, Encoding::Utf8Bom));
    let text = String::from_utf8(rest.to_vec()).map_err(invalid)?;
    Ok((text, encoding))
}

#[must_use]
#[inline]
pub fn encode(text: &str, encoding: Encoding) -> Vec<u8> {
    match encoding {
        Encoding::Utf8 => text.as_bytes().to_vec(),
        Encoding::Utf8Bom => [&[0xEF, 0xBB, 0xBF], text.as_bytes()].concat(),
        Encoding::Utf16Le => [0xFF, 0xFE]
            .into_iter()
            .chain(text.encode_utf16().flat_map(|unit| {
                [unit & 0xFFu16, unit >> 8u32].map(|part| u8::try_from(part).unwrap_or_default())
            }))
            .collect(),
    }
}

fn invalid(err: impl Error + Send + Sync + 'static) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, err)
}

#[inline]
pub fn edit_args<Editor>(args: &mut [String], mut edit: Editor) -> io::Result<()>
where
    Editor: FnMut(&str) -> io::Result<String>,
{
    for arg in args.iter_mut() {
        match arg.strip_prefix('@') {
            Some(path) => edit_response_file(Path::new(path), &mut edit)?,
            None => *arg = edit(arg)?,
        }
    }
    Ok(())
}

fn edit_response_file(
    path: &Path,
    edit: &mut impl FnMut(&str) -> io::Result<String>,
) -> io::Result<()> {
    let (text, encoding) = decode(&fs::read(path)?)?;
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches(['\r', '\n']);
        let ending = line.strip_prefix(body).ok_or_else(|| {
            io::Error::other(format!("{}: line ending split failed", path.display()))
        })?;
        out.push_str(&edit_line(body, edit)?);
        out.push_str(ending);
    }
    if out != text {
        fs::write(path, encode(&out, encoding))?;
    }
    Ok(())
}

fn edit_line(line: &str, edit: &mut impl FnMut(&str) -> io::Result<String>) -> io::Result<String> {
    match line
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
    {
        Some(quoted) => {
            let arg = edit(&quoted.replace("\\\"", "\""))?;
            Ok(format!("\"{}\"", arg.replace('"', "\\\"")))
        }
        None => edit(line),
    }
}

#[must_use]
#[inline]
pub fn split_option(arg: &str) -> (&str, &str) {
    if let Some(rest) = arg.strip_prefix(['/', '-'])
        && let Some((name, _)) = rest.split_once(':')
        && !name.is_empty()
        && name.bytes().all(|byte| byte.is_ascii_alphabetic())
        && let Some(split) = arg.split_at_checked(name.len().saturating_add(2))
    {
        return split;
    }
    ("", arg)
}

#[inline]
pub fn rustc_temp_file(path: &str) -> Option<&str> {
    let mut parts = path.rsplit(is_sep_char);
    let name = parts.next()?;
    let tail = parts.next()?.strip_prefix("rustc")?;
    let random = tail.len() == 6 && tail.bytes().all(|byte| byte.is_ascii_alphanumeric());
    (random && !name.is_empty()).then_some(name)
}

#[inline]
pub fn link_copy_dir(out: &str) -> String {
    let (dir, file) = out
        .rfind(is_sep_char)
        .map_or(("", out), |index| out.split_at(index.saturating_add(1)));
    let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
    format!("{dir}_dx_link/{stem}")
}

#[must_use]
#[inline]
pub fn exit_code(status: ExitStatus) -> ExitCode {
    match status.code() {
        Some(0) => ExitCode::SUCCESS,
        Some(code) => ExitCode::from(u8::try_from(code).unwrap_or(1).max(1)),
        None => ExitCode::FAILURE,
    }
}

#[inline]
pub fn run_bounded(command: &mut Command, limit: Duration) -> io::Result<ExitStatus> {
    let mut child = command.spawn()?;
    let deadline = Instant::now().checked_add(limit);
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        if deadline.is_some_and(|end| Instant::now() >= end) {
            child.kill()?;
            let _killed: ExitStatus = child.wait()?;
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                format!(
                    "{} did not finish within {}s",
                    command.get_program().to_string_lossy(),
                    limit.as_secs()
                ),
            ));
        }
        thread::sleep(Duration::from_millis(20));
    }
}

const LIB_TOOL_LIMIT: Duration = Duration::from_hours(1);

#[must_use]
#[inline]
pub fn run_lib(args: Vec<String>) -> i32 {
    match lib_status(args) {
        Ok(status) => status.code().unwrap_or(1),
        Err(err) => {
            writeln!(io::stderr().lock(), "msvc_lib: {err}").unwrap_or_default();
            1
        }
    }
}

fn lib_status(mut args: Vec<String>) -> io::Result<ExitStatus> {
    let root = execroot(&env::current_dir()?)?;
    let rewriter = Rewriter::new(&root.to_string_lossy(), "");
    let tool = env::var_os("TARGET_AR").ok_or_else(|| io::Error::other("TARGET_AR is not set"))?;
    let ar = path::absolute(Path::new(&tool))?;
    edit_args(&mut args, |arg| Ok(rewriter.rewrite(arg)))?;
    for arg in &mut args {
        if let Some(file) = arg.strip_prefix('@') {
            let absolute = path::absolute(file)?;
            *arg = format!("@{}", rewriter.rewrite(&absolute.to_string_lossy()));
        }
    }
    run_bounded(
        Command::new(ar).args(&args).current_dir(&root),
        LIB_TOOL_LIMIT,
    )
}
