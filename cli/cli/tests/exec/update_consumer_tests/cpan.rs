use super::harness::consumer_harness;
use super::harness::read_bytes;
use super::harness::run_with;
use super::harness::strings_of;
use crate::test_support::Harness;
use crate::update_live::ScriptRunner;
use std::fs;

const CPAN_DIR: &str = "perl/third_party";

fn cpan_registry() -> &'static dx_families::Hub {
    dx_families::hub("cpan").expect("setup.hubs entry cpan")
}

fn cpan_files() -> [String; 3] {
    let hub = cpan_registry();
    [
        &hub.manifest,
        hub.state.as_ref().expect("cpan state"),
        hub.lock.as_ref().expect("cpan lock"),
    ]
    .map(|name| format!("{CPAN_DIR}/{name}"))
}

fn cpan_module() -> String {
    let hub = cpan_registry();
    let tag = hub.tag.as_ref().expect("cpan tag");
    let lock = hub.lock.as_ref().expect("cpan lock");
    format!(
        "cpan = use_extension(\"{}\", \"{}\")\ncpan.{tag}(name = \"cpan_deps\", lock = \"//{CPAN_DIR}:{lock}\")\n",
        hub.extension,
        hub.extension_name()
    )
}

fn cpan_harness(name: &str) -> Harness {
    let harness = consumer_harness(name, &cpan_module(), true);
    let [manifest, state, lock] = cpan_files();
    harness.write_source(&manifest, "requires 'Text::CSV', '== 2.06';\n");
    harness.write_source(
        &state,
        "# carton snapshot format: version 1.0\nDISTRIBUTIONS\n  Text-CSV-2.06\n    pathname: I/IS/ISHIGAKI/Text-CSV-2.06.tar.gz\n",
    );
    harness.write_source(
        &lock,
        "{\"schema\":1,\"ecosystem\":\"cpan\",\"inputs\":{},\"packages\":[{\"name\":\"Text-CSV\",\"version\":\"2.06\",\"archives\":[{\"urls\":[\"https://cpan.metacpan.org/authors/id/I/IS/ISHIGAKI/Text-CSV-2.06.tar.gz\"],\"sha256\":\"0000000000000000000000000000000000000000000000000000000000000000\",\"strip_prefix\":\"Text-CSV-2.06\"}],\"deps\":[],\"provides\":[\"Text::CSV\"]}]}\n",
    );
    harness
}

fn cpan_bytes(harness: &Harness) -> Vec<Vec<u8>> {
    cpan_files()
        .iter()
        .map(|rel| read_bytes(harness, rel))
        .collect()
}

fn carton_tail(argv: &[String]) -> &[String] {
    let at = argv
        .iter()
        .position(|arg| arg == "@rules_dx//perl/private/tools:carton")
        .expect("carton target");
    &argv[at..]
}

#[test]
fn consumer_cpan_check_installs_the_snapshot_in_deployment_mode() {
    let harness = cpan_harness("cpan-check");
    let before = cpan_bytes(&harness);
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(&["update", "cpan_deps"], &runner, &harness);
    assert_eq!(code, 0i32, "{out}{err}");
    let launches = runner.launches.borrow();
    assert_eq!(launches.len(), 1, "{launches:?}");
    let argv = &launches[0].argv;
    assert!(
        argv.iter()
            .any(|arg| arg.starts_with("--run_under=cd '") && arg.contains(CPAN_DIR)),
        "{argv:?}"
    );
    assert_eq!(
        carton_tail(argv),
        &*strings_of(&[
            "@rules_dx//perl/private/tools:carton",
            "--",
            "install",
            "--deployment"
        ]),
        "{argv:?}"
    );
    assert_eq!(launches[0].env[0].0, "PERL_CARTON_PATH");
    assert_eq!(cpan_bytes(&harness), before);
}

#[test]
fn consumer_cpan_apply_module_runs_carton_then_the_lock_step() {
    let harness = cpan_harness("cpan-apply");
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(
        &["update", "--apply", "cpan_deps:Text::CSV"],
        &runner,
        &harness,
    );
    assert_eq!(code, 0i32, "{out}{err}");
    let launches = runner.launches.borrow();
    assert_eq!(launches.len(), 3, "{launches:?}");
    for (launch, command) in launches
        .iter()
        .zip([["install"].as_slice(), &["update", "Text::CSV"]])
    {
        assert_eq!(
            carton_tail(&launch.argv),
            &*strings_of(&[&["@rules_dx//perl/private/tools:carton", "--"], command].concat())
        );
    }
    assert_eq!(
        launches[2].argv[launches[2].argv.len() - 4..launches[2].argv.len() - 1],
        strings_of(&["@rules_dx//perl/private/tools/lock", "--", "--dir"])[..]
    );
}

#[test]
fn consumer_cpan_refusals_launch_nothing() {
    let harness = cpan_harness("cpan-refuse");
    let before = cpan_bytes(&harness);
    let runner = ScriptRunner::new(&[]);
    let (code, _, err) = run_with(&["update", "--offline", "cpan_deps"], &runner, &harness);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("offline_required"), "{err}");
    let (code_5, _, err_5) = run_with(
        &["update", "--apply", "--offline", "cpan_deps:Text::CSV"],
        &runner,
        &harness,
    );
    assert_eq!(code_5, 1i32, "{err_5}");
    assert!(err_5.contains("offline_required"), "{err_5}");
    let (code_4, _, err_4) = run_with(&["update", "cpan_deps:Text::CSV"], &runner, &harness);
    assert_eq!(code_4, 1i32, "{err_4}");
    assert!(err_4.contains("update_set_unsupported"), "{err_4}");
    assert!(runner.launches.borrow().is_empty());
    assert_eq!(cpan_bytes(&harness), before);
}

#[test]
fn consumer_cpan_apply_writes_a_stale_or_missing_lock() {
    let harness = cpan_harness("cpan-relock");
    let [_, _, lock] = cpan_files();
    let at = harness.workspace.join(&lock);
    let stale = fs::read_to_string(&at)
        .expect("lock")
        .replace("Text-CSV-2.06", "Text-CSV-2.05");
    fs::write(&at, stale).expect("stale lock");
    let runner = ScriptRunner::new(&[]);
    let (check, _, err_check) = run_with(&["update", "cpan_deps"], &runner, &harness);
    assert_eq!(check, 1i32, "{err_check}");
    assert!(
        err_check.contains("`dx update --apply cpan_deps`"),
        "{err_check}"
    );
    let (code, out, err) = run_with(&["update", "--apply", "cpan_deps"], &runner, &harness);
    assert_eq!(code, 0i32, "{out}{err}");
    fs::remove_file(&at).expect("remove lock");
    let (code_2, out_2, err_2) = run_with(&["update", "--apply", "cpan_deps"], &runner, &harness);
    assert_eq!(code_2, 0i32, "{out_2}{err_2}");
    let launches = runner.launches.borrow();
    assert_eq!(launches.len(), 6, "{launches:?}");
    for run in launches.chunks(3) {
        let [install, update, step] = run else {
            panic!("{run:?}");
        };
        assert_eq!(
            carton_tail(&install.argv).last().expect("command"),
            "install"
        );
        assert_eq!(carton_tail(&update.argv).last().expect("command"), "update");
        assert!(
            step.argv
                .iter()
                .any(|arg| arg == "@rules_dx//perl/private/tools/lock"),
            "{step:?}"
        );
    }
}
