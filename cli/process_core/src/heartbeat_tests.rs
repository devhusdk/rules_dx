use super::while_running;
use core::time::Duration;
use std::thread;

#[test]
fn quick_work_prints_nothing() {
    let mut out = Vec::new();
    let got = while_running("bazel query", Duration::from_secs(60), &mut out, || 7i32);
    assert_eq!(got, 7i32);
    assert!(out.is_empty(), "{}", String::from_utf8_lossy(&out));
}

#[test]
fn slow_work_prints_a_line_each_interval() {
    let mut out = Vec::new();
    while_running("bazel query", Duration::from_millis(20), &mut out, || {
        thread::sleep(Duration::from_millis(110));
    });
    let text = String::from_utf8(out).expect("utf-8");
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines.len() >= 2, "{text}");
    assert!(
        lines
            .iter()
            .all(|line| line.starts_with("dx: bazel query: still running, 0m00s")),
        "{text}"
    );
}
