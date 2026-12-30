#[cfg(test)]
mod tests {
    use std::env;

    use dx_testing_image::fatbin::{self, Entry, Kind};

    fn expected() -> Vec<Entry> {
        vec![
            Entry {
                arch: 89,
                kind: Kind::Ptx,
            },
            Entry {
                arch: 89,
                kind: Kind::Elf,
            },
            Entry {
                arch: 120,
                kind: Kind::Elf,
            },
        ]
    }

    #[test]
    fn archive_holds_sass_for_each_sm_and_ptx_for_each_compute() {
        fatbin::assert_archives_hold(&expected(), &[".a", ".lib"]);
    }

    #[test]
    fn binary_holds_device_code_and_links_cublas_without_libcudart() {
        let binary = fatbin::binary_with_device_code(&expected());
        let needed = fatbin::static_runtime_needed(&binary, "binary");
        let major = env::var("DX_CUDA_MAJOR").unwrap();
        let libraries = if cfg!(windows) {
            vec![format!("cublas64_{major}.dll")]
        } else {
            vec![
                format!("libcublas.so.{major}"),
                format!("libcublasLt.so.{major}"),
            ]
        };
        for library in libraries {
            assert!(
                needed.contains(&library),
                "{library} must be linked from the pinned component: {needed:?}"
            );
        }
    }
}
