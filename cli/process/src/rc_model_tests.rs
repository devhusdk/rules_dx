use super::*;

use std::collections::HashMap;

const WS: &str = "/ws";

fn model(files: &[(&str, &str)]) -> RcModel {
    let files: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(path, text)| (*path, text.as_bytes()))
        .collect();
    model_of_bytes(&files)
}

fn model_of_bytes(files: &[(&str, &[u8])]) -> RcModel {
    let files: HashMap<PathBuf, Vec<u8>> = files
        .iter()
        .map(|(path, bytes)| (Path::new(WS).join(path), bytes.to_vec()))
        .collect();
    let read_bytes = |path: &Path| {
        files
            .get(path)
            .cloned()
            .ok_or_else(|| io::Error::from(ErrorKind::NotFound))
    };
    let read_file = |path: &Path| {
        files
            .get(path)
            .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
    };
    workspace_model(
        &|_| None,
        Path::new(WS),
        &read_bytes,
        &read_file,
        &[],
        Scope::new(&[], &|_, _| false),
    )
}

#[test]
fn only_a_change_bazel_or_dx_reads_differently_changes_the_model() {
    let base: &[(&str, &str)] = &[
        (
            ".bazelrc",
            "try-import %workspace%/.dx/bazelrc\n# tuned\nbuild --a\ntest --t\ncommon --c\n",
        ),
        (".dx/bazelrc", "build --p\nstartup --s\n"),
    ];
    for (name, head, same) in [
        (
            "comments and blank lines",
            &[
                (
                    ".bazelrc",
                    "try-import %workspace%/.dx/bazelrc\n\n  # retuned\nbuild --a\n\ttest --t\ncommon --c   \n",
                ),
                (".dx/bazelrc", "# preset\nbuild --p\nstartup --s\n"),
            ][..],
            true,
        ),
        (
            "lines of different commands swap",
            &[
                (
                    ".bazelrc",
                    "try-import %workspace%/.dx/bazelrc\ncommon --c\ntest --t\nbuild --a\n",
                ),
                (".dx/bazelrc", "startup --s\nbuild --p\n"),
            ][..],
            true,
        ),
        (
            "a line moves to another file and keeps its place",
            &[
                (
                    ".bazelrc",
                    "try-import %workspace%/.dx/bazelrc\nbuild --a\ncommon --c\n",
                ),
                (".dx/bazelrc", "build --p\nstartup --s\ntest --t\n"),
            ][..],
            true,
        ),
        (
            "two lines of one command swap",
            &[
                (
                    ".bazelrc",
                    "build --a\ntry-import %workspace%/.dx/bazelrc\ntest --t\ncommon --c\n",
                ),
                (".dx/bazelrc", "build --p\nstartup --s\n"),
            ][..],
            false,
        ),
        (
            "common and always lines swap",
            &[
                (
                    ".bazelrc",
                    "try-import %workspace%/.dx/bazelrc\nalways --w\nbuild --a\ntest --t\ncommon --c\n",
                ),
                (".dx/bazelrc", "build --p\nstartup --s\n"),
            ][..],
            false,
        ),
        (
            "a startup line leaves the preset",
            &[
                (
                    ".bazelrc",
                    "try-import %workspace%/.dx/bazelrc\nstartup --s\nbuild --a\ntest --t\ncommon --c\n",
                ),
                (".dx/bazelrc", "build --p\n"),
            ][..],
            false,
        ),
        (
            "a line only a config reads",
            &[
                (
                    ".bazelrc",
                    "try-import %workspace%/.dx/bazelrc\nbuild --a\ntest --t\ncommon --c\nbuild:ci --w\n",
                ),
                (".dx/bazelrc", "build --p\nstartup --s\n"),
            ][..],
            false,
        ),
        (
            "a value",
            &[
                (
                    ".bazelrc",
                    "try-import %workspace%/.dx/bazelrc\nbuild --a=2\ntest --t\ncommon --c\n",
                ),
                (".dx/bazelrc", "build --p\nstartup --s\n"),
            ][..],
            false,
        ),
        (
            "the preset imported twice",
            &[
                (
                    ".bazelrc",
                    "try-import %workspace%/.dx/bazelrc\ntry-import %workspace%/.dx/bazelrc\nbuild --a\ntest --t\ncommon --c\n",
                ),
                (".dx/bazelrc", "build --p\nstartup --s\n"),
            ][..],
            false,
        ),
    ] {
        let (base, head) = (model(base).sections, model(head).sections);
        assert!(base.is_some() && head.is_some(), "{name}");
        assert_eq!(base == head, same, "{name}");
    }
}

#[test]
fn a_scoped_model_leaves_out_only_lines_the_run_cannot_read_or_that_change_no_result() {
    let host = std::env::consts::OS;
    let base = "build --a\n";
    let modelled = |text: &str, options: &[String]| {
        let files = HashMap::from([(Path::new(WS).join(".bazelrc"), text.to_owned())]);
        let read_bytes = |path: &Path| {
            files
                .get(path)
                .map(|found| found.clone().into_bytes())
                .ok_or_else(|| io::Error::from(ErrorKind::NotFound))
        };
        let read_file = |path: &Path| files.get(path).cloned();
        let ignores = |command: &str, token: &str| command == "build" && token == "--quiet";
        workspace_model(
            &|_| None,
            Path::new(WS),
            &read_bytes,
            &read_file,
            &[],
            Scope::new(options, &ignores),
        )
        .sections
    };
    let named = ["--config".to_owned(), "openbsd".to_owned()];
    for (name, added, options, same) in [
        (
            "an ignored flag",
            "build --quiet\n".to_owned(),
            &[][..],
            true,
        ),
        (
            "an ignored flag of another command",
            "test --quiet\n".to_owned(),
            &[],
            false,
        ),
        (
            "an ignored flag beside a read one",
            "build --quiet --b\n".to_owned(),
            &[],
            false,
        ),
        (
            "another OS's config",
            "build:openbsd --b\n".to_owned(),
            &[],
            true,
        ),
        (
            "another OS's config the run names",
            "build:openbsd --b\n".to_owned(),
            &named,
            false,
        ),
        (
            "this OS's config",
            format!("build:{host} --b\n"),
            &[],
            false,
        ),
        (
            "a config that is not an OS",
            "build:ci --b\n".to_owned(),
            &[],
            false,
        ),
    ] {
        let edited = format!("{base}{added}");
        let (before, after) = (modelled(base, options), modelled(&edited, options));
        assert!(before.is_some() && after.is_some(), "{name}");
        assert_eq!(before == after, same, "{name}");
    }
}

#[test]
fn rc_files_bazel_reads_in_a_way_dx_cannot_follow_have_no_model() {
    for (name, files) in [
        (
            "quoted import",
            &[
                (".bazelrc", &b"import \"%workspace%/a.rc\"\n"[..]),
                ("a.rc", b""),
            ][..],
        ),
        (
            "version import",
            &[(
                ".bazelrc",
                &b"try-import-if-bazel-version >=9 %workspace%/a.rc\n"[..],
            )][..],
        ),
        (
            "import loop",
            &[(".bazelrc", &b"import %workspace%/.bazelrc\n"[..])][..],
        ),
        (
            "missing import",
            &[(".bazelrc", &b"import %workspace%/a.rc\n"[..])][..],
        ),
        (
            "absolute import",
            &[(".bazelrc", &b"try-import /etc/a.rc\n"[..])][..],
        ),
        (
            "escaped command",
            &[(".bazelrc", &b"bu\\ild --a\n"[..])][..],
        ),
        ("not utf-8", &[(".bazelrc", &b"build --a\n\xff\n"[..])][..]),
    ] {
        assert_eq!(model_of_bytes(files).sections, None, "{name}");
    }
}

#[test]
fn the_files_are_every_rc_file_bazel_reads() {
    let found = model(&[
        (
            ".bazelrc",
            "try-import %workspace%/.dx/bazelrc\ntry-import %workspace%/user.bazelrc\n",
        ),
        (".dx/bazelrc", "import %workspace%/tools/more.bazelrc\n"),
        ("tools/more.bazelrc", "build --x\n"),
    ]);
    let paths: Vec<&Path> = found.files.iter().map(|(path, _)| path.as_path()).collect();
    assert_eq!(
        paths,
        [".bazelrc", ".dx/bazelrc", "tools/more.bazelrc"].map(|path| Path::new(WS).join(path))
    );
}
