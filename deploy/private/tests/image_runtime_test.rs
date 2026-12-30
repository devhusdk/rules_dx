#[cfg(test)]
mod tests {
    use dx_archive::{EntryKind, Limits};
    use dx_testing::{assert_exit_code, env_file, env_rootpaths, path_text};
    use flate2::read::MultiGzDecoder;
    use serde_json::Value;
    use std::collections::BTreeMap;
    use std::fs;
    use std::io;
    use std::io::Read;
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, LazyLock};

    const LIBC: [&str; 2] = [
        "/usr/lib/x86_64-linux-gnu/libc.so.6",
        "/usr/lib/aarch64-linux-gnu/libc.so.6",
    ];

    type Members = BTreeMap<String, Member>;

    static IMAGES: LazyLock<BTreeMap<String, Image>> = LazyLock::new(|| {
        let images: Vec<(String, Manifest)> = env_rootpaths("DX_IMAGES")
            .into_iter()
            .map(|path| {
                let name = path.file_name().to_owned();
                (name, Manifest::read(&path.resolve()))
            })
            .collect();
        let unique: BTreeMap<&str, &Path> = images
            .iter()
            .flat_map(|(_, manifest)| &manifest.layers)
            .map(|(digest, path)| (digest.as_str(), path.as_path()))
            .collect();
        let layers: BTreeMap<&str, Members> = std::thread::scope(|scope| {
            let mut readers = Vec::new();
            for (digest, path) in unique {
                readers.push((digest, scope.spawn(move || read_layer(path))));
            }
            readers
                .into_iter()
                .map(|(digest, reader)| (digest, reader.join().expect("read a layer")))
                .collect()
        });
        images
            .iter()
            .map(|(name, manifest)| (name.clone(), Image::new(manifest, &layers)))
            .collect()
    });

    #[derive(Clone)]
    enum Member {
        File(Arc<[u8]>),
        Link(String),
    }

    struct Image {
        entrypoint: Vec<String>,
        members: Members,
    }

    impl Image {
        fn file(&self, path: &str) -> Option<&[u8]> {
            let mut path = path.trim_start_matches('/').to_owned();
            for _ in 0..16 {
                let link = path
                    .match_indices('/')
                    .map(|(end, _)| end)
                    .chain([path.len()])
                    .find_map(|end| {
                        let (above, rest) = path.split_at(end);
                        match self.members.get(above)? {
                            Member::Link(target) => {
                                let dir = above.rsplit_once('/').map_or("", |(dir, _)| dir);
                                Some(format!("{}{rest}", from_dir(dir, target)))
                            }
                            Member::File(_) => None,
                        }
                    });
                match link {
                    Some(next) => path = next,
                    None => break,
                }
            }
            match self.members.get(&path)? {
                Member::File(bytes) => Some(bytes),
                Member::Link(_) => None,
            }
        }

        fn new(manifest: &Manifest, layers: &BTreeMap<&str, Members>) -> Self {
            let mut members = Members::new();
            for (digest, _) in &manifest.layers {
                let layer = &layers[digest.as_str()];
                members.extend(
                    layer
                        .iter()
                        .map(|(name, member)| (name.clone(), member.clone())),
                );
            }
            Self {
                entrypoint: manifest.entrypoint.clone(),
                members,
            }
        }

        fn has_dir(&self, path: &str) -> bool {
            let dir = format!("{}/", path.trim_matches('/'));
            self.members.keys().any(|member| member.starts_with(&dir))
        }
    }

    struct Manifest {
        entrypoint: Vec<String>,
        layers: Vec<(String, PathBuf)>,
    }

    impl Manifest {
        fn read(layout: &Path) -> Self {
            let index = json(&layout.join("index.json"));
            let manifest = json(&blob(layout, &index["manifests"][0]));
            let config = json(&blob(layout, &manifest["config"]));
            let entrypoint = config["config"]["Entrypoint"]
                .as_array()
                .expect("entrypoint")
                .iter()
                .map(|word| word.as_str().expect("a word").to_owned())
                .collect();
            let layers = manifest["layers"]
                .as_array()
                .expect("layers")
                .iter()
                .map(|layer| {
                    let digest = layer["digest"].as_str().expect("digest");
                    (digest.to_owned(), blob(layout, layer))
                })
                .collect();
            Self { entrypoint, layers }
        }
    }

    fn blob(layout: &Path, descriptor: &Value) -> PathBuf {
        let digest = descriptor["digest"].as_str().expect("digest");
        layout.join("blobs").join(digest.replace(':', "/"))
    }

    fn from_dir(dir: &str, target: &str) -> String {
        if let Some(absolute) = target.strip_prefix('/') {
            return absolute.to_owned();
        }
        let mut parts: Vec<&str> = dir.split('/').filter(|part| !part.is_empty()).collect();
        for part in target.split('/') {
            if part == ".." {
                let _parent = parts.pop();
            } else {
                parts.push(part);
            }
        }
        parts.join("/")
    }

    fn json(path: &Path) -> Value {
        let bytes = fs::read(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        serde_json::from_slice(&bytes).expect("JSON")
    }

    fn read_layer(path: &Path) -> Members {
        let mut members = Members::new();
        let bytes = fs::read(path).expect("layer");
        let tar: Box<dyn Read + '_> = if bytes.starts_with(&[0x1f, 0x8b]) {
            Box::new(MultiGzDecoder::new(bytes.as_slice()))
        } else {
            Box::new(io::Cursor::new(&bytes))
        };
        let limits = Limits {
            max_entries: 1 << 20,
            max_entry_bytes: 1 << 32,
            max_total_bytes: 1 << 32,
        };
        dx_archive::visit_decoded_layer(tar, limits, |entry, body| {
            let member = match (entry.kind, entry.link_target) {
                (EntryKind::Symlink, Some(target)) => Member::Link(target.to_owned()),
                (EntryKind::HardLink, Some(target)) => Member::Link(format!("/{target}")),
                (EntryKind::File, _) => {
                    let mut head = Vec::new();
                    let _magic = body.take(4).read_to_end(&mut head)?;
                    if head == b"\x7fELF" {
                        let _rest = body.read_to_end(&mut head)?;
                    }
                    Member::File(head.into())
                }
                _ => return Ok(()),
            };
            let _replaced = members.insert(entry.name.to_owned(), member);
            Ok(())
        })
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        members
    }

    #[test]
    fn an_image_with_extra_binaries_holds_each_of_them_beside_the_entrypoint() {
        let image = &IMAGES["image_mixed"];
        assert_eq!(image.entrypoint, ["/app/hello_rs"]);
        for extra in ["/app/hello_cc", "/app/hello_go"] {
            let bytes = image.file(extra).unwrap_or_else(|| panic!("no {extra}"));
            assert!(bytes.starts_with(b"\x7fELF"), "{extra}");
        }
    }

    #[test]
    fn every_demo_image_holds_the_interpreter_of_the_program_it_starts() {
        let mut dynamic = Vec::new();
        let mut fixed = Vec::new();
        for (name, image) in IMAGES.iter() {
            let name = name.as_str();
            let program = &image.entrypoint[0];
            let bytes = image
                .file(program)
                .unwrap_or_else(|| panic!("{name}: no {program}"));
            let linkage = dx_binfmt::elf_linkage(bytes).expect("an ELF program");
            let Some(interpreter) = linkage.interpreter else {
                assert!(
                    LIBC.iter().all(|libc| image.file(libc).is_none()),
                    "{name} starts a static program and still ships glibc"
                );
                fixed.push(name);
                continue;
            };
            let loader = image
                .file(&interpreter)
                .unwrap_or_else(|| panic!("{name}: no {interpreter}"));
            let loader = dx_binfmt::elf_linkage(loader).expect("an ELF interpreter");
            assert_eq!(loader.machine, linkage.machine, "{name}");
            dynamic.push(name);
        }
        assert_eq!(fixed, ["image_go", "image_static", "image_zig"]);
        assert_eq!(
            dynamic,
            [
                "image",
                "image_aspnet_runtime",
                "image_cc",
                "image_dotnet",
                "image_dotnet_named",
                "image_dotnet_runtime",
                "image_elixir",
                "image_erlang",
                "image_escript",
                "image_java",
                "image_java_runtime",
                "image_lua",
                "image_mixed",
                "image_multi_image_amd64",
                "image_multi_image_arm64",
                "image_node",
                "image_node_runtime",
                "image_perl",
                "image_php",
                "image_py",
                "image_py_runtime",
                "image_ruby",
            ]
        );
    }

    #[test]
    fn every_path_in_the_entrypoint_of_a_demo_image_is_in_the_image() {
        let mut missing = Vec::new();
        for (name, image) in IMAGES.iter() {
            let mut flag = "";
            for word in &image.entrypoint {
                let target = word.strip_prefix('@').unwrap_or(word);
                let found = if !target.starts_with('/') {
                    true
                } else if let Some(dir) = target.strip_suffix("/*") {
                    image.has_dir(dir)
                } else if flag == "--additionalprobingpath" {
                    image.has_dir(target)
                } else {
                    image.file(target).is_some()
                };
                if !found {
                    missing.push(format!("{name}: {target}"));
                }
                flag = word;
            }
        }
        assert_eq!(missing, Vec::<String>::new());
    }

    #[test]
    fn a_demo_image_holds_its_program_once() {
        let mut checked = Vec::new();
        for (name, image) in IMAGES.iter() {
            let name = name.as_str();
            let (program, upstream) = match name {
                "image" | "image_static" => ("hello_rs", "hello_rs_upstream"),
                "image_cc" => ("hello_cc", "hello_cc_upstream"),
                "image_go" => ("hello_go", "hello_go_upstream_/hello_go_upstream"),
                "image_node" => ("hello_node", "hello_node_upstream_/hello_node_upstream"),
                "image_py" | "image_py_runtime" => ("hello_py", "hello_py_upstream"),
                _ => continue,
            };
            let copy = format!("app/{program}");
            assert!(
                matches!(image.members.get(&copy), Some(Member::File(_))),
                "{name}: no file {copy}"
            );
            for runfile in [program, upstream] {
                let runfile =
                    format!("app/{program}.runfiles/_main/deploy/private/image_demo/{runfile}");
                let Some(Member::Link(target)) = image.members.get(&runfile) else {
                    panic!("{name}: {runfile} is not a link");
                };
                let dir = runfile.rsplit_once('/').expect("a directory").0;
                assert_eq!(from_dir(dir, target), copy, "{name}: {runfile}");
            }
            checked.push(name);
        }
        assert_eq!(
            checked,
            [
                "image",
                "image_cc",
                "image_go",
                "image_node",
                "image_py",
                "image_py_runtime",
                "image_static",
            ]
        );
    }

    #[test]
    fn a_launcher_finds_its_descriptor_beside_the_program_of_a_demo_image() {
        for (name, descriptor) in [
            ("image_elixir", "/app/hello_elixir.launch"),
            ("image_erlang", "/app/hello_erlang.launch"),
            ("image_escript", "/app/hello_escript.launch"),
            ("image_lua", "/app/hello_lua.luaentry"),
            ("image_perl", "/app/hello_pl.launch"),
            ("image_php", "/app/hello_php_upstream.launch"),
            ("image_ruby", "/app/hello_rb.launch"),
        ] {
            assert!(
                IMAGES[name].file(descriptor).is_some(),
                "{name}: no {descriptor}"
            );
        }
    }

    #[test]
    fn a_dynamic_rust_binary_on_the_static_base_fails_the_build() {
        let scratch = dx_test_scratch::tempdir("image-runtime");
        let stamp = scratch.path().join("stamp");
        let run = dx_testing::run(
            &env_file("DX_ARCHIVER"),
            &[
                "archiver",
                "--image-check",
                &path_text(&stamp),
                "//pkg:image",
                "/app/hello_rs",
                "--base",
                &format!("static={}", path_text(&env_file("DX_STATIC_BASE"))),
                "--layer",
                &path_text(&env_file("DX_RUST_LAYER")),
            ],
            &[],
        )
        .expect("run archiver");
        assert_exit_code(&run, 1);
        assert_eq!(
            run.stderr,
            "archiver: //pkg:image: /app/hello_rs cannot start in the image\n  \
             base static: the x86_64 ELF interpreter /lib64/ld-linux-x86-64.so.2 of /app/hello_rs is not in the image\n\
             Pick a base that has these files, or link the binary statically.\n"
        );
        assert!(!stamp.exists());
    }
}
