//! Checks the cublas fixture carries device code and links cublas.

#[cfg(test)]
mod tests {
    use std::env;

    use dx_testing_image::fatbin::{self, Entry, Kind};

    fn expected() -> Vec<Entry> {
        vec![
            Entry {
                kind: Kind::Ptx,
                arch: 89,
            },
            Entry {
                kind: Kind::Elf,
                arch: 89,
            },
            Entry {
                kind: Kind::Elf,
                arch: 120,
            },
        ]
    }

    #[test]
    fn archive_holds_sass_for_each_sm_and_ptx_for_each_compute() {
        fatbin::assert_archives_hold(&expected(), &[".a"]);
    }

    #[test]
    fn binary_holds_device_code_and_links_cublas_without_libcudart() {
        let binary = fatbin::binary_with_device_code(&expected());
        let needed = fatbin::static_runtime_needed(&binary, "binary");
        let major = env::var("DX_CUDA_MAJOR").unwrap();
        for soname in [
            format!("libcublas.so.{major}"),
            format!("libcublasLt.so.{major}"),
        ] {
            assert!(
                needed.contains(&soname),
                "{soname} must be linked from the pinned component: {needed:?}"
            );
        }
    }
}
