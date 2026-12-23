#[cfg(test)]
mod tests {
    use object::LittleEndian;
    use object::read::pe::PeFile64;
    use std::fs;
    use std::path::{Path, PathBuf};

    fn images(dir: &Path) -> Vec<PathBuf> {
        let mut found = Vec::new();
        for listed in fs::read_dir(dir).expect("read directory") {
            let path = listed.expect("directory entry").path();
            if path.is_dir() {
                found.append(&mut images(&path));
            } else if path.extension().is_some_and(|extension| extension == "dll") {
                found.push(path);
            }
        }
        found
    }

    #[test]
    fn a_package_image_does_not_hold_the_time_it_was_linked() {
        let found = images(&dx_testing::env_rlocation("DX_DEPOT"));
        assert!(!found.is_empty(), "the depot holds no package image");
        for path in found {
            let data = fs::read(&path).expect("read image");
            let image = PeFile64::parse(&*data).expect("parse PE");
            let linked = image
                .nt_headers()
                .file_header
                .time_date_stamp
                .get(LittleEndian);
            assert_eq!(linked, 0, "{} holds its link time", path.display());
        }
    }
}
