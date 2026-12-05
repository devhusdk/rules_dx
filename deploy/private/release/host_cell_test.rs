//! The crate.

extern crate alloc;

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeSet;
    use dx_release_tools::cell;
    use dx_testing::{env_file, env_text};
    use std::env;
    use std::fs;
    use std::path::Path;
    use std::path::PathBuf;

    use dx_release_tools::cell::{Cell, parse_matrix};

    fn host_cell() -> (Cell, PathBuf) {
        let matrix = fs::read_to_string(env_file("DX_RELEASE_MATRIX")).expect("release matrix");
        let cells = parse_matrix(&matrix).expect("release-matrix/v1");
        let hosts: BTreeSet<String> = env_text("DX_HOST_CELLS")
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        let released: BTreeSet<String> = cells
            .iter()
            .map(|cell| format!("{}_{}", cell.os, cell.arch))
            .collect();
        assert_eq!(released, hosts, "{cells:?}");
        assert_eq!(cells.len(), hosts.len(), "{cells:?}");
        let archive = env_file("DX_HOST_CELL");
        let base = archive
            .file_name()
            .and_then(|name| name.to_str())
            .expect("archive name")
            .to_owned();
        let cell = cells
            .into_iter()
            .find(|cell| cell.archive_name() == base)
            .unwrap_or_else(|| panic!("{base} names no release cell"));
        (cell, archive)
    }

    #[test]
    fn host_cell_ships_exactly_its_members() {
        let (cell, archive) = host_cell();
        let listing = dx_deploy_tools::archive_listing(&archive).expect("archive listing");
        let have: BTreeSet<String> = listing.iter().map(|(name, _, _)| name.clone()).collect();
        let mut want: BTreeSet<String> = ["LICENSE", "NOTICE", "IDENTITY.txt"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        let _unused1 = want.insert(cell.exe.clone());
        want.extend(cell.runtime.iter().cloned());
        want.extend(cell.notices.iter().map(|n| format!("notices/{n}")));
        assert_eq!(have, want);
        for (name, mode, _) in &listing {
            let expected = if *name == cell.exe { 0o755 } else { 0o644 };
            assert_eq!(*mode, expected, "{name}");
        }
    }

    #[test]
    fn windows_host_cell_ships_its_symbols_zip() {
        let Ok(rel) = env::var("DX_HOST_SYMBOLS") else {
            return;
        };
        let (cell, _) = host_cell();
        let symbols = dx_testing::resolve_runfiles(&rel);
        assert_eq!(
            symbols.file_name().and_then(|name| name.to_str()),
            Some(format!("{}-pdb.zip", cell.name).as_str())
        );
        let listing = dx_deploy_tools::archive_listing(&symbols).expect("symbols listing");
        let names: Vec<&str> = listing.iter().map(|(name, _, _)| name.as_str()).collect();
        assert_eq!(names, ["dx_upstream.pdb"]);
    }

    #[test]
    fn host_cell_notice_lists_shipped_crates_only() {
        let (_, archive) = host_cell();
        let notice = dx_deploy_tools::archive_read_member(&archive, "NOTICE").expect("NOTICE");
        let notice = String::from_utf8(notice).expect("UTF-8 NOTICE");
        assert!(notice.contains("\n=== serde "), "serde is shipped");
        assert!(
            !notice.contains("\n=== serde_derive "),
            "proc macros are not shipped"
        );
    }

    #[test]
    fn consumer_template_ships_every_staged_file() {
        let template = env_file("DX_CONSUMER_TEMPLATE");
        let template = template.parent().expect("template dir");
        for (source, _) in cell::CONSUMER_FILES {
            assert!(template.join(source).is_file(), "{source}");
        }
        for forbidden in ["BUILD", "BUILD.bazel", "MODULE.bazel"] {
            assert!(!template.join(forbidden).exists(), "{forbidden}");
        }
    }

    #[test]
    fn consumer_template_matches_the_gazelle_fixture() {
        let template = env_file("DX_CONSUMER_TEMPLATE");
        let template = template.parent().expect("template dir");
        let read = |path: &Path| fs::read(path).expect("read");
        for (source, dest) in cell::CONSUMER_FILES {
            let staged = read(&template.join(source));
            let fixtures: &[(&str, &str)] = match dest {
                "BUILD.bazel" => &[
                    ("DX_CONSUMER_FIXTURE_BUILD_IN", "BUILD.in"),
                    ("DX_CONSUMER_FIXTURE_BUILD_OUT", "BUILD.out"),
                ],
                "src/lib.rs" => &[("DX_CONSUMER_FIXTURE_LIB", "src/lib.rs")],
                other => panic!("no fixture for staged file {other}"),
            };
            for (env, name) in fixtures {
                assert_eq!(staged, read(&env_file(env)), "{name}");
            }
        }
    }
}
