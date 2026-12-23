#[cfg(test)]
mod tests {
    use dx_test_scratch::{tempdir, write_file};
    use dx_testing::env_file;
    use std::io::{Read as _, Write as _, pipe};
    use std::process::{Command, Stdio};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::thread::{scope, sleep};
    use std::time::{Duration, Instant};

    const CHUNK: usize = 1_024;

    const PAUSE: Duration = Duration::from_millis(200);

    #[test]
    fn taplo_waits_for_a_full_stderr_before_it_exits() {
        let root = tempdir("taplo-findings");
        write_file(root.path(), "a.toml", "a=1\n");
        let (reader, writer) = pipe().expect("pipe");
        let mut filler = writer.try_clone().expect("second writer");
        let written = AtomicUsize::new(0);
        let started = AtomicBool::new(false);
        let output = scope(|threads| {
            let mut reader = reader;
            let _filling = threads.spawn(|| {
                while !started.load(Ordering::SeqCst) {
                    filler.write_all(&[b'.'; CHUNK]).expect("fill the pipe");
                    let _before = written.fetch_add(1, Ordering::SeqCst);
                }
                drop(filler);
            });
            let mut before = 0;
            loop {
                sleep(PAUSE);
                let now = written.load(Ordering::SeqCst);
                if now > 0 && now == before {
                    break;
                }
                before = now;
            }
            started.store(true, Ordering::SeqCst);
            let mut child = Command::new(env_file("TAPLO"))
                .args(["format", "--check", "a.toml"])
                .current_dir(root.path())
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(writer)
                .spawn()
                .expect("taplo starts");
            let deadline = Instant::now() + Duration::from_secs(2);
            while Instant::now() < deadline && child.try_wait().expect("status").is_none() {
                sleep(PAUSE);
            }
            let mut output = String::new();
            let _read = reader.read_to_string(&mut output).expect("UTF-8 output");
            assert_eq!(child.wait().expect("taplo exits").code(), Some(1));
            output.replace('.', "")
        });
        for line in ["the file is not properly formatted", "operation failed"] {
            assert!(output.contains(line), "taplo lost {line:?}:\n{output}");
        }
    }
}
