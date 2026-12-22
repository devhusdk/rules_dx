use super::roots::{remember_dirs, remember_roots};
use super::{Server, default_output_roots, rc_output_roots};
use dx_os_sys::fs::link_dir;
use dx_path::host::Os;
use std::fs;
use std::path::PathBuf;

#[test]
fn remember_roots_keeps_custom_roots_until_they_are_gone() {
    let dir = dx_test_scratch::tempdir("dx-worktree-host-");
    let root = dx_path::without_verbatim(&fs::canonicalize(dir.path()).expect("canonical"));
    let file = root.join("roots");
    let default = root.join("default");
    let custom = root.join("custom");
    let user_root = root.join("user");
    let nested = root.join("nested");
    for made in [&default, &custom, &user_root, &nested.join("out")] {
        fs::create_dir_all(made).expect("root");
    }
    let servers = [
        Server::new(1, 0, None, Some(default.join("abc")), None),
        Server::new(2, 0, None, Some(custom.join("base")), None),
        Server::new(
            3,
            0,
            None,
            Some(user_root.join("abc")),
            Some(user_root.clone()),
        ),
        Server::new(4, 0, None, Some(nested.join("out").join("b")), None),
    ];
    let known = [default];
    let found = remember_roots(&file, &known, &servers, Some(&nested));
    assert_eq!(found, [custom.clone(), user_root.clone()]);
    assert_eq!(remember_roots(&file, &known, &[], Some(&nested)), found);
    fs::remove_dir(&custom).expect("gone");
    assert_eq!(
        remember_roots(&file, &known, &[], None),
        std::slice::from_ref(&user_root)
    );
    assert_eq!(
        fs::read_to_string(&file).expect("file"),
        format!("{}\n", user_root.display())
    );
}

#[test]
fn remember_roots_skips_the_parent_of_a_base_that_a_known_root_links_to() {
    let dir = dx_test_scratch::tempdir("dx-worktree-host-");
    let root = dx_path::without_verbatim(&fs::canonicalize(dir.path()).expect("canonical"));
    let known = root.join("known");
    let linked = root.join("linked").join("base");
    let custom = root.join("custom");
    for made in [&known, &linked, &custom] {
        fs::create_dir_all(made).expect("root");
    }
    link_dir(&linked, &known.join("abc")).expect("link");
    let servers = [
        Server::new(1, 0, None, Some(linked), None),
        Server::new(2, 0, None, Some(custom.join("base")), None),
    ];
    assert_eq!(
        remember_roots(&root.join("roots"), &[known], &servers, None),
        [custom]
    );
}

#[test]
fn default_output_roots_follow_the_user_cache_dir() {
    let roots = |pairs: &'static [(&'static str, &'static str)]| {
        default_output_roots(
            &|name| {
                pairs
                    .iter()
                    .find(|&&(key, _)| key == name)
                    .map(|&(_, value)| value.to_owned())
            },
            Os::host(),
        )
    };
    let paths = |items: &[&str]| items.iter().map(PathBuf::from).collect::<Vec<_>>();
    let home_root: &[&str] = if Os::host() == Os::Windows {
        &["/h/_bazel_u"]
    } else {
        &[]
    };
    let with_home = |mut head: Vec<&'static str>| {
        head.extend_from_slice(home_root);
        head.push("/private/var/tmp/_bazel_u");
        paths(&head)
    };
    assert_eq!(
        roots(&[("USER", "u"), ("XDG_CACHE_HOME", "/x"), ("HOME", "/h")]),
        with_home(vec!["/x/bazel/_bazel_u"])
    );
    assert_eq!(
        roots(&[("USER", "u"), ("HOME", "/h")])[0],
        PathBuf::from("/h/.cache/bazel/_bazel_u")
    );
    assert_eq!(
        roots(&[("USER", "u")]),
        paths(&["/private/var/tmp/_bazel_u"])
    );
}

#[test]
fn output_roots_add_the_home_root_only_on_windows() {
    let env = |name: &str| match name {
        "USER" => Some("u".to_owned()),
        "HOME" | "USERPROFILE" => Some("/h".to_owned()),
        _ => None,
    };
    let home = PathBuf::from("/h/_bazel_u");
    assert!(default_output_roots(&env, Os::Windows).contains(&home));
    assert!(!default_output_roots(&env, Os::Linux).contains(&home));
    assert!(!default_output_roots(&env, Os::Macos).contains(&home));
}

fn absolute(path: &str) -> String {
    if Os::host() == Os::Windows {
        format!("C:{path}")
    } else {
        path.to_owned()
    }
}

#[test]
fn rc_output_roots_read_startup_lines_and_imports() {
    let dir = dx_test_scratch::tempdir("dx-worktree-host-");
    let (big, other) = (absolute("/mnt/big/bazel"), absolute("/mnt/other"));
    fs::write(
        dir.path().join(".bazelrc"),
        format!("build --foo\nstartup --output_user_root={big} # c\nimport %workspace%/extra.rc\n"),
    )
    .expect("rc");
    fs::write(
        dir.path().join("extra.rc"),
        format!("startup --output_user_root={other}\n"),
    )
    .expect("extra");
    let mut roots = rc_output_roots(vec![dir.path().join(".bazelrc")], dir.path());
    roots.sort();
    assert_eq!(roots, vec![PathBuf::from(big), PathBuf::from(other)]);
}

#[test]
fn rc_output_roots_join_relative_startup_roots_to_the_workspace() {
    let dir = dx_test_scratch::tempdir("dx-worktree-host-");
    fs::write(
        dir.path().join(".bazelrc"),
        "startup --output_user_root=cache/bazel\nstartup --output_user_root=\"cache/other\"\n",
    )
    .expect("rc");
    let roots = rc_output_roots(vec![dir.path().join(".bazelrc")], dir.path());
    assert_eq!(
        roots,
        vec![
            dir.path().join("cache/bazel"),
            dir.path().join("cache/other")
        ]
    );
}

#[test]
fn rc_output_roots_keep_quoted_paths_with_spaces() {
    let dir = dx_test_scratch::tempdir("dx-worktree-host-");
    let (mine, other) = (absolute("/tmp/my cache"), absolute("/tmp/other cache"));
    fs::write(
        dir.path().join(".bazelrc"),
        format!("startup --output_user_root=\"{mine}\"\nimport \"%workspace%/my rc\"\n"),
    )
    .expect("rc");
    fs::write(
        dir.path().join("my rc"),
        format!("startup --output_user_root \"{other}\" # note\n"),
    )
    .expect("extra");
    let mut roots = rc_output_roots(vec![dir.path().join(".bazelrc")], dir.path());
    roots.sort();
    assert_eq!(roots, vec![PathBuf::from(mine), PathBuf::from(other)]);
}

#[cfg(unix)]
mod unix {
    use crate::host::rc_output_roots;
    use std::fs;
    use std::os::unix::fs::symlink;

    #[test]
    fn rc_output_roots_skip_an_rc_that_links_to_a_device() {
        let dir = dx_test_scratch::tempdir("dx-worktree-host-");
        fs::write(
            dir.path().join(".bazelrc"),
            "import %workspace%/zero.rc\nstartup --output_user_root=cache/bazel\n",
        )
        .expect("rc");
        symlink("/dev/zero", dir.path().join("zero.rc")).expect("zero");
        let roots = rc_output_roots(vec![dir.path().join(".bazelrc")], dir.path());
        assert_eq!(roots, vec![dir.path().join("cache/bazel")]);
    }
}

#[test]
fn remember_dirs_keeps_a_found_directory_until_it_is_gone() {
    let dir = dx_test_scratch::tempdir("dx-worktree-host-");
    let file = dir.path().join("repository-caches");
    let cache = dir.path().join("cache");
    let missing = dir.path().join("missing");
    fs::create_dir_all(&cache).expect("cache");
    let found = [cache.clone(), missing];
    assert_eq!(remember_dirs(&file, &found), std::slice::from_ref(&cache));
    assert_eq!(remember_dirs(&file, &[]), std::slice::from_ref(&cache));
    fs::remove_dir(&cache).expect("gone");
    assert_eq!(remember_dirs(&file, &[]), Vec::<PathBuf>::new());
}

#[test]
fn a_list_that_cannot_be_read_stays_as_it_is() {
    let dir = dx_test_scratch::tempdir("dx-worktree-host-");
    let file = dir.path().join("repository-caches");
    let cache = dir.path().join("cache");
    fs::create_dir_all(&cache).expect("cache");
    let list = b"/mnt/caches/\xff\n";
    fs::write(&file, list).expect("list");
    let found = [cache];
    assert_eq!(remember_dirs(&file, &found), found);
    assert_eq!(fs::read(&file).expect("list"), list);
}
