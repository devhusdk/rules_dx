#[test]
fn exits() {
    if std::env::var_os("EXIT_EARLY").is_some() {
        std::process::exit(0);
    }
}
