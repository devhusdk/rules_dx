fn main() -> std::io::Result<()> {
    let text = std::fs::read_to_string("templates/answer.txt")?;
    println!("cargo::rustc-env=ANSWER={}", text.trim());
    Ok(())
}
