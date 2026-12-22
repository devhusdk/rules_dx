use crate::heap::{HeapWatch, full_gc_peak, heap_bytes, histogram, near_limit};
use core::fmt::Write as _;
use core::time::Duration;
use std::fs;
use std::path::{Path, PathBuf};

const TABLE: &str = " num     #instances         #bytes  class name (module)
-------------------------------------------------------
   1:         30000      900000000  [B (java.base@21)
   2:          2000       64000000  com.google.devtools.build.lib.remote.Digest
Total         32000      964000000
";

fn gc_line(total: u64) -> String {
    format!(
        "260101 12:00:00.000:I 42 [PostGCMemoryUseRecorder] Memory use after full GC: {total} total, {total} tenured\n"
    )
}

fn append(path: &Path, text: &str) {
    let mut all = fs::read_to_string(path).unwrap_or_default();
    all.push_str(text);
    fs::write(path, all).expect("append");
}

fn output_base(user_root: &Path) -> PathBuf {
    let base = user_root.join("0123abcd");
    fs::create_dir_all(base.join("server")).expect("server dir");
    fs::write(base.join("java.log"), gc_line(1_000_000_000)).expect("java.log");
    base
}

#[test]
fn heap_sizes_read_like_xmx() {
    assert_eq!(heap_bytes("1g"), Some(1 << 30u32));
    assert_eq!(heap_bytes("2048m"), Some(2048 << 20u32));
    assert_eq!(heap_bytes("4096M"), Some(4096 << 20u32));
    assert_eq!(heap_bytes("512k"), Some(512 << 10u32));
    assert_eq!(heap_bytes("1000"), Some(1000));
    assert_eq!(heap_bytes("2x"), None);
    assert_eq!(heap_bytes("g"), None);
}

#[test]
fn the_peak_is_the_largest_total_after_a_full_gc() {
    let log = format!("{}other line\n{}{}", gc_line(5), gc_line(900), gc_line(70));
    assert_eq!(full_gc_peak(&log), 900);
    assert_eq!(full_gc_peak("no gc here\n"), 0);
}

#[test]
fn three_quarters_of_the_heap_is_near_the_limit() {
    assert!(near_limit(750, 1000));
    assert!(!near_limit(749, 1000));
    assert!(!near_limit(0, 0));
}

#[test]
fn the_histogram_is_the_last_complete_table_cut_to_its_top_rows() {
    let jvm_out = format!("Full thread dump\n\"main\" waiting\n{TABLE}");
    assert_eq!(histogram(&jvm_out).as_deref(), Some(TABLE.trim_end()));
    assert_eq!(histogram("Full thread dump\n"), None);
    let partial = TABLE.lines().take(3).collect::<Vec<_>>().join("\n");
    assert_eq!(histogram(&partial), None);
    let mut long = String::from(" num     #instances         #bytes  class name\n----\n");
    for row in 1..=100 {
        writeln!(long, "{row:4}:  1  1  C{row}").expect("row");
    }
    long.push_str("Total  100  100\n");
    let cut = histogram(&long).expect("table");
    assert_eq!(cut.lines().count(), 63);
    assert!(cut.contains("  60:  1  1  C60"));
    assert!(!cut.contains("  61:  1  1  C61"));
    assert!(cut.ends_with("Total  100  100"));
}

#[test]
fn only_full_gcs_during_the_command_count_and_a_missing_server_is_not_asked() {
    let dir = dx_test_scratch::tempdir("nested-heap-");
    let user_root = dir.path().join("u");
    let base = output_base(&user_root);
    let watch = HeapWatch::new(user_root, "1g").expect("watch");
    assert_eq!(watch.finish(true, Duration::ZERO), Vec::<String>::new());
    append(&base.join("java.log"), &gc_line(100 << 20u32));
    assert_eq!(
        watch.finish(false, Duration::ZERO),
        vec![format!(
            "nested heap: {}: 100 MiB of 1024 MiB in use after the fullest full GC",
            base.display()
        )]
    );
}

#[cfg(unix)]
#[test]
fn a_server_near_its_limit_is_asked_once_for_a_class_histogram() {
    use dx_test_scratch::KillOnDrop;
    use std::io::{BufRead as _, BufReader};
    use std::process::{Command, Stdio};
    let dir = dx_test_scratch::tempdir("nested-heap-");
    let user_root = dir.path().join("u");
    let base = output_base(&user_root);
    let table = dir.path().join("table");
    fs::write(&table, TABLE).expect("table");
    let script =
        "trap 'cat \"$2\" >> \"$1/server/jvm.out\"' QUIT; echo held; while :; do sleep 0.1; done";
    let mut server = KillOnDrop::new(
        Command::new("/bin/sh")
            .args(["-c", script, "sh"])
            .arg(&base)
            .arg(&table)
            .stdout(Stdio::piped())
            .spawn()
            .expect("spawn the stand-in server"),
    );
    let mut ready = String::new();
    let _read = BufReader::new(server.stdout.as_mut().expect("piped"))
        .read_line(&mut ready)
        .expect("ready line");
    assert_eq!(ready, "held\n");
    let pid = server.id();
    fs::write(base.join("server/server.pid.txt"), pid.to_string()).expect("pid");
    fs::write(base.join("server/jvm.out"), "server started\n").expect("jvm.out");
    let watch = HeapWatch::new(user_root, "1000m").expect("watch");
    append(&base.join("java.log"), &gc_line(800 << 20u32));
    let reports = watch.finish(false, dx_test_wait::time_left());
    let again = watch.finish(true, Duration::ZERO);
    server.stop().expect("stop the stand-in server");
    let shown = base.display();
    assert_eq!(
        reports,
        vec![
            format!(
                "nested heap: {shown}: 800 MiB of 1000 MiB stayed in use after a full GC; asked server {pid} for a class histogram"
            ),
            format!(
                "nested heap: {shown}: class histogram of server {pid} ({}):\n{}",
                base.join("server").join("jvm.out").display(),
                TABLE.trim_end()
            ),
            format!("nested heap: {shown}: 800 MiB of 1000 MiB in use after the fullest full GC"),
        ]
    );
    assert_eq!(
        again,
        vec![format!(
            "nested heap: {shown}: 800 MiB of 1000 MiB in use after the fullest full GC"
        )]
    );
}
