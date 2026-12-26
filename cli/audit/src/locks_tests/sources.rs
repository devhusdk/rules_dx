use crate::locks;
use crate::vuln::{LockedPackage, PackageSource, match_packages};
use dx_error::DxError;
use std::env;
use std::fs;

const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

struct Case {
    added: &'static [(&'static str, &'static str)],
    env: &'static str,
    package: (&'static str, &'static str),
    parse: fn(&str) -> Result<Vec<LockedPackage>, DxError>,
    reason: &'static str,
    revision: Option<&'static str>,
}

const CASES: &[Case] = &[
    Case {
        added: &[(
            "",
            "\n[[package]]\nname = \"forked\"\nversion = \"0.1.0\"\nsource = \"git+https://github.com/o/forked?branch=main#COMMIT\"\n",
        )],
        env: "CARGO_LOCK",
        package: ("forked", "0.1.0"),
        parse: locks::parse_cargo_lock,
        reason: "comes from the Git repository https://github.com/o/forked",
        revision: Some(COMMIT),
    },
    Case {
        added: &[(
            "\"packages\": [\n",
            "        {\n            \"name\": \"o/forked\",\n            \"source\": {\n                \"reference\": \"COMMIT\",\n                \"type\": \"git\",\n                \"url\": \"https:\\/\\/github.com\\/o\\/forked.git\"\n            },\n            \"version\": \"dev-main\"\n        },\n",
        )],
        env: "COMPOSER_LOCK",
        package: ("o/forked", "dev-main"),
        parse: locks::parse_composer_lock,
        reason: "comes from the Git repository https://github.com/o/forked.git",
        revision: Some(COMMIT),
    },
    Case {
        added: &[(
            "\"versions\": {\n",
            "\t\t\"forked\": {\"version\": \"COMMIT\", \"repository\": \"git+https://github.com/o/forked.git\"},\n",
        )],
        env: "DUB_SELECTIONS",
        package: ("forked", COMMIT),
        parse: locks::parse_dub_selections,
        reason: "comes from the Git repository https://github.com/o/forked.git",
        revision: None,
    },
    Case {
        added: &[(
            "",
            "\nGIT\n  remote: https://github.com/o/forked.git\n  revision: COMMIT\n  branch: main\n  specs:\n    forked (0.1.0)\n",
        )],
        env: "GEMFILE_LOCK",
        package: ("forked", "0.1.0"),
        parse: locks::parse_gemfile_lock,
        reason: "comes from the Git repository https://github.com/o/forked.git",
        revision: Some(COMMIT),
    },
    Case {
        added: &[(
            "",
            "\nrequire example.com/forked v0.1.0\n\nreplace example.com/forked => ../../forked\n",
        )],
        env: "GO_MOD",
        package: ("example.com/forked", "v0.1.0"),
        parse: |text| locks::go_locked_packages(text, &[]),
        reason: "comes from the directory ../../forked",
        revision: None,
    },
    Case {
        added: &[(
            "",
            "\n[[deps.Forked]]\ngit-tree-sha1 = \"COMMIT\"\nrepo-rev = \"main\"\nrepo-url = \"https://github.com/o/Forked.jl.git\"\nuuid = \"00000000-0000-0000-0000-000000000001\"\nversion = \"0.1.0\"\n",
        )],
        env: "JULIA_MANIFEST",
        package: ("Forked", "0.1.0"),
        parse: locks::parse_julia_manifest,
        reason: "comes from the Git repository https://github.com/o/Forked.jl.git",
        revision: Some(COMMIT),
    },
    Case {
        added: &[
            ("\ndepends: [\n", "  \"forked\" {= \"0.1.0\"}\n"),
            (
                "",
                "pin-depends: [\"forked.0.1.0\" \"git+https://github.com/o/forked.git#COMMIT\"]\n",
            ),
        ],
        env: "OPAM_LOCKED",
        package: ("forked", "0.1.0"),
        parse: locks::parse_opam_locked,
        reason: "comes from the Git repository https://github.com/o/forked.git",
        revision: Some(COMMIT),
    },
    Case {
        added: &[(
            "\"pins\" : [\n",
            "    {\n      \"identity\" : \"forked\",\n      \"kind\" : \"remoteSourceControl\",\n      \"location\" : \"https://github.com/o/forked.git\",\n      \"state\" : {\n        \"branch\" : \"main\",\n        \"revision\" : \"COMMIT\"\n      }\n    },\n",
        )],
        env: "PACKAGE_RESOLVED",
        package: ("github.com/o/forked", "main"),
        parse: locks::parse_package_resolved,
        reason: "comes from the Git repository https://github.com/o/forked.git",
        revision: Some(COMMIT),
    },
    Case {
        added: &[(
            "",
            "\nGITHUB\n  remote: o/forked\n    src/Forked.fs (COMMIT)\n",
        )],
        env: "PAKET_LOCK",
        package: ("o/forked", ""),
        parse: locks::parse_paket_lock,
        reason: "comes from the Git repository https://github.com/o/forked",
        revision: Some(COMMIT),
    },
    Case {
        added: &[(
            "\npackages:\n",
            "\n  forked@https://codeload.github.com/o/forked/tar.gz/COMMIT:\n    resolution: {tarball: https://codeload.github.com/o/forked/tar.gz/COMMIT}\n    version: 0.1.0\n",
        )],
        env: "PNPM_LOCK",
        package: ("forked", "0.1.0"),
        parse: |text| locks::parse_pnpm_lock(text, &[]),
        reason: "comes from the Git repository https://codeload.github.com/o/forked/tar.gz/COMMIT",
        revision: Some(COMMIT),
    },
    Case {
        added: &[(
            "\npackages:\n",
            "  forked:\n    dependency: \"direct main\"\n    description:\n      path: \".\"\n      ref: main\n      resolved-ref: \"COMMIT\"\n      url: \"https://github.com/o/forked.git\"\n    source: git\n    version: \"0.1.0\"\n",
        )],
        env: "PUBSPEC_LOCK",
        package: ("forked", "0.1.0"),
        parse: locks::parse_pubspec_lock,
        reason: "comes from the Git repository https://github.com/o/forked.git",
        revision: Some(COMMIT),
    },
    Case {
        added: &[(
            "\npackages:\n",
            "- completed:\n    commit: COMMIT\n    git: https://github.com/o/forked.git\n    name: forked\n    version: 0.1.0\n  original:\n    commit: COMMIT\n    git: https://github.com/o/forked.git\n",
        )],
        env: "STACK_LOCK",
        package: ("forked", "0.1.0"),
        parse: locks::parse_stack_lock,
        reason: "comes from the Git repository https://github.com/o/forked.git",
        revision: Some(COMMIT),
    },
    Case {
        added: &[(
            "",
            "\n[[package]]\nname = \"forked\"\nversion = \"0.1.0\"\nsource = { git = \"https://github.com/o/forked.git?rev=main#COMMIT\" }\n",
        )],
        env: "UV_LOCK",
        package: ("forked", "0.1.0"),
        parse: locks::parse_uv_lock,
        reason: "comes from the Git repository https://github.com/o/forked.git",
        revision: Some(COMMIT),
    },
];

fn with_entries(lock: &str, added: &[(&str, &str)]) -> String {
    added.iter().fold(lock.to_owned(), |text, (anchor, entry)| {
        let entry = entry.replace("COMMIT", COMMIT);
        if anchor.is_empty() {
            return format!("{text}{entry}");
        }
        let (before, after) = text.split_once(anchor).expect(anchor);
        format!("{before}{anchor}{entry}{after}")
    })
}

#[test]
fn a_git_or_path_package_in_a_real_lock_is_reported_with_its_source() {
    for case in CASES {
        let name = case.env;
        let lock = fs::read_to_string(env::var(name).expect(name)).expect(name);
        let unassessed = |text: &str| -> Vec<(String, String)> {
            let packages = (case.parse)(text).expect(name);
            let (_, unassessed) = match_packages(&packages, &[]);
            unassessed
                .into_iter()
                .map(|entry| (entry.package, entry.reason.to_string()))
                .collect()
        };
        let before = unassessed(&lock);
        assert!(
            before
                .iter()
                .all(|(_, reason)| reason.starts_with("comes from the directory ")),
            "{name}: {before:?}"
        );
        let text = with_entries(&lock, case.added);
        let mut found = unassessed(&text);
        found.retain(|entry| !before.contains(entry));
        let (package, version) = case.package;
        let reason = case.reason.replace("COMMIT", COMMIT);
        assert_eq!(found, [(package.to_owned(), reason)], "{name}");
        let packages = (case.parse)(&text).expect(name);
        let added = packages
            .iter()
            .find(|entry| entry.name == package)
            .expect(name);
        assert_eq!(added.version, version, "{name}");
        assert_eq!(added.revision.as_deref(), case.revision, "{name}");
        assert_ne!(added.source, PackageSource::Registry, "{name}");
    }
}
