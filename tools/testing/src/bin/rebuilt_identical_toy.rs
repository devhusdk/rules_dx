use std::env;
use std::error::Error;
use std::fs;
use std::hash::{BuildHasher as _, RandomState};
use std::path::Path;

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    let [content, shape, out] = args.as_slice() else {
        return Err("usage: toy <content> <file|tree> <out>".into());
    };
    let text = match content.as_str() {
        "fixed" => "the same bytes everywhere".to_owned(),
        "opt" => "the opt build".to_owned(),
        "output_path" => out.clone(),
        "random" => RandomState::new().hash_one(0).to_string(),
        "time_zone" => format!("zone {}", env::var("TZ").unwrap_or_default()),
        _ => return Err(format!("unknown content: {content}").into()),
    };
    let out = Path::new(out);
    let file = if shape == "tree" {
        out.join("sub/file")
    } else {
        out.to_path_buf()
    };
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(file, text)?;
    Ok(())
}
