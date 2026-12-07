//! A conform check writes no file, since flatc would embed the real path of each symlinked schema in it.

#[cfg(test)]
mod tests {
    use std::env;
    use std::fs;

    #[test]
    fn conform_output_holds_no_file() {
        let dir = env::var("CONFORM_DIR").expect("conform output dir");
        let names: Vec<_> = fs::read_dir(&dir)
            .expect("read output dir")
            .map(|entry| entry.expect("entry").file_name())
            .collect();
        assert!(names.is_empty(), "{names:?}");
    }
}
