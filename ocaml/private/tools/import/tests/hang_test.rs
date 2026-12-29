#[cfg(test)]
mod tests {
    use std::env;
    use std::fs;
    use std::io::Read as _;
    use std::process::{Command, Stdio};
    use std::thread;
    use std::time::{Duration, Instant};

    use dx_test_scratch::{tempdir, write};
    use dx_testing::resolve_runfiles;

    fn stacks(id: u32) {
        let kits = "C:\\Program Files (x86)\\Windows Kits\\10\\Debuggers\\x64\\cdb.exe";
        println!("cdb present: {}", fs::exists(kits).unwrap_or(false));
        let out = Command::new(kits)
            .args([
                "-pv",
                "-p",
                &id.to_string(),
                "-lines",
                "-c",
                "lm;~*k 60;~*r;!locks;q",
            ])
            .env(
                "_NT_SYMBOL_PATH",
                "srv*C:\\symbols*https://msdl.microsoft.com/download/symbols",
            )
            .output();
        match out {
            Ok(out) => println!(
                "{}\n{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            ),
            Err(error) => println!("cdb: {error}"),
        }
    }

    fn round(worker: usize, number: usize) -> bool {
        let dune = resolve_runfiles(&env::var("DUNE").unwrap());
        let dir = tempdir("hang-");
        write(dir.path(), "dune-project", "(lang dune 3.0)\n(name top)\n(generate_opam_files true)\n(package (name top) (allow_empty))\n").unwrap();
        let mut child = Command::new(dune)
            .args(["describe", "opam-files", "--format=csexp", "--root", "."])
            .current_dir(dir.path())
            .env("XDG_CACHE_HOME", dir.path())
            .env("HOME", dir.path())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let start = Instant::now();
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                if !status.success() {
                    let mut text = String::new();
                    let _read = child.stderr.take().unwrap().read_to_string(&mut text);
                    println!("exit {status} {text}");
                }
                return false;
            }
            if start.elapsed() > Duration::from_secs(40) {
                println!("HANG worker {worker} round {number}");
                stacks(child.id());
                child.kill().unwrap();
                let mut text = String::new();
                let _read = child.stdout.take().unwrap().read_to_string(&mut text);
                println!("stdout so far: {} bytes", text.len());
                return true;
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn dune_ends() {
        let start = Instant::now();
        let workers: Vec<_> = (0..8)
            .map(|worker| {
                thread::spawn(move || {
                    let mut rounds = 0;
                    let mut hangs = 0;
                    while start.elapsed() < Duration::from_mins(20) && hangs < 2 {
                        hangs += usize::from(round(worker, rounds));
                        rounds += 1;
                    }
                    (rounds, hangs)
                })
            })
            .collect();
        let mut found = Vec::new();
        for worker in workers {
            found.push(worker.join().unwrap());
        }
        println!("rounds and hangs: {found:?}");
        panic!("show the output");
    }
}
