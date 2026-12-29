use super::{plan, run_plan, running, stage, step, temp};
use crate::engine::without_verbatim;
use crate::execute;
use crate::schema::{Capture, EXECROOT, SCRATCH, SCRATCH_JSON};
use alloc::collections::BTreeMap;
use dx_testing::fake_tool;
use std::fs;
use std::path::{MAIN_SEPARATOR, Path, PathBuf};

fn copying(root: &Path, outputs: Vec<String>) -> Capture {
    let sep = MAIN_SEPARATOR;
    let mut only = stage(&["a.toml"], None);
    let mut check = running(vec![
        fake_tool(),
        "copy".to_owned(),
        format!("{SCRATCH}{sep}in{sep}made.txt"),
        format!("{SCRATCH}{sep}out{sep}report.txt"),
    ]);
    check.make_dirs = vec![format!("{SCRATCH}{sep}out")];
    check.make_files = vec![(
        format!("{SCRATCH}{sep}in{sep}made.txt"),
        format!("raw {SCRATCH} json {SCRATCH_JSON}"),
    )];
    check.outputs = outputs;
    only.checks = vec![step(check)];
    run_plan(root, &plan(root, &[("a.toml", "x")], vec![only]))
}

#[test]
fn a_command_captures_the_files_it_wrote_from_the_files_the_plan_made() {
    let root = temp("outputs");
    let sep = MAIN_SEPARATOR;
    let report = format!("{SCRATCH}{sep}out{sep}report.txt");
    let capture = copying(&root, vec![report.clone()]);
    let [ref run] = *capture.runs.as_slice() else {
        panic!("one run: {:?}", capture.runs)
    };
    assert_eq!(run.code, Some(0i32));
    let json = if sep == '\\' { SCRATCH_JSON } else { SCRATCH };
    assert_eq!(
        run.files,
        BTreeMap::from([(report, format!("raw {SCRATCH} json {json}").into_bytes())])
    );
}

#[test]
fn a_command_that_did_not_write_its_report_fails_with_what_it_printed() {
    let sep = MAIN_SEPARATOR;
    let report = format!("{SCRATCH}{sep}report.txt");
    let reporting = |argv: &[&str]| {
        let mut check = running(argv.iter().map(|&arg| arg.to_owned()).collect());
        check.outputs = vec![report.clone()];
        step(check)
    };
    let tool = fake_tool();
    let input = format!("{SCRATCH}{sep}a.toml");
    let writing = reporting(&[&tool, "copy", &input, &report]);
    for (name, checks, printed) in [
        (
            "the only step",
            vec![reporting(&[&tool, "echo", "no space left"])],
            "no space left",
        ),
        (
            "a step after one that wrote the same report",
            vec![writing, reporting(&[&tool, "echo", "stack traceback:"])],
            "stack traceback:",
        ),
    ] {
        let root = temp("missing_report");
        let mut only = stage(&["a.toml"], None);
        only.checks = checks;
        let planned = plan(&root, &[("a.toml", "x")], vec![only]);
        let err = execute(&planned, &root, &root, dx_test_wait::time_left(), None)
            .expect_err("no report");
        assert_eq!(
            err.0,
            format!("fake: check did not write {report}: {printed}"),
            "{name}"
        );
    }
}

#[test]
fn a_command_that_says_why_it_wrote_no_report_leaves_the_error_to_the_parser() {
    let root = temp("explained_report");
    let mut check = running(vec![
        fake_tool(),
        "echo".to_owned(),
        "Run failed with 1 problem".to_owned(),
    ]);
    check.outputs = vec![format!("{SCRATCH}{MAIN_SEPARATOR}report.txt")];
    let mut only = stage(&["a.toml"], None);
    let mut explained = step(check);
    explained.results.phrases = vec!["Run failed with ".to_owned()];
    only.checks = vec![explained];
    let capture = run_plan(&root, &plan(&root, &[("a.toml", "x")], vec![only]));
    let [ref run] = *capture.runs.as_slice() else {
        panic!("one run: {:?}", capture.runs)
    };
    assert!(run.files.is_empty(), "{:?}", run.files);
    assert!(run.stdout.starts_with(b"Run failed with "), "{run:?}");
}

#[test]
fn an_output_that_cannot_be_read_fails_the_check() {
    let root = temp("unreadable_output");
    let mut check = running(vec![fake_tool(), "stat".to_owned()]);
    check.make_dirs = vec!["${scratch}/out".to_owned()];
    check.outputs = vec!["${scratch}/out".to_owned()];
    let mut only = stage(&["a.toml"], None);
    only.checks = vec![step(check)];
    let planned = plan(&root, &[("a.toml", "x")], vec![only]);
    let err = execute(&planned, &root, &root, dx_test_wait::time_left(), None)
        .expect_err("a directory is not an output file");
    assert!(err.0.starts_with("fake: read output "), "{}", err.0);
}

#[test]
fn a_command_without_outputs_captures_no_files() {
    let root = temp("no_outputs");
    let capture = copying(&root, Vec::new());
    assert!(capture.runs[0].files.is_empty(), "{:?}", capture.runs[0]);
}

#[test]
fn every_command_reads_the_read_only_tree_the_plan_copied_into_the_scratch() {
    let root = temp("trees");
    let sep = MAIN_SEPARATOR;
    let source = root.join("layout");
    fs::create_dir_all(source.join("blobs")).expect("source tree");
    let layer = source.join("blobs").join("layer");
    fs::write(&layer, "bytes").expect("source file");
    let mut permissions = fs::metadata(&layer).expect("layer").permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&layer, permissions).expect("read-only layer");
    dx_test_scratch::obey_permissions();
    let report = format!("{SCRATCH}{sep}out{sep}report.txt");
    let mut only = stage(&["a.toml"], None);
    let mut check = running(vec![
        fake_tool(),
        "copy".to_owned(),
        format!("{SCRATCH}{sep}in{sep}blobs{sep}layer"),
        report.clone(),
    ]);
    check.make_dirs = vec![format!("{SCRATCH}{sep}out")];
    check.make_copies = vec![(source.display().to_string(), format!("{SCRATCH}{sep}in"))];
    check.outputs = vec![report.clone()];
    only.checks = vec![step(check.clone()), step(check)];
    let capture = run_plan(&root, &plan(&root, &[("a.toml", "x")], vec![only]));
    dx_tool_sys::fs::make_writable(&layer);
    let files: Vec<_> = capture.runs.iter().map(|run| &run.files).collect();
    let copied = BTreeMap::from([(report, b"bytes".to_vec())]);
    assert_eq!(files, [&copied, &copied]);
}

#[cfg(unix)]
#[test]
fn a_staged_npm_package_finds_the_dependency_beside_its_real_folder() {
    let root = temp("npm_package");
    let store = root.join("store").join("node_modules");
    for (name, text) in [("app", "app"), ("dep", "dependency")] {
        fs::create_dir_all(store.join(name)).expect("package");
        fs::write(store.join(name).join("index.js"), text).expect("package file");
        fs::write(store.join(name).join("package.json"), "{}").expect("manifest");
    }
    let report = format!("{SCRATCH}/out/report.txt");
    let mut only = stage(&["a.ts"], None);
    only.tool_files = vec![(
        "node_modules/app".to_owned(),
        store.join("app").display().to_string(),
    )];
    let mut check = running(vec![
        fake_tool(),
        "copy".to_owned(),
        format!("{SCRATCH}/node_modules/app/../dep/index.js"),
        report.clone(),
    ]);
    check.make_dirs = vec![format!("{SCRATCH}/out")];
    check.outputs = vec![report.clone()];
    only.checks = vec![step(check)];
    let capture = run_plan(&root, &plan(&root, &[("a.ts", "x")], vec![only]));
    assert_eq!(
        capture.runs[0].files,
        BTreeMap::from([(report, b"dependency".to_vec())])
    );
}

#[test]
fn a_staged_npm_package_brings_the_store_that_generated_files_import_by_path() {
    for link in ["node_modules/app", "web/node_modules/@scope/app"] {
        let root = temp("npm_store");
        let modules = root.join("bin").join("node_modules");
        let stored = modules.join(".aspect_rules_js").join("dep@1");
        fs::create_dir_all(&stored).expect("store");
        fs::write(stored.join("index.d.ts"), "dependency").expect("store file");
        let package = link
            .split_once("node_modules/")
            .map(|(_, name)| modules.join(name))
            .expect("package link");
        fs::create_dir_all(&package).expect("package");
        fs::write(package.join("package.json"), "{}").expect("manifest");
        let report = format!("{SCRATCH}/out/report.txt");
        let mut only = stage(&["a.ts"], None);
        only.tool_files = vec![(link.to_owned(), package.display().to_string())];
        let (prefix, _) = link.split_once("node_modules/").expect("package link");
        let mut check = running(vec![
            fake_tool(),
            "copy".to_owned(),
            format!("{SCRATCH}/{prefix}node_modules/.aspect_rules_js/dep@1/index.d.ts"),
            report.clone(),
        ]);
        check.make_dirs = vec![format!("{SCRATCH}/out")];
        check.outputs = vec![report.clone()];
        only.checks = vec![step(check)];
        let capture = run_plan(&root, &plan(&root, &[("a.ts", "x")], vec![only]));
        assert_eq!(
            capture.runs[0].files,
            BTreeMap::from([(report, b"dependency".to_vec())]),
            "{link}"
        );
    }
}

#[cfg(unix)]
#[test]
fn a_staged_folder_in_node_modules_that_is_no_package_finds_the_sources_beside_it() {
    let root = temp("generated_modules");
    let generated = root.join("bin").join("node_modules").join("$app");
    fs::create_dir_all(&generated).expect("generated folder");
    fs::write(generated.join("tsconfig.json"), "{}").expect("generated file");
    let report = format!("{SCRATCH}/out/report.txt");
    let mut only = stage(&["a.ts"], None);
    only.tool_files = vec![(
        "node_modules/$app".to_owned(),
        generated.display().to_string(),
    )];
    let mut check = running(vec![
        fake_tool(),
        "copy".to_owned(),
        format!("{SCRATCH}/node_modules/$app/../../a.ts"),
        report.clone(),
    ]);
    check.make_dirs = vec![format!("{SCRATCH}/out")];
    check.outputs = vec![report.clone()];
    only.checks = vec![step(check)];
    let capture = run_plan(&root, &plan(&root, &[("a.ts", "x")], vec![only]));
    assert_eq!(
        capture.runs[0].files,
        BTreeMap::from([(report, b"x".to_vec())])
    );
}

#[test]
fn a_command_reads_only_the_semanticdb_members_the_plan_extracted_from_a_jar() {
    let root = temp("extracts");
    let sep = MAIN_SEPARATOR;
    let jar = root.join("owned.jar");
    let mut zip = dx_archive_testing::RawZip::new();
    zip.add_file("META-INF/semanticdb/A.scala.semanticdb", b"db")
        .expect("db");
    zip.add_file("A.class", b"class").expect("class");
    fs::write(&jar, zip.finish().expect("finish")).expect("jar");
    let report = format!("{SCRATCH}{sep}out{sep}report");
    let mut only = stage(&["a.toml"], None);
    let mut check = running(vec![
        fake_tool(),
        "copy".to_owned(),
        format!("{SCRATCH}{sep}db{sep}META-INF{sep}semanticdb{sep}A.scala.semanticdb"),
        report.clone(),
    ]);
    check.make_dirs = vec![format!("{SCRATCH}{sep}out")];
    check.make_extracts = vec![(jar.display().to_string(), format!("{SCRATCH}{sep}db"))];
    check.outputs = vec![report.clone()];
    only.checks = vec![step(check.clone()), step(check)];
    let capture = run_plan(&root, &plan(&root, &[("a.toml", "x")], vec![only]));
    let files: Vec<_> = capture.runs.iter().map(|run| &run.files).collect();
    let read = BTreeMap::from([(report, b"db".to_vec())]);
    assert_eq!(files, [&read, &read]);
}

#[test]
fn a_command_reads_the_docker_archive_the_plan_made_from_a_layout() {
    let root = temp("archives");
    let sep = MAIN_SEPARATOR;
    let layout = root.join("layout");
    let blobs = layout.join("blobs").join("sha256");
    fs::create_dir_all(&blobs).expect("blobs");
    let config = "aa".repeat(32);
    let layer = "bb".repeat(32);
    let manifest = "cc".repeat(32);
    fs::write(blobs.join(&config), "{}").expect("config");
    fs::write(blobs.join(&layer), "layer bytes").expect("layer");
    fs::write(
        blobs.join(&manifest),
        format!(
            r#"{{"config":{{"digest":"sha256:{config}"}},"layers":[{{"digest":"sha256:{layer}"}}]}}"#
        ),
    )
    .expect("manifest");
    fs::write(
        layout.join("index.json"),
        format!(r#"{{"manifests":[{{"digest":"sha256:{manifest}"}}]}}"#),
    )
    .expect("index");
    let report = format!("{SCRATCH}{sep}out{sep}report.tar");
    let mut only = stage(&["a.toml"], None);
    let mut check = running(vec![
        fake_tool(),
        "copy".to_owned(),
        format!("{SCRATCH}{sep}in{sep}image.tar"),
        report.clone(),
    ]);
    check.make_dirs = vec![format!("{SCRATCH}{sep}out")];
    check.make_archives = vec![(
        layout.display().to_string(),
        format!("{SCRATCH}{sep}in{sep}image.tar"),
    )];
    check.outputs = vec![report.clone()];
    only.checks = vec![step(check)];
    let capture = run_plan(&root, &plan(&root, &[("a.toml", "x")], vec![only]));
    let tar = capture.runs[0]
        .files
        .get(&report)
        .expect("archive captured");
    let name = |at: usize| {
        let field = &tar[at..at + 100];
        String::from_utf8_lossy(field.split(|&byte| byte == 0).next().unwrap_or(&[])).into_owned()
    };
    assert_eq!(name(0), "manifest.json");
    let listing_size = usize::from_str_radix(
        String::from_utf8_lossy(&tar[124..135]).trim_end_matches('\0'),
        8,
    )
    .expect("octal size");
    let listing = String::from_utf8_lossy(&tar[512..512 + listing_size]).into_owned();
    assert_eq!(
        listing,
        format!(
            r#"[{{"Config":"blobs/sha256/{config}","Layers":["blobs/sha256/{layer}"],"RepoTags":[]}}]"#
        )
    );
    let next = 512 + listing_size.div_ceil(512) * 512;
    assert_eq!(name(next), format!("blobs/sha256/{config}"));
    assert!(tar.len().is_multiple_of(512), "whole blocks");
    assert!(
        tar.ends_with(&[0u8; 1024]),
        "two zero blocks end the archive"
    );
}

fn linked_fake_tool(root: &Path, link_name: &str) -> PathBuf {
    let tool = PathBuf::from(fake_tool());
    let link = root.join(link_name);
    dx_os_sys_core::fs::link_dir(tool.parent().expect("tool dir"), &link).expect("dir link");
    link.join(tool.file_name().expect("tool name"))
}

#[test]
fn a_resolve_program_command_spawns_the_canonical_path() {
    let root = temp("resolve-program");
    let link = linked_fake_tool(&root, "linked-tool");
    let mut only = stage(&["a.toml"], None);
    let mut check = running(vec![
        link.to_str().expect("utf8").to_owned(),
        "argv0".to_owned(),
    ]);
    check.resolve_program = true;
    only.checks = vec![step(check)];
    let capture = run_plan(&root, &plan(&root, &[("a.toml", "x")], vec![only]));
    let [ref run] = *capture.runs.as_slice() else {
        panic!("one run")
    };
    let printed = String::from_utf8_lossy(&run.stdout).trim_end().to_owned();
    let real = without_verbatim(fs::canonicalize(fake_tool()).expect("canonical"));
    assert_eq!(printed, real.to_str().expect("utf8"));
}

#[test]
fn a_resolve_args_entry_is_spawned_as_its_canonical_path() {
    let root = temp("resolve-args");
    let link = linked_fake_tool(&root, "linked-launcher");
    let link_text = link.to_str().expect("utf8").to_owned();
    let mut only = stage(&["a.toml"], None);
    let mut check = running(vec![fake_tool(), "echo".to_owned(), link_text.clone()]);
    check.resolve_args = vec![link_text];
    only.checks = vec![step(check)];
    let capture = run_plan(&root, &plan(&root, &[("a.toml", "x")], vec![only]));
    let [ref run] = *capture.runs.as_slice() else {
        panic!("one run")
    };
    let printed = String::from_utf8_lossy(&run.stdout).trim_end().to_owned();
    let real = without_verbatim(fs::canonicalize(fake_tool()).expect("canonical"));
    assert_eq!(printed, real.to_str().expect("utf8"));
    assert_eq!(
        run.args,
        vec![
            "echo".to_owned(),
            format!(
                "{EXECROOT}{MAIN_SEPARATOR}linked-launcher{MAIN_SEPARATOR}{}",
                link.file_name().expect("tool name").to_string_lossy()
            )
        ]
    );
}
