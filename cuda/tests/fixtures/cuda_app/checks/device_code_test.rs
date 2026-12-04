<<<<<<< HEAD
//! Device code checks for the CUDA app fixture.

use dx_testing_image::fatbin::{self, Entry, Kind};
=======
//! Checks that the CUDA app carries device code for each arch.
>>>>>>> origin/main

#[cfg(test)]
mod tests {

<<<<<<< HEAD
#[cfg(test)]
mod tests {
    use super::*;

=======
    use dx_testing_image::fatbin::{self, Entry, Kind};

    /// `compute_80:compute_80,sm_80` gives PTX and SASS for 8.0; `sm_90` gives SASS only.
    fn expected() -> Vec<Entry> {
        vec![
            Entry {
                kind: Kind::Ptx,
                arch: 80,
            },
            Entry {
                kind: Kind::Elf,
                arch: 80,
            },
            Entry {
                kind: Kind::Elf,
                arch: 90,
            },
        ]
    }

>>>>>>> origin/main
    #[test]
    fn kernels_archive_holds_device_code_for_each_arch() {
        fatbin::assert_archives_hold(&expected(), &[".a"]);
    }

    #[test]
    fn app_holds_device_code_and_links_the_static_runtime() {
        let binary = fatbin::binary_with_device_code(&expected());
        let _needed = fatbin::static_runtime_needed(&binary, "app");
    }
}
