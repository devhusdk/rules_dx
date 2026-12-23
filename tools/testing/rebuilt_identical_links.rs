use std::env;
use std::error::Error;
use std::fs;

fn main() -> Result<(), Box<dyn Error>> {
    let [file] = env::args()
        .skip(1)
        .collect::<Vec<_>>()
        .try_into()
        .map_err(|args| format!("usage: links <param file>, got {args:?}"))?;
    let text = fs::read_to_string(&file).map_err(|err| format!("{file}: {err}"))?;
    let paths: Vec<&str> = text.lines().collect();
    for pair in paths.chunks(2) {
        let &[link, out] = pair else {
            return Err(format!("no output for {pair:?}").into());
        };
        let target = fs::read_link(link).map_err(|err| format!("{link}: {err}"))?;
        fs::write(out, target.into_os_string().into_encoded_bytes())
            .map_err(|err| format!("{out}: {err}"))?;
    }
    Ok(())
}
