fn main() {
    println!(
        "cargo::rustc-env=BUILD_SCRIPT_COMPILED_VERSION={}",
        env!("CARGO_PKG_VERSION")
    );
}
