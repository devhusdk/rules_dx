use super::*;
use dx_process_core::state_loss::{Event, Kind};

type Losses = fn() -> Vec<Loss>;

const STARTED: &str = "{\"event\":\"command_started\",\"schema\":{\"major\":4,\"minor\":7}}\n";

fn loss(fails: bool) -> Loss {
    Loss {
        command: "bazel build".to_owned(),
        event: Event {
            detail: "the startup options differ, only in old server: none; only in new server: --host_jvm_args=-Dx=1".to_owned(),
            kind: Kind::ServerRestarted,
        },
        fails,
    }
}

fn failing() -> Vec<Loss> {
    vec![loss(true)]
}

fn reported() -> Vec<Loss> {
    vec![loss(false)]
}

fn written(json: bool, losses: Losses, chunks: &[&str]) -> Vec<Value> {
    let mut out = Vec::new();
    let mut writer = StateLossOutput::new(&mut out, json, losses);
    for chunk in chunks {
        writer.write_all(chunk.as_bytes()).expect("write");
    }
    writer.flush().expect("flush");
    String::from_utf8(out)
        .expect("utf8")
        .lines()
        .map(|line| serde_json::from_str(line).expect("json line"))
        .collect()
}

#[test]
fn command_finished_counts_each_state_loss_at_its_severity() {
    let finished = "{\"event\":\"command_finished\",\"exit_code\":0,\"status\":\"ok\",\"diagnostics\":{\"info\":0,\"warning\":0,\"error\":2},\"schema\":{\"major\":4,\"minor\":7}}\n";
    let cases: [(Losses, i64, &str, &str, u64, u64); 2] = [
        (failing, 1, "failed", "error", 3, 0),
        (reported, 0, "ok", "warning", 2, 1),
    ];
    for (losses, exit_code, status, severity, errors, warnings) in cases {
        let (head, tail) = finished.split_at(30);
        let events = written(true, losses, &[STARTED, head, tail]);
        assert_eq!(events.len(), 3, "{status}");
        let finding = events.get(1).expect("finding");
        assert_eq!(finding["event"], "diagnostic");
        assert_eq!(finding["severity"], severity, "{status}");
        assert_eq!(finding["tool"], "bazel");
        assert_eq!(finding["rule"], "bazel_server_restarted");
        assert_eq!(
            finding["message"],
            "`bazel build` restarted the Bazel server and lost its state: the startup options differ, only in old server: none; only in new server: --host_jvm_args=-Dx=1"
        );
        let end = events.get(2).expect("finished");
        assert_eq!(end["exit_code"], exit_code, "{status}");
        assert_eq!(end["status"], status, "{status}");
        assert_eq!(end["diagnostics"]["error"], errors, "{status}");
        assert_eq!(end["diagnostics"]["warning"], warnings, "{status}");
    }
}

#[test]
fn a_failed_command_keeps_its_own_exit_code() {
    let finished = "{\"event\":\"command_finished\",\"exit_code\":3,\"status\":\"failed\",\"schema\":{\"major\":4,\"minor\":7}}\n";
    let events = written(true, failing, &[finished]);
    assert_eq!(events.get(1).expect("finished")["exit_code"], 3);
}

#[test]
fn output_without_losses_or_outside_json_passes_through() {
    let finished = "{\"event\":\"command_finished\",\"exit_code\":0,\"status\":\"ok\",\"schema\":{\"major\":4,\"minor\":7}}\n";
    let nested = "{\"correlation\":\"phase\",\"event\":\"command_finished\",\"exit_code\":0,\"status\":\"ok\",\"schema\":{\"major\":4,\"minor\":7}}\n";
    let cases: [(bool, Losses, &str); 3] = [
        (true, Vec::new, finished),
        (false, failing, finished),
        (true, failing, nested),
    ];
    for (json, losses, line) in cases {
        let mut out = Vec::new();
        let mut writer = StateLossOutput::new(&mut out, json, losses);
        writer.write_all(line.as_bytes()).expect("write");
        writer.flush().expect("flush");
        assert_eq!(String::from_utf8(out).expect("utf8"), line, "{json}");
    }
}
