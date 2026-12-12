use crate::suspend::suspend;
use crate::testkit::probe_command;
use core::time::Duration;
use dx_os_sys::process;
use std::io::BufRead;
use std::io::BufReader;
use std::process::Child;
use std::process::ChildStdin;
use std::process::Stdio;
use std::sync::mpsc;
use std::thread;

struct Echo {
    child: Child,
    input: ChildStdin,
    replies: mpsc::Receiver<String>,
}

impl Echo {
    #[track_caller]
    fn reply(&self) -> String {
        self.replies
            .recv_timeout(Duration::from_secs(10))
            .expect("the echo child answers within 10s")
    }

    fn send(&mut self, text: &str) {
        use std::io::Write as _;
        writeln!(self.input, "{text}")
            .and_then(|()| self.input.flush())
            .expect("write to echo");
    }
    fn start() -> Self {
        let mut child = probe_command(&["echo"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("spawn echo");
        let input = child.stdin.take().expect("echo stdin");
        let output = child.stdout.take().expect("echo stdout");
        let (sender, replies) = mpsc::channel();
        let _reader = thread::spawn(move || {
            let lines = BufRead::lines(BufReader::new(output));
            for line in lines.map_while(Result::ok) {
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        Self {
            child,
            input,
            replies,
        }
    }
}

impl Drop for Echo {
    fn drop(&mut self) {
        drop(self.child.kill());
        drop(self.child.wait());
    }
}

#[track_caller]
fn stopped(pid: u32) {
    #[cfg(unix)]
    {
        let raw = i32::try_from(pid).expect("pid");
        let stop = dx_test_wait::within("the child stopping", Duration::from_secs(10), move || {
            process::await_stop(raw)
        });
        assert!(
            matches!(stop, Ok(Ok(Some(_)))),
            "the child never stopped: {stop:?}"
        );
    }
    #[cfg(not(unix))]
    let _: u32 = pid;
}

#[test]
fn suspend_stops_a_child_and_resume_restarts_it() {
    let mut echo = Echo::start();
    echo.send("before");
    assert_eq!(echo.reply(), "before");
    let mut frozen = suspend(echo.child.id()).expect("suspend");
    stopped(echo.child.id());
    echo.send("during");
    assert!(
        echo.replies.try_recv().is_err(),
        "the child answered while suspended"
    );
    assert!(frozen.resume());
    assert_eq!(echo.reply(), "during", "the child did not restart");
}

#[test]
fn dropping_the_guard_resumes_the_child() {
    let mut echo = Echo::start();
    echo.send("before");
    assert_eq!(echo.reply(), "before");
    let frozen = suspend(echo.child.id()).expect("suspend");
    stopped(echo.child.id());
    echo.send("during");
    drop(frozen);
    assert_eq!(echo.reply(), "during", "the child did not restart");
}

#[test]
fn suspending_a_dead_pid_fails() {
    let mut child = probe_command(&["exit", "0"]).spawn().expect("spawn");
    let pid = child.id();
    drop(child.wait());
    drop(suspend(pid).unwrap_err());
}
