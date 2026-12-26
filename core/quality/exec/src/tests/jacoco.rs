use super::{plan, run_plan, running, stage, step, temp};
use crate::execute;
use crate::jacoco::restore_classes;
use crate::schema::SCRATCH;
use dx_testing::fake_tool;
use std::fs;
use std::io::Read as _;
use std::path::MAIN_SEPARATOR;
use zip::ZipArchive;

type Entries<'entry> = &'entry [(&'entry str, &'entry [u8])];

fn packed(entries: Entries<'_>) -> Vec<u8> {
    let mut zip = dx_archive_testing::RawZip::new();
    for (name, data) in entries {
        zip.add_file(name, data).expect("entry");
    }
    zip.finish().expect("finish")
}

fn unpacked(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut zip = ZipArchive::new(std::io::Cursor::new(bytes)).expect("zip");
    (0..zip.len())
        .map(|index| {
            let mut entry = zip.by_index(index).expect("entry");
            let mut data = Vec::new();
            let _size = entry.read_to_end(&mut data).expect("data");
            (entry.name().expect("name").into_owned(), data)
        })
        .collect()
}

#[test]
fn a_jar_that_jacoco_instrumented_gets_its_classes_back() {
    let cases: [(&str, Entries<'_>, Entries<'_>); 3] = [
        (
            "both classes are instrumented",
            &[
                ("META-INF/MANIFEST.MF", b"manifest"),
                ("a/A.class", b"probes"),
                ("a/A.class.uninstrumented", b"written"),
                ("a/B.class.uninstrumented", b"b written"),
                ("a/B.class", b"b probes"),
            ],
            &[
                ("META-INF/MANIFEST.MF", b"manifest"),
                ("a/A.class", b"written"),
                ("a/B.class", b"b written"),
            ],
        ),
        (
            "one class is left as it was",
            &[
                ("a/A.class", b"probes"),
                ("a/A.class.uninstrumented", b"written"),
                ("a/Huge.class", b"huge"),
            ],
            &[("a/A.class", b"written"), ("a/Huge.class", b"huge")],
        ),
        (
            "no class is instrumented",
            &[("a/A.class", b"written")],
            &[("a/A.class", b"written")],
        ),
    ];
    for (name, from, want) in cases {
        let root = temp("jacoco");
        let (jar, staged) = (root.join("in.jar"), root.join("staged.jar"));
        fs::write(&jar, packed(from)).expect("jar");
        let _size = fs::copy(&jar, &staged).expect("staged");
        restore_classes(&jar, &staged).expect(name);
        let want: Vec<_> = want
            .iter()
            .map(|&(entry, data)| (entry.to_owned(), data.to_vec()))
            .collect();
        assert_eq!(
            unpacked(&fs::read(&staged).expect("staged")),
            want,
            "{name}"
        );
    }
}

#[test]
fn a_tool_reads_the_classes_of_a_staged_jar_as_the_compiler_wrote_them() {
    let instrumented = packed(&[
        ("A.class", b"probes"),
        ("A.class.uninstrumented", b"written"),
    ]);
    for (rel, bytes, want) in [
        (
            "lib/a.jar",
            &instrumented,
            packed(&[("A.class", b"written")]),
        ),
        ("lib/a.zip", &instrumented, instrumented.clone()),
    ] {
        let root = temp("jacoco-staged");
        let sep = MAIN_SEPARATOR;
        let source = root.join("source");
        fs::write(&source, bytes).expect("source");
        let report = format!("{SCRATCH}{sep}out{sep}report");
        let mut only = stage(&["a.toml"], None);
        only.tool_files = vec![(rel.to_owned(), source.display().to_string())];
        let mut check = running(vec![
            fake_tool(),
            "copy".to_owned(),
            format!("{SCRATCH}{sep}{}", rel.replace('/', &sep.to_string())),
            report.clone(),
        ]);
        check.make_dirs = vec![format!("{SCRATCH}{sep}out")];
        check.outputs = vec![report.clone()];
        only.checks = vec![step(check)];
        let capture = run_plan(&root, &plan(&root, &[("a.toml", "x")], vec![only]));
        let read: Vec<_> = capture
            .runs
            .iter()
            .filter_map(|run| run.files.get(&report))
            .collect();
        let [staged] = read.as_slice() else {
            panic!("{rel}: one report: {:?}", capture.runs)
        };
        assert_eq!(unpacked(staged), unpacked(&want), "{rel}");
    }
}

#[test]
fn a_tool_jar_that_cannot_be_read_as_a_zip_fails_the_stage() {
    let mut truncated = packed(&[("A.class", b"written")]);
    truncated.truncate(truncated.len() - 1);
    for (name, bytes) in [
        ("no zip", b"no jar".to_vec()),
        ("empty", Vec::new()),
        ("truncated", truncated),
    ] {
        let root = temp("jacoco-unreadable");
        let source = root.join("source");
        fs::write(&source, bytes).expect("source");
        let mut only = stage(&["a.toml"], None);
        only.tool_files = vec![("lib/a.jar".to_owned(), source.display().to_string())];
        let plan = plan(&root, &[("a.toml", "x")], vec![only]);
        let scratch = root.join("scratch");
        fs::create_dir_all(&scratch).expect("scratch parent");
        let err = execute(&plan, &root, &scratch, dx_test_wait::time_left(), None).expect_err(name);
        assert!(
            err.0
                .starts_with("fake: cannot stage tool file \"lib/a.jar\": "),
            "{name}: {}",
            err.0
        );
    }
}
