//! The conform output names its schema relative to the schema's own directory, so it does not depend on where the checkout or the sandbox is.

#[cfg(test)]
mod tests {
    use std::env;
    use std::fs;

    #[test]
    fn conform_output_holds_no_checkout_path() {
        let path = env::var("BFBS").expect("bfbs path");
        let bytes = fs::read(&path).expect("read bfbs");
        let text = String::from_utf8_lossy(&bytes);
        let (_, after) = text.split_once("//").expect("schema root marker");
        let name: String = after.chars().take_while(char::is_ascii_graphic).collect();
        assert_eq!(name, "shape.fbs", "{text:?}");
    }
}
