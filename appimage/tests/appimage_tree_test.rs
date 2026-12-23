#[cfg(test)]
mod tests {
    use dx_testing::{CommandExt as _, env_file};
    use std::collections::BTreeMap;
    use std::fs;
    use std::os::unix::fs::PermissionsExt as _;
    use std::path::Path;
    use std::process::Command;

    const BLOCK: u32 = 131_072;

    fn noise(size: u32, seed: u32) -> Vec<u8> {
        (0..size)
            .map(|index| {
                index
                    .wrapping_add(seed)
                    .wrapping_mul(0x9e37_79b1)
                    .to_be_bytes()[0]
            })
            .collect()
    }

    fn files() -> BTreeMap<String, Vec<u8>> {
        let sizes = [
            ("empty", 0),
            ("byte", 1),
            ("short", BLOCK - 1),
            ("block", BLOCK),
            ("long", BLOCK + 1),
            ("many blocks", BLOCK * 5 + 77),
        ];
        let shapes = sizes.map(|(name, size)| (format!("sizes/{name}"), noise(size, size)));
        let listed = (0..1500).map(|index| (format!("listing/{index}"), noise(index % 40, index)));
        let named = [
            ("zeros".into(), vec![0; 1_000_000]),
            (format!("{}leaf", "deep/".repeat(60)), b"leaf".to_vec()),
            ("na\u{ef}ve \u{65e5}\u{672c}.txt".into(), b"name".to_vec()),
            ("tool.sh".into(), b"#!/bin/sh\n".to_vec()),
        ];
        shapes.into_iter().chain(listed).chain(named).collect()
    }

    fn read_tree(root: &Path, dir: &Path) -> BTreeMap<String, Vec<u8>> {
        fs::read_dir(dir)
            .expect("list")
            .flat_map(|entry| {
                let path = entry.expect("entry").path();
                if path.is_dir() {
                    return read_tree(root, &path);
                }
                let name = path.strip_prefix(root).expect("inside the root");
                let name = name.to_str().expect("utf-8").to_owned();
                BTreeMap::from([(name, fs::read(&path).expect("read"))])
            })
            .collect()
    }

    #[test]
    fn the_runtime_extracts_what_the_packer_stored() {
        let scratch = dx_test_scratch::tempdir("appimage-tree");
        let source = |name: &str, bytes: &[u8]| {
            let path = scratch.path().join(name);
            fs::write(&path, bytes).expect("write source");
            path.to_str().expect("utf-8").to_owned()
        };
        let desktop = "[Desktop Entry]\nType=Application\nName=App\nExec=app\nIcon=app\nCategories=Utility;\n";
        let image = scratch.path().join("app.AppImage");
        let mut args = vec![
            env_file("DX_APPIMAGE_RUNTIME").display().to_string(),
            "app".into(),
            "1.0".into(),
            image.display().to_string(),
            scratch.path().join("identity.json").display().to_string(),
            source("bin", b"\x7fELF"),
            source("app.desktop", desktop.as_bytes()),
            source("app.svg", b"<svg/>"),
            std::env::consts::ARCH.into(),
            "1".into(),
        ];
        let files = files();
        for (index, (name, bytes)) in files.iter().enumerate() {
            args.push(format!(
                "data:{name}:{}",
                source(&format!("data{index}"), bytes)
            ));
        }
        assert_eq!(appimage_packer::run(&args), 0);

        let _guard = dx_testing::forking();
        let output = Command::new(&image)
            .arg("--appimage-extract")
            .current_dir(scratch.path())
            .env_clear()
            .run_output()
            .expect("extract");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let root = scratch.path().join("squashfs-root");
        let share = root.join("usr/share/app");
        assert!(
            read_tree(&share, &share) == files,
            "extracted files differ from the sources"
        );
        for (path, mode) in [
            (root.join("usr/bin/app"), 0o755),
            (share.join("tool.sh"), 0o755),
            (share.join("zeros"), 0o644),
            (share.join("listing"), 0o755),
        ] {
            let actual = fs::metadata(&path).expect("metadata").permissions().mode();
            assert_eq!(actual & 0o777, mode, "{}", path.display());
        }
    }
}
