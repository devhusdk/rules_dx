use super::{Ticks, ticks, while_running};
use core::time::Duration;
use std::sync::mpsc::{self, Receiver, Sender};

struct Scripted {
    ticks: Receiver<Duration>,
    taken: Sender<()>,
}

impl Ticks for Scripted {
    fn next(&mut self, finished: &Receiver<()>) -> Option<Duration> {
        let tick = self.ticks.recv().ok();
        if tick.is_none() {
            assert!(finished.recv().is_err(), "the work never sends");
        }
        self.taken.send(()).expect("test waits for each tick");
        tick
    }
}

fn run(script: &[u64]) -> (i32, String) {
    let (tick, ticks_rx) = mpsc::channel();
    let (taken_tx, taken) = mpsc::channel();
    let scripted = Scripted {
        ticks: ticks_rx,
        taken: taken_tx,
    };
    let mut out = Vec::new();
    let got = while_running("bazel query", Some(scripted), &mut out, || {
        for &seconds in script {
            tick.send(Duration::from_secs(seconds))
                .expect("ticks are read");
            taken.recv().expect("ticker took the tick");
        }
        drop(tick);
        7i32
    });
    (got, String::from_utf8(out).expect("utf-8"))
}

#[test]
fn work_that_ends_before_a_tick_prints_nothing() {
    assert_eq!(run(&[]), (7i32, String::new()));
}

#[test]
fn each_tick_prints_the_elapsed_time() {
    assert_eq!(
        run(&[60, 125, 3600]),
        (
            7i32,
            "dx: bazel query: still running, 1m00s\ndx: bazel query: still running, 2m05s\ndx: bazel query: still running, 60m00s\n"
                .to_owned()
        )
    );
}

#[test]
fn quiet_prints_nothing() {
    let mut out = Vec::new();
    let got = while_running("bazel query", ticks(true, Duration::ZERO), &mut out, || {
        7i32
    });
    assert_eq!((got, out), (7i32, Vec::new()));
}

#[test]
fn every_stops_once_the_work_is_done() {
    let mut every = ticks(false, Duration::from_secs(3600)).expect("not quiet");
    let (done, finished) = mpsc::channel::<()>();
    drop(done);
    assert_eq!(every.next(&finished), None);
}
