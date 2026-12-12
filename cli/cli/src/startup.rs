use std::io;
use std::path::Path;

use dx_exec_core::common::temp_var;
use dx_path::host::Os;

#[must_use]
#[inline]
pub fn temp_dir_failure(base: &Path, error: &io::Error) -> String {
    temp_dir_failure_for(base, error, Os::host())
}

fn temp_dir_failure_for(base: &Path, error: &io::Error, os: Os) -> String {
    let var = temp_var(os);
    format!(
        "cannot create temporary directory {}: {error}; set {var} to a writable directory",
        base.display()
    )
}

#[must_use]
#[inline]
pub fn working_dir_failure(error: &io::Error) -> String {
    format!("cannot read working directory: {error}; cd into an existing directory")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::ErrorKind;

    #[test]
    fn temp_dir_failure_names_directory_and_variable() {
        let error = io::Error::new(ErrorKind::PermissionDenied, "denied");
        for (os, var) in [
            (Os::Linux, "TMPDIR"),
            (Os::Macos, "TMPDIR"),
            (Os::Windows, "TMP or TEMP"),
        ] {
            assert_eq!(
                temp_dir_failure_for(Path::new("/var/tmp/dx"), &error, os),
                format!(
                    "cannot create temporary directory /var/tmp/dx: denied; set {var} to a writable directory"
                )
            );
        }
    }

    #[test]
    fn working_dir_failure_says_to_cd_into_existing_directory() {
        let error = io::Error::new(ErrorKind::NotFound, "gone");
        assert_eq!(
            working_dir_failure(&error),
            "cannot read working directory: gone; cd into an existing directory"
        );
    }
}
