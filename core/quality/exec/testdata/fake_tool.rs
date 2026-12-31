#![deny(clippy::indexing_slicing, clippy::string_slice)]

use core::time::Duration;
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::Path;
use std::process;
use std::thread;

fn rewrite(files: &[String], change: fn(&str) -> String) -> io::Result<i32> {
    for file in files {
        let text = fs::read_to_string(file)?;
        fs::write(file, change(&text))?;
    }
    Ok(0)
}

fn flip(text: &str) -> String {
    text.strip_suffix('!')
        .map_or_else(|| format!("{text}!"), str::to_owned)
}

fn list(files: &[String]) -> io::Result<i32> {
    for file in files {
        let dir = Path::new(file)
            .parent()
            .ok_or_else(|| io::Error::other("file has no parent"))?;
        let mut names = Vec::new();
        for listed in fs::read_dir(dir)? {
            let entry = listed?;
            names.push(format!(
                "{}:{}",
                entry.file_name().to_string_lossy(),
                entry.metadata()?.len()
            ));
        }
        names.sort();
        fs::write(file, names.join(" "))?;
    }
    Ok(0)
}

fn stat(paths: &[String]) -> io::Result<i32> {
    let mut out = io::stdout().lock();
    for path in paths {
        let kind = match fs::metadata(path) {
            Ok(meta) if meta.is_dir() => "dir".to_owned(),
            Ok(_) => fs::read_to_string(path)?,
            Err(_) => "missing".to_owned(),
        };
        writeln!(out, "{kind}")?;
    }
    Ok(0)
}

fn copy(paths: &[String]) -> io::Result<i32> {
    let [from, to] = paths else {
        return Ok(64);
    };
    fs::write(to, fs::read(from)?)?;
    Ok(0)
}

fn path_run(names: &[String]) -> io::Result<i32> {
    let mut out = io::stdout().lock();
    write!(out, "{}|", env::var("PATH").unwrap_or_default())?;
    out.flush()?;
    for name in names {
        if !process::Command::new(name).spawn()?.wait()?.success() {
            return Ok(1);
        }
    }
    Ok(0)
}

fn check(files: &[String]) -> io::Result<i32> {
    let mut code = 0i32;
    let mut out = io::stdout().lock();
    for file in files {
        if fs::read_to_string(file)?
            .chars()
            .any(|ch| ch.is_ascii_lowercase())
        {
            writeln!(out, "{file}: lower")?;
            code = 1i32;
        }
    }
    writeln!(io::stderr(), "cwd={}", env::current_dir()?.display())?;
    Ok(code)
}

fn names(files: &[String]) -> io::Result<i32> {
    let mut code = 0i32;
    let mut out = io::stdout().lock();
    for file in files {
        let text = fs::read_to_string(file)?;
        if text != text.to_ascii_uppercase() {
            writeln!(out, "{file}")?;
            code = 1i32;
        }
    }
    Ok(code)
}

fn append(files: &[String]) -> io::Result<i32> {
    let mut refused = files.len() > 1;
    for file in files {
        refused |= fs::read_to_string(file)?.contains("refused");
    }
    let _written = rewrite(files, |text| format!("{text}!"))?;
    Ok(if refused { 2i32 } else { 0i32 })
}

fn binary(files: &[String]) -> io::Result<i32> {
    for file in files {
        fs::write(file, [0xFF])?;
    }
    Ok(0)
}

fn serve() -> io::Result<i32> {
    let pid = process::id();
    for read in io::stdin().lines() {
        let line = read?;
        if line.contains("die") {
            return Ok(3);
        }
        let held = line
            .split_once("hold:")
            .and_then(|rest| rest.1.split_once('"'))
            .map_or("0", |digits| digits.0);
        let answer = format!("{pid} {line}");
        let mut out = io::stdout().lock();
        write!(out, "ran 0 {} 0 {held}\n{answer}", answer.len())?;
        out.flush()?;
    }
    Ok(0)
}

fn run(args: &[String]) -> io::Result<i32> {
    let Some((mode, files)) = args.split_first() else {
        return Ok(64);
    };
    match mode.as_str() {
        "check" => check(files),
        "--dx-serve" => serve(),
        "single" if files.len() > 1 => Ok(2),
        "upper" | "single" => rewrite(files, str::to_ascii_uppercase),
        "append" => append(files),
        "names" => names(files),
        "binary" => binary(files),
        "delete" => {
            for file in files {
                fs::remove_file(file)?;
            }
            Ok(0)
        }
        "noisy" => {
            writeln!(io::stderr(), "warning: noisy")?;
            rewrite(files, str::to_ascii_uppercase)
        }
        "crash" => {
            let mut err = io::stderr().lock();
            writeln!(
                err,
                "\u{1b}[1mAn error occurred while Style/Foo cop was inspecting a.toml.\u{1b}[0m"
            )?;
            writeln!(err, "  3 errors occurred:  ")?;
            Ok(1)
        }
        "error" => {
            write!(io::stdout(), "{{\"error\": \"boom\"}}")?;
            Ok(70)
        }
        "abort" => process::abort(),
        "killed" => Ok(137),
        "panic" | "fatal" | "quote" => {
            let trace = match mode.as_str() {
                "panic" => "panic: boom\n\ngoroutine 1 [running]:\nmain.main()",
                "fatal" => "fatal error: out of memory\n\nruntime stack:\nruntime.throw()",
                _ => "a.toml:1:1: bad comment\ngoroutine 1 [running]:\nruntime stack:",
            };
            writeln!(io::stderr(), "{trace}")?;
            Ok(2)
        }
        "jvm" => {
            writeln!(
                io::stdout(),
                "Error occurred during initialization of VM\nUnable to load lib/modules"
            )?;
            Ok(1)
        }
        "launcher" => {
            writeln!(
                io::stderr(),
                "Error: Could not find or load main class org.apache.avro.tool.Main"
            )?;
            Ok(1)
        }
        "flip" => rewrite(files, flip),
        "list" => list(files),
        "stat" => stat(files),
        "copy" => copy(files),
        "crlf" => rewrite(files, |text| {
            text.replace("\r\n", "\n").replace('\n', "\r\n")
        }),
        "nbfix" => rewrite(files, |text| text.replace("x=1", "x = 1").replace('\n', "")),
        "nbstrip" => rewrite(files, |text| {
            text.replace("\"execution_count\": 3", "\"execution_count\": null")
                .replace(
                    "[{\"name\": \"stdout\", \"output_type\": \"stream\", \"text\": [\"hi\"]}]",
                    "[]",
                )
        }),
        "path-run" => path_run(files),
        "env" => {
            let key = files.first().map_or("", String::as_str);
            writeln!(io::stdout(), "{}", env::var(key).unwrap_or_default())?;
            Ok(0)
        }
        "echo" => {
            writeln!(io::stdout(), "{}", files.first().map_or("", String::as_str))?;
            Ok(0)
        }
        "argv0" => {
            writeln!(io::stdout(), "{}", env::args().next().unwrap_or_default())?;
            Ok(0)
        }
        "report_and_sleep" => {
            writeln!(io::stderr(), "checking the first file")?;
            fs::write(files.first().map_or("", String::as_str), "")?;
            thread::sleep(Duration::MAX);
            Ok(0)
        }
        "sleep" => {
            thread::sleep(Duration::from_secs(60));
            Ok(0)
        }
        "hang" => {
            thread::sleep(Duration::MAX);
            Ok(0)
        }
        "work_until" => {
            while !files.iter().any(|file| Path::new(file).exists()) {}
            Ok(0)
        }
        "orphan" => {
            let _grandchild = process::Command::new(env::current_exe()?)
                .arg("hang")
                .spawn()?;
            Ok(0)
        }
        _ => Ok(64),
    }
}

// LCOV_EXCL_START - reason: thin shim, issue: 15841
fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    process::exit(run(&args).unwrap_or_else(|err| {
        drop(writeln!(io::stderr(), "fake_tool: {err}"));
        70i32
    }));
}
// LCOV_EXCL_STOP - reason: end thin shim, issue: 15841
