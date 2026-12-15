use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{SocketAddr, TcpListener, TcpStream, ToSocketAddrs as _};
use std::process::{Command, ExitCode, Stdio};
use std::time::Duration;

fn connect(addr: &str) -> Result<(), String> {
    let socket: SocketAddr = addr.parse().map_err(|err| format!("bad address: {err}"))?;
    TcpStream::connect_timeout(&socket, Duration::from_secs(15))
        .map(|_| ())
        .map_err(|err| err.to_string())
}

fn resolve(host: &str) -> Result<String, String> {
    let addrs: Vec<SocketAddr> = (host, 443)
        .to_socket_addrs()
        .map_err(|err| err.to_string())?
        .collect();
    Ok(format!("{addrs:?}"))
}

fn loopback() -> Result<(), String> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|err| err.to_string())?;
    let addr = listener.local_addr().map_err(|err| err.to_string())?;
    let mut client = TcpStream::connect(addr).map_err(|err| err.to_string())?;
    let (mut server, _) = listener.accept().map_err(|err| err.to_string())?;
    client.write_all(b"ping").map_err(|err| err.to_string())?;
    let mut buf = [0u8; 4];
    server.read_exact(&mut buf).map_err(|err| err.to_string())?;
    if buf == *b"ping" {
        Ok(())
    } else {
        Err("loopback echoed the wrong bytes".to_owned())
    }
}

fn serve() -> Result<(), String> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|err| err.to_string())?;
    let port = listener.local_addr().map_err(|err| err.to_string())?.port();
    writeln!(std::io::stdout(), "{port}").map_err(|err| err.to_string())?;
    std::io::stdout().flush().map_err(|err| err.to_string())?;
    let (mut stream, _) = listener.accept().map_err(|err| err.to_string())?;
    stream.write_all(b"pong").map_err(|err| err.to_string())
}

fn parent() -> Result<(), String> {
    let me = std::env::current_exe().map_err(|err| err.to_string())?;
    let mut child = Command::new(me)
        .arg("serve")
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|err| format!("cannot start the server child: {err}"))?;
    let mut line = String::new();
    let stdout = child.stdout.take().ok_or("no child stdout")?;
    let _unused = BufReader::new(stdout)
        .read_line(&mut line)
        .map_err(|err| err.to_string())?;
    let port: u16 = line
        .trim()
        .parse()
        .map_err(|error| format!("child said {line:?}: {error}"))?;
    let mut stream =
        TcpStream::connect(("127.0.0.1", port)).map_err(|err| format!("parent connect: {err}"))?;
    let mut reply = String::new();
    let _body = stream
        .read_to_string(&mut reply)
        .map_err(|err| err.to_string())?;
    drop(child.wait());
    if reply == "pong" {
        Ok(())
    } else {
        Err(format!("child replied {reply:?}"))
    }
}

fn step(args: &[&str]) -> Result<String, String> {
    match *args {
        ["connect", addr] => connect(addr).map(|()| String::new()),
        ["resolve", host] => resolve(host),
        ["loopback"] => loopback().map(|()| String::new()),
        ["parent"] => parent().map(|()| String::new()),
        ["read", path] => std::fs::read_to_string(path).map_err(|err| err.to_string()),
        ["canon", path] => std::fs::canonicalize(path)
            .map(|real| real.display().to_string())
            .map_err(|err| err.to_string()),
        _ => Err(
            "usage: STEP [+ STEP]..., STEP = connect ADDR | resolve HOST | loopback | parent | read PATH | canon PATH"
                .to_owned(),
        ),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args == ["serve"] {
        return match serve() {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                drop(writeln!(std::io::stderr(), "error: {err}"));
                ExitCode::FAILURE
            }
        };
    }
    let mut code = ExitCode::SUCCESS;
    for (index, words) in args.split(|arg| arg == "+").enumerate() {
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        match step(&words) {
            Ok(payload) => drop(writeln!(std::io::stdout(), "step {index}: ok {payload:?}")),
            Err(err) => {
                drop(writeln!(std::io::stdout(), "step {index}: error: {err}"));
                drop(writeln!(std::io::stderr(), "error: {err}"));
                code = ExitCode::FAILURE;
            }
        }
    }
    code
}
