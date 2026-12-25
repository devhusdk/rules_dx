#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    match crate::check::run(args) {
        Ok(lines) => {
            for line in lines {
                println!("{line}");
            }
            0
        }
        Err(message) => {
            eprintln!("{message}");
            2
        }
    }
}
