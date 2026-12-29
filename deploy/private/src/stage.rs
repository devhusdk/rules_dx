use crate::Env;
use alloc::fmt;
use core::error::Error;
use core::fmt::Display;
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::fs::OpenOptions;
#[cfg(unix)]
use std::fs::Permissions;
use std::io::{self, Write as _};
use std::path::{self, Component};
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub(crate) struct StageError {
    pub(crate) path: PathBuf,
    source: io::Error,
}

impl Display for StageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "cannot stage {}: {}", self.path.display(), self.source)
    }
}

impl Error for StageError {
    #[inline]
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&self.source)
    }
}

pub(crate) struct PrivateConfigDir {
    path: PathBuf,
}

impl PrivateConfigDir {
    pub(crate) fn create(prefix: &str) -> io::Result<Self> {
        Ok(Self {
            path: tempfile_stage_dir(prefix)?,
        })
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn write(&self, name: &str, content: &str) -> io::Result<PathBuf> {
        write_secure_file(&self.path, name, content)
    }
}

impl Drop for PrivateConfigDir {
    fn drop(&mut self) {
        dx_atomic_fs::discard_dir(&self.path);
    }
}

#[inline]
#[must_use]
pub fn bin_usage(prog: &str, usage: &str) -> i32 {
    drop(writeln!(io::stderr(), "usage: {prog} {usage}"));
    1
}

#[inline]
#[must_use]
pub fn bin_cannot(prog: &str, action: &str, target: &Path, error: impl Display) -> i32 {
    drop(writeln!(
        io::stderr(),
        "{prog}: cannot {action} {}: {error}",
        target.display()
    ));
    1
}

pub(crate) fn copy_verified(src: &Path, dest: &Path) -> io::Result<String> {
    dx_atomic_fs::copy_scratch(src, dest)?;
    let want = dx_digest::sha256_file_hex(src)?;
    let got = dx_digest::sha256_file_hex(dest)?;
    if want != got {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "byte mismatch for {} (expected sha256 {want}, got {got})",
                src.display(),
            ),
        ));
    }
    Ok(want)
}

pub(crate) fn stage_mapped(mapped: &[(PathBuf, String)], staging: &Path) -> Result<(), StageError> {
    for src_row in mapped {
        let (ref src, ref rel) = *src_row;
        drop(
            copy_verified(src, &staging.join(rel)).map_err(|source| StageError {
                path: src.clone(),
                source,
            })?,
        );
    }
    Ok(())
}

#[inline]
pub fn stage_regular_files(stage: &Path, srcs: &[String]) -> io::Result<()> {
    fs::create_dir_all(stage)?;
    for (index, src) in srcs.iter().enumerate() {
        let dest = stage.join(index.to_string());
        match fs::remove_file(&dest) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        let _unused5 = fs::copy(src, dest)?;
    }
    Ok(())
}

#[inline]
pub fn resolve_runfile(env: &Env, rloc: &str) -> io::Result<PathBuf> {
    if rloc.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "empty runfiles rlocation",
        ));
    }
    let resolver = resolver_from(env).map_err(|error| {
        io::Error::new(
            io::ErrorKind::NotFound,
            format!("cannot open runfiles for '{rloc}': {error}"),
        )
    })?;
    match resolver.lookup(rloc) {
        Ok(path) if path.exists() => Ok(path),
        _ => Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("runfile not found for '{rloc}'"),
        )),
    }
}

fn resolver_from(env: &Env) -> io::Result<dx_path_resolve::Resolver> {
    let var = |key: &str| env.var_os(key).map(OsStr::to_os_string);
    dx_path_resolve::Resolver::for_launch(
        [
            var("RUNFILES_MANIFEST_FILE"),
            var("RUNFILES_DIR"),
            var("TEST_SRCDIR"),
        ],
        env::args_os().next().map(PathBuf::from).as_deref(),
        env::current_exe().ok().as_deref(),
    )
}

pub(crate) fn runfiles_variable(env: &Env) -> Option<(&'static str, PathBuf)> {
    let resolver = resolver_from(env).ok()?;
    let (key, source) = resolver.env();
    Some((key, path::absolute(source).ok()?))
}

pub(crate) fn resolve_runfile_anchored(env: &Env, rloc: &str, anchor: &str) -> io::Result<PathBuf> {
    let error = match resolve_runfile(env, rloc) {
        Ok(path) => return Ok(path),
        Err(error) if rloc.is_empty() => return Err(error),
        Err(error) => error,
    };
    let anchored = format!("{}/{anchor}", rloc.trim_end_matches('/'));
    match resolve_runfile(env, &anchored) {
        Ok(path) => match path.parent() {
            Some(parent) if parent.is_dir() => Ok(parent.to_path_buf()),
            _ => Err(error),
        },
        Err(_) => Err(error),
    }
}

#[inline]
#[must_use]
pub fn deploy_outdir(env: &Env, argv: &[String]) -> PathBuf {
    if let Some(first) = argv.get(1) {
        return dx_host_env::caller_dir(|name| env.var_os(name)).join(first);
    }
    env.var("BUILD_WORKSPACE_DIRECTORY").map_or_else(
        || env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
        PathBuf::from,
    )
}

pub(crate) fn write_secure_file(
    directory: &Path,
    name: &str,
    content: &str,
) -> io::Result<PathBuf> {
    let path = directory.join(name);
    let mut options = OpenOptions::new();
    let _unused4 = options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        let _unused3 = options.mode(0o600);
    }
    let mut file = options.open(&path)?;
    file.write_all(content.as_bytes())?;
    Ok(path)
}

#[derive(Clone, Debug)]
pub(crate) struct PackageFile {
    pub(crate) file: PathBuf,
    pub(crate) runfiles_path: PathBuf,
}

impl PackageFile {
    pub(crate) fn at(rloc: &str, file: PathBuf) -> Self {
        Self {
            file,
            runfiles_path: PathBuf::from(rloc),
        }
    }
}

impl From<PathBuf> for PackageFile {
    fn from(file: PathBuf) -> Self {
        let mut parts = file.components();
        let generated = parts.next() == Some(Component::Normal("bazel-out".as_ref()));
        let runfiles_path = if generated {
            parts.skip(2).collect()
        } else {
            file.clone()
        };
        Self {
            file,
            runfiles_path,
        }
    }
}

pub(crate) fn package_relative_paths(
    crate_files: &[PackageFile],
    manifest_name: &str,
    label: &str,
) -> io::Result<Vec<(PathBuf, String)>> {
    let bad = |message: String| io::Error::new(io::ErrorKind::InvalidInput, message);
    if crate_files.is_empty() {
        return Err(bad(format!("{label}: need at least one source file")));
    }
    let mut manifests: Vec<&PathBuf> = crate_files
        .iter()
        .map(|src| &src.runfiles_path)
        .filter(|src| src.file_name().and_then(|name| name.to_str()) == Some(manifest_name))
        .collect();
    manifests.sort_by_key(|src| src.components().count());
    let Some(first) = manifests.first() else {
        return Err(bad(format!(
            "{label}: no {manifest_name} among the source files"
        )));
    };
    if let Some(second) = manifests.get(1)
        && second.components().count() == first.components().count()
    {
        return Err(bad(format!(
            "{label}: ambiguous package root, found '{}' and '{}'",
            first.display(),
            second.display()
        )));
    }
    let root = first.parent().unwrap_or_else(|| Path::new(""));
    let mut mapped: Vec<(PathBuf, String)> = Vec::new();
    for package_file in crate_files {
        let src = &package_file.runfiles_path;
        let rel = src.strip_prefix(root).map_err(|error| {
            bad(format!(
                "{label}: '{}' is outside the package root '{}': {error}",
                src.display(),
                root.display()
            ))
        })?;
        let mut parts: Vec<&str> = Vec::new();
        for component in rel.components() {
            match component {
                Component::Normal(part) => match part.to_str() {
                    Some(part_next) if !part_next.is_empty() => parts.push(part_next),
                    _ => return Err(bad(format!("{label}: non-UTF-8 path '{}'", src.display()))),
                },
                Component::Prefix(_)
                | Component::RootDir
                | Component::CurDir
                | Component::ParentDir => {
                    return Err(bad(format!(
                        "{label}: unsafe package path '{}'",
                        rel.display()
                    )));
                }
            }
        }
        if parts.is_empty() {
            return Err(bad(format!(
                "{label}: empty package path for '{}'",
                src.display()
            )));
        }
        mapped.push((package_file.file.clone(), parts.join("/")));
    }
    mapped.sort_by(|left, right| left.1.cmp(&right.1));
    for pair in mapped.windows(2) {
        let [ref first_next, ref second] = *pair else {
            continue;
        };
        let (left, right) = (&first_next.1, &second.1);
        if left == right {
            return Err(bad(format!("{label}: path collision on '{left}'")));
        }
        if right.starts_with(&format!("{left}/")) {
            return Err(bad(format!(
                "{label}: '{left}' is both a file and a directory"
            )));
        }
    }
    Ok(mapped)
}

#[inline]
pub fn tempfile_stage_dir(prefix: &str) -> io::Result<PathBuf> {
    Ok(private_dir(prefix)?.keep())
}

pub(crate) fn private_dir(prefix: &str) -> io::Result<tempfile::TempDir> {
    let mut builder = tempfile::Builder::new();
    let _unused2 = builder.prefix(prefix);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _unused1 = builder.permissions(Permissions::from_mode(0o700));
    }
    builder.tempdir()
}

pub(crate) fn plain_token_refusal(tool: &str, token: &str, forbidden: &[char]) -> Option<String> {
    (token
        .chars()
        .any(|ch| ch.is_control() || ch.is_whitespace() || forbidden.contains(&ch)))
    .then(|| format!("{tool}: the registry token holds characters a config file cannot carry"))
}

pub(crate) fn which_on_path(env: &Env, tool: &str) -> Option<PathBuf> {
    dx_path_resolve::lookup::find_command_in(
        env.var_os("PATH").unwrap_or_default(),
        tool,
        dx_path::host::Os::host(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run::DeployRun;
    use crate::test_support::*;

    #[test]
    fn private_config_dir_is_owner_only_and_removed_on_drop() {
        let dir = PrivateConfigDir::create("dx-private-test-").unwrap();
        let root = dir.path().to_path_buf();
        let file = dir.write("secret", "x").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(
                fs::metadata(&root).unwrap().permissions().mode() & 0o777,
                0o700
            );
            assert_eq!(
                fs::metadata(&file).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        drop(dir);
        assert!(!root.exists());
        assert!(!file.exists());
    }

    #[test]
    fn bin_shims_share_usage_and_failure_exit() {
        assert_eq!(bin_usage("dx_archiver", "<src> <dst>"), 1i32);
        assert_eq!(
            bin_cannot(
                "dx_archiver",
                "write",
                Path::new("/tmp/out.tar.gz"),
                "read-only filesystem"
            ),
            1i32
        );
    }

    #[test]
    fn stage_helpers_create_and_report_paths() {
        let dir = tempfile_stage_dir("dx-deploy-stage-").expect("stage dir");
        assert!(dir.is_dir());
        assert!(dir.to_string_lossy().contains("dx-deploy-stage-"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = fs::metadata(&dir).expect("stat").permissions().mode();
            assert_eq!(mode & 0o777, 0o700, "stage dir must stay owner-only");
        }
        fs::remove_dir_all(&dir).expect("cleanup");
        let _success = tempfile_stage_dir("dx-deploy-stage-").expect("expected success");
    }

    #[test]
    fn copy_verified_reports_source_digest() {
        let scratch = scratch_dir();
        let src = scratch.path().join("src.bin");
        fs::write(&src, b"payload").expect("write src");
        let dest = scratch.path().join("dest.bin");
        fs::write(&dest, b"stale-bytes").expect("write dest");
        let digest = copy_verified(&src, &dest).expect("copy");
        assert_eq!(digest, dx_digest::sha256_file_hex(&src).expect("hex"));
        assert_eq!(fs::read(&dest).expect("read dest"), b"payload");
    }

    #[test]
    #[cfg(unix)]
    fn stage_regular_files_replaces_symlinks_with_their_bytes() {
        use std::os::unix::fs::symlink;
        let scratch = scratch_dir();
        let real = scratch.path().join("real.conf");
        fs::write(&real, b"key=value").expect("write real");
        let link = scratch.path().join("link.conf");
        symlink(&real, &link).expect("symlink");
        let stage = scratch.path().join("stage");
        let srcs = [real.display().to_string(), link.display().to_string()];
        stage_regular_files(&stage, &srcs).expect("stage");
        for index in ["0", "1"] {
            let staged = stage.join(index);
            let meta = fs::symlink_metadata(&staged).expect("staged metadata");
            assert!(meta.is_file(), "{} is not a regular file", staged.display());
            assert_eq!(fs::read(&staged).expect("read staged"), b"key=value");
        }
        let missing = [scratch.path().join("missing").display().to_string()];
        assert!(stage_regular_files(&stage, &missing).is_err());
    }

    #[test]
    fn stage_regular_files_restages_over_read_only_copies() {
        let scratch = scratch_dir();
        let src = scratch.path().join("src.bin");
        fs::write(&src, b"first").expect("write src");
        set_readonly(&src, true);
        let stage = scratch.path().join("stage");
        let srcs = [src.display().to_string()];
        stage_regular_files(&stage, &srcs).expect("first stage");
        set_readonly(&src, false);
        fs::write(&src, b"second").expect("rewrite src");
        set_readonly(&src, true);
        stage_regular_files(&stage, &srcs).expect("second stage");
        assert_eq!(fs::read(stage.join("0")).expect("read staged"), b"second");
    }

    #[test]
    fn copy_verified_restages_a_read_only_source() {
        let scratch = scratch_dir();
        let src = scratch.path().join("src.bin");
        fs::write(&src, b"payload").expect("write src");
        set_readonly(&src, true);
        let dest = scratch.path().join("dest.bin");
        let first = copy_verified(&src, &dest).expect("first copy");
        let second = copy_verified(&src, &dest).expect("second copy");
        assert_eq!(first, second);
        assert_eq!(fs::read(&dest).expect("read dest"), b"payload");
    }

    #[test]
    fn copy_verified_makes_a_read_only_source_writable() {
        let scratch = scratch_dir();
        let src = scratch.path().join("src.bin");
        fs::write(&src, b"payload").expect("write src");
        set_readonly(&src, true);
        let dest = scratch.path().join("dest.bin");
        let first = copy_verified(&src, &dest).expect("first copy");
        let second = copy_verified(&src, &dest).expect("second copy");
        assert_eq!(first, second);
        assert_eq!(fs::read(&dest).expect("read dest"), b"payload");
        assert!(
            !fs::metadata(&dest)
                .expect("stat dest")
                .permissions()
                .readonly(),
            "staged copy must be writable"
        );
    }

    #[test]
    #[cfg(unix)]
    fn copy_verified_keeps_the_executable_bits_owner_writable() {
        let scratch = scratch_dir();
        let src = scratch.path().join("src.bin");
        fs::write(&src, b"payload").expect("write src");
        set_mode(&src, 0o555);
        let dest = scratch.path().join("dest.bin");
        let first = copy_verified(&src, &dest).expect("first copy");
        let second = copy_verified(&src, &dest).expect("second copy");
        assert_eq!(first, second);
        assert_eq!(mode_bits(&dest), 0o755);
    }

    fn env_of(pairs: &[(&str, &Path)]) -> Env {
        pairs
            .iter()
            .map(|pair| (pair.0, pair.1.as_os_str()))
            .collect()
    }

    #[test]
    fn which_on_path_finds_present_and_missing_tools() {
        let empty = Env::from([("PATH", "")]);
        assert!(which_on_path(&empty, "definitely-not-a-real-tool-xyz").is_none());
        let dir = scratch_dir();
        let tool = dir.path().join("dx_fake_tool");
        fs::write(&tool, b"#!/bin/sh\n").expect("write tool");
        let path = Env::from([("PATH", env::join_paths([dir.path()]).expect("PATH"))]);
        assert_eq!(
            which_on_path(&path, "dx_fake_tool").as_deref(),
            Some(tool.as_path())
        );
        assert!(which_on_path(&path, "dx_missing_tool").is_none());
    }

    #[test]
    fn deploy_outdir_prefers_arg_then_env_then_cwd() {
        let scratch = scratch_dir();
        let cwd = env::current_dir().expect("cwd");
        let explicit = scratch.path().join("explicit");
        let argv = vec!["prog".to_owned(), explicit.to_string_lossy().into_owned()];
        let unset = Env::default();
        assert_eq!(deploy_outdir(&unset, &argv), explicit);
        assert_eq!(deploy_outdir(&unset, &["prog".to_owned()]), cwd);
        let from_env = scratch.path().join("from-env");
        assert_eq!(
            deploy_outdir(
                &env_of(&[("BUILD_WORKSPACE_DIRECTORY", &from_env)]),
                &["prog".to_owned()]
            ),
            from_env
        );
        let relative = vec!["prog".to_owned(), "dist".to_owned()];
        let invocation = scratch.path().join("inv");
        let working = env_of(&[("BUILD_WORKING_DIRECTORY", &invocation)]);
        assert_eq!(deploy_outdir(&working, &relative), invocation.join("dist"));
        assert_eq!(deploy_outdir(&working, &argv), explicit);
        assert_eq!(deploy_outdir(&unset, &relative), cwd.join("dist"));
        let blank = Env::from([("BUILD_WORKING_DIRECTORY", "")]);
        assert_eq!(deploy_outdir(&blank, &relative), cwd.join("dist"));
    }

    #[test]
    fn resolve_runfile_anchored_finds_a_directory_listed_by_its_files() {
        let scratch = scratch_dir();
        let runfiles = scratch.path().join("runfiles");
        let layout = runfiles.join("demo/layout");
        fs::create_dir_all(&layout).expect("layout");
        fs::write(layout.join("index.json"), b"{}").expect("index");
        let manifest = scratch.path().join("manifest.txt");
        fs::write(
            &manifest,
            format!(
                "demo/layout/index.json {}\n",
                layout.join("index.json").display()
            ),
        )
        .expect("write manifest");
        let from_dir = env_of(&[("RUNFILES_DIR", &runfiles)]);
        assert_eq!(
            resolve_runfile_anchored(&from_dir, "demo/layout", "index.json").expect("from dir"),
            layout
        );
        let from_manifest = env_of(&[
            ("RUNFILES_DIR", scratch.path()),
            ("RUNFILES_MANIFEST_FILE", &manifest),
        ]);
        let _failure =
            resolve_runfile(&from_manifest, "demo/layout").expect_err("expected an error");
        assert_eq!(
            resolve_runfile_anchored(&from_manifest, "demo/layout", "index.json")
                .expect("from manifest"),
            layout
        );
        let error = resolve_runfile_anchored(&from_manifest, "demo/missing", "index.json")
            .expect_err("missing");
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        assert_eq!(error.to_string(), "runfile not found for 'demo/missing'");
    }

    #[test]
    fn resolve_runfile_reads_dir_and_manifest() {
        let scratch = scratch_dir();
        let runfiles = scratch.path().join("runfiles");
        fs::create_dir_all(&runfiles).expect("runfiles");
        let payload = runfiles.join("demo/app.bin");
        fs::create_dir_all(payload.parent().expect("parent")).expect("nested");
        fs::write(&payload, b"payload").expect("write payload");
        let manifest = scratch.path().join("manifest.txt");
        fs::write(
            &manifest,
            format!(
                "demo/app.bin {}\nother/missing.bin /nope\nmalformed\n",
                payload.display()
            ),
        )
        .expect("write manifest");
        let from_dir = env_of(&[("RUNFILES_DIR", &runfiles)]);
        assert_eq!(
            resolve_runfile(&from_dir, "demo/app.bin").expect("from dir"),
            payload
        );
        let from_manifest = env_of(&[
            ("RUNFILES_DIR", scratch.path()),
            ("RUNFILES_MANIFEST_FILE", &manifest),
        ]);
        assert_eq!(
            resolve_runfile(&from_manifest, "demo/app.bin").expect("from manifest"),
            payload
        );
        let unset = Env::default();
        let empty = resolve_runfile(&unset, "").expect_err("empty rloc");
        assert_eq!(empty.kind(), io::ErrorKind::InvalidInput);
        let missing = resolve_runfile(&unset, "demo/absent-xyz").expect_err("missing rloc");
        assert_eq!(missing.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn resolve_runfile_prefers_a_manifest_inside_the_runfiles_dir() {
        let scratch = scratch_dir();
        let runfiles = scratch.path().join("runfiles");
        fs::create_dir_all(&runfiles).expect("runfiles");
        let payload = scratch.path().join("elsewhere.bin");
        fs::write(&payload, b"listed").expect("write payload");
        fs::write(
            runfiles.join("MANIFEST"),
            format!("demo/app.bin {}\n", payload.display()),
        )
        .expect("write manifest");
        let found = resolve_runfile(&env_of(&[("TEST_SRCDIR", &runfiles)]), "demo/app.bin")
            .expect("listed in MANIFEST");
        assert_eq!(found, payload);
        let unreadable = env_of(&[("RUNFILES_MANIFEST_FILE", &scratch.path().join("absent"))]);
        let error = resolve_runfile(&unreadable, "demo/app.bin").expect_err("unreadable");
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        assert!(error.to_string().contains("absent"), "{error}");
    }

    #[test]
    fn resolve_runfile_reads_manifest_values_with_spaces() {
        let scratch = scratch_dir();
        let payload = scratch.path().join("real dir").join("app.bin");
        fs::create_dir_all(payload.parent().expect("parent")).expect("nested");
        fs::write(&payload, b"spaced").expect("write payload");
        let manifest = scratch.path().join("spaced.manifest");
        fs::write(
            &manifest,
            format!("_main/pkg/app.bin {}\n", payload.display()),
        )
        .expect("write manifest");
        let env = env_of(&[("RUNFILES_MANIFEST_FILE", &manifest)]);
        let found = resolve_runfile(&env, "_main/pkg/app.bin").expect("spaced value");
        assert_eq!(fs::read(found).expect("bytes"), b"spaced");
        let error = resolve_runfile(&env, "_main/pkg/absent.bin").expect_err("missing key");
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        assert!(error.to_string().contains("_main/pkg/absent.bin"));
    }

    #[test]
    fn package_root_spans_source_and_generated_files_of_a_manifest() {
        let scratch = scratch_dir();
        let source = dx_testing::write_at(scratch.path(), "workspace/pkg/README.md", "read me");
        let generated =
            dx_testing::write_at(scratch.path(), "bazel-out/bin/pkg/galaxy.yml", "name: demo");
        let manifest = dx_testing::write_at(
            scratch.path(),
            "MANIFEST",
            format!(
                "_main/pkg/README.md {}\n_main/pkg/galaxy.yml {}\n",
                source.display(),
                generated.display()
            ),
        );
        let env = env_of(&[("RUNFILES_MANIFEST_FILE", &manifest)]);
        let run = DeployRun::new(env, "demo", scratch.path().join("out"));
        let files = run
            .package_files(&[
                "_main/pkg/README.md".to_owned(),
                "_main/pkg/galaxy.yml".to_owned(),
            ])
            .expect("both files resolve");
        assert_eq!(
            package_relative_paths(&files, "galaxy.yml", "demo").expect("one package root"),
            [
                (source, "README.md".to_owned()),
                (generated, "galaxy.yml".to_owned()),
            ]
        );
    }

    #[test]
    fn resolve_runfile_reads_escaped_manifest_entries() {
        let scratch = scratch_dir();
        let spaced = scratch.path().join("real dir").join("a b.bin");
        fs::create_dir_all(spaced.parent().expect("parent")).expect("nested");
        fs::write(&spaced, b"spaced").expect("write spaced");
        let slashed = scratch.path().join("slash.bin");
        fs::write(&slashed, b"slashed").expect("write slashed");
        let manifest = scratch.path().join("escaped.manifest");
        fs::write(
            &manifest,
            format!(
                " _main/pkg/a\\sb.bin {}\n _main/pkg/c\\nd {}\n",
                spaced.display().to_string().replace('\\', "\\b"),
                slashed.display().to_string().replace('\\', "\\b")
            ),
        )
        .expect("write manifest");
        let env = env_of(&[("RUNFILES_MANIFEST_FILE", &manifest)]);
        let found = resolve_runfile(&env, "_main/pkg/a b.bin").expect("escaped space");
        assert_eq!(fs::read(found).expect("bytes"), b"spaced");
        let found_checked = resolve_runfile(&env, "_main/pkg/c\nd").expect("escaped newline");
        assert_eq!(fs::read(found_checked).expect("bytes"), b"slashed");
        let error = resolve_runfile(&env, "_main/pkg/a\\sb.bin").expect_err("raw escape");
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn resolve_runfile_maps_a_repository_name_through_the_manifest() {
        let scratch = scratch_dir();
        let payload = scratch.path().join("dep.bin");
        fs::write(&payload, b"external").expect("write payload");
        let mapping = scratch.path().join("repo_mapping");
        fs::write(&mapping, ",dep,dep+1.0.0+\n").expect("write mapping");
        let manifest = scratch.path().join("mapped.manifest");
        fs::write(
            &manifest,
            format!(
                "_repo_mapping {}\ndep+1.0.0+/pkg/app.bin {}\n",
                mapping.display(),
                payload.display()
            ),
        )
        .expect("write manifest");
        let env = env_of(&[("RUNFILES_MANIFEST_FILE", &manifest)]);
        let found = resolve_runfile(&env, "dep/pkg/app.bin").expect("mapped name");
        assert_eq!(fs::read(found).expect("bytes"), b"external");
        let error = resolve_runfile(&env, "other/pkg/app.bin").expect_err("unmapped name");
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn secure_file_is_owner_only_and_refuses_existing() {
        let scratch = scratch_dir();
        let path = write_secure_file(scratch.path(), "secret", "one").expect("secure");
        assert_eq!(fs::read_to_string(&path).expect("read"), "one");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = fs::metadata(&path).expect("stat").permissions().mode();
            assert_eq!(mode & 0o777, 0o600, "secret must stay owner-only");
        }
        let error = write_secure_file(scratch.path(), "secret", "two").expect_err("existing");
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read_to_string(&path).expect("read"), "one");
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let target = scratch.path().join("target");
            fs::write(&target, "keep").expect("write target");
            symlink(&target, scratch.path().join("link")).expect("symlink");
            let _failure =
                write_secure_file(scratch.path(), "link", "leak").expect_err("expected an error");
            assert_eq!(fs::read_to_string(&target).expect("read target"), "keep");
        }
    }
}
