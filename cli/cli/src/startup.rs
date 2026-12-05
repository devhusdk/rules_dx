use std::io;
use std::path::Path;

pub use dx_exec_core::common::temp_path_not_utf8;
use dx_exec_core::common::temp_var;

#[must_use]
/// Temp dir failure.
#[inline]
pub fn temp_dir_failure(base: &Path, error: &io::Error) -> String {
    let var = temp_var();
    format!(
        "cannot create temporary directory {}: {error}; set {var} to a writable directory",
        base.display()
    )
}

#[must_use]
/// Working dir failure.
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
        let message = temp_dir_failure(Path::new("/var/tmp/dx"), &error);
        let var = if cfg!(windows) {
            "TMP or TEMP"
        } else {
            "TMPDIR"
        };
        assert_eq!(
            message,
            format!(
                "cannot create temporary directory /var/tmp/dx: denied; set {var} to a writable directory"
            )
        );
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
