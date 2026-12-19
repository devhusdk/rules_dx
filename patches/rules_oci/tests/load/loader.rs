use std::env;
use std::error::Error;
use std::fs::File;
use std::io;

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args != ["load"] {
        return Err(format!("expected load, got {args:?}").into());
    }
    let path = env::var_os("LOADED").ok_or("LOADED is not set")?;
    let _bytes = io::copy(&mut io::stdin().lock(), &mut File::create(path)?)?;
    Ok(())
}
