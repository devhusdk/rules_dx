#[cfg(test)]
mod tests {
    use dx_archive::{Entry, EntryKind, Limits};
    use dx_testing::{env_file, env_text};
    use flate2::read::MultiGzDecoder;
    use serde_json::Value;
    use std::ffi::{CStr, CString};
    use std::fs;
    use std::io::{self, Read, Seek as _};
    use std::os::unix::ffi::OsStrExt as _;
    use std::os::unix::fs::{PermissionsExt as _, symlink};
    use std::os::unix::process::CommandExt as _;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output};
    use std::ptr;

    fn json(path: &Path) -> Value {
        let bytes = fs::read(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        serde_json::from_slice(&bytes).expect("JSON")
    }

    fn blob(layout: &Path, descriptor: &Value) -> PathBuf {
        let digest = descriptor["digest"].as_str().expect("digest");
        layout.join("blobs").join(digest.replace(':', "/"))
    }

    fn words(value: &Value) -> Vec<String> {
        value
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .map(|word| word.as_str().expect("a word").to_owned())
                    .collect()
            })
            .unwrap_or_default()
    }

    fn inside(root: &Path, name: &str) -> PathBuf {
        let mut path = root.to_path_buf();
        let mut parts: Vec<String> = name
            .split('/')
            .filter(|piece| !piece.is_empty() && *piece != ".")
            .map(str::to_owned)
            .collect();
        parts.reverse();
        let mut links = 0;
        while let Some(part) = parts.pop() {
            if part == ".." {
                if path != root {
                    let _left = path.pop();
                }
                continue;
            }
            path.push(&part);
            if parts.is_empty() {
                break;
            }
            let Ok(target) = fs::read_link(&path) else {
                continue;
            };
            links += 1;
            assert!(links < 40, "{name}: too many links");
            let _link = path.pop();
            if target.is_absolute() {
                path = root.to_path_buf();
            }
            let target = target.to_str().expect("a UTF-8 link");
            parts.extend(
                target
                    .split('/')
                    .filter(|piece| !piece.is_empty() && *piece != ".")
                    .rev()
                    .map(str::to_owned),
            );
        }
        path
    }

    fn replace(path: &Path) -> io::Result<()> {
        match fs::symlink_metadata(path) {
            Ok(found) if !found.is_dir() => fs::remove_file(path),
            Ok(_) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                path.parent().map_or(Ok(()), fs::create_dir_all)
            }
            Err(error) => Err(error),
        }
    }

    fn unpack_entry(root: &Path, entry: &Entry<'_>, body: &mut dyn Read) -> io::Result<()> {
        let path = inside(root, entry.name);
        match (entry.kind, entry.link_target) {
            (EntryKind::Dir, _) => fs::create_dir_all(path),
            (EntryKind::File, _) => {
                replace(&path)?;
                let _bytes = io::copy(body, &mut fs::File::create(&path)?)?;
                let mode = entry.mode.unwrap_or(0o644) & 0o777;
                fs::set_permissions(&path, fs::Permissions::from_mode(mode | 0o600))
            }
            (EntryKind::Symlink, Some(target)) => {
                replace(&path)?;
                symlink(target, path)
            }
            (EntryKind::HardLink, Some(target)) => {
                replace(&path)?;
                fs::hard_link(inside(root, target), path)
            }
            _ => Ok(()),
        }
    }

    fn unpack(root: &Path, layer: &Path) {
        let mut file = fs::File::open(layer).expect("a layer");
        let mut magic = [0_u8; 2];
        file.read_exact(&mut magic).expect("a layer header");
        file.rewind().expect("the start of a layer");
        let tar: Box<dyn Read> = if magic == [0x1f, 0x8b] {
            Box::new(MultiGzDecoder::new(file))
        } else {
            Box::new(file)
        };
        let limits = Limits {
            max_entries: 1 << 20,
            max_entry_bytes: 1 << 33,
            max_total_bytes: 1 << 33,
        };
        dx_archive::visit_decoded_layer(tar, limits, |entry, body| unpack_entry(root, entry, body))
            .unwrap_or_else(|error| panic!("{}: {error}", layer.display()));
    }

    fn check(result: libc::c_int) -> io::Result<()> {
        if result < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    fn bind(source: &CStr, target: &CStr) -> io::Result<()> {
        // SAFETY: both paths are NUL-terminated strings and a bind mount reads no data argument.
        check(unsafe {
            libc::mount(
                source.as_ptr(),
                target.as_ptr(),
                ptr::null(),
                libc::MS_BIND | libc::MS_REC,
                ptr::null(),
            )
        })
    }

    fn c_path(path: &Path) -> CString {
        CString::new(path.as_os_str().as_bytes()).expect("a path without NUL")
    }

    fn home(root: &Path, user: &str) -> String {
        let name = user.split(':').next().unwrap_or_default();
        let name = if name.is_empty() { "0" } else { name };
        let users = dx_testing::read_if_present(&inside(root, "etc/passwd")).unwrap_or_default();
        users
            .lines()
            .map(|line| line.split(':').collect::<Vec<_>>())
            .find(|fields| fields.first() == Some(&name) || fields.get(2) == Some(&name))
            .and_then(|fields| fields.get(5).map(|dir| (*dir).to_owned()))
            .unwrap_or_else(|| "/".to_owned())
    }

    fn start(root: &Path, entrypoint: &[String], env: &[String], workdir: &str) -> Output {
        for dir in ["proc", "dev", "tmp"] {
            fs::create_dir_all(inside(root, dir)).expect("a mount point");
        }
        let proc_dir = c_path(&inside(root, "proc"));
        let dev_dir = c_path(&inside(root, "dev"));
        let root_dir = c_path(root);
        let workdir = CString::new(workdir).expect("a working directory without NUL");
        // SAFETY: getuid cannot fail and takes no arguments.
        let uid = unsafe { libc::getuid() };
        // SAFETY: getgid cannot fail and takes no arguments.
        let gid = unsafe { libc::getgid() };
        let uid_map = format!("0 {uid} 1").into_bytes();
        let gid_map = format!("0 {gid} 1").into_bytes();
        let mut command = Command::new(&entrypoint[0]);
        let _configured = command.args(&entrypoint[1..]).env_clear().envs(
            env.iter()
                .map(|pair| pair.split_once('=').expect("NAME=VALUE")),
        );
        let enter = move || {
            // SAFETY: unshare takes flags only; the child of fork has one thread.
            check(unsafe {
                libc::unshare(libc::CLONE_NEWUSER | libc::CLONE_NEWNS | libc::CLONE_NEWNET)
            })?;
            fs::write("/proc/self/setgroups", b"deny")?;
            fs::write("/proc/self/uid_map", &uid_map)?;
            fs::write("/proc/self/gid_map", &gid_map)?;
            bind(&root_dir, &root_dir)?;
            bind(c"/proc", &proc_dir)?;
            bind(c"/dev", &dev_dir)?;
            // SAFETY: both paths are NUL-terminated strings.
            check(unsafe { libc::chroot(root_dir.as_ptr()) })?;
            // SAFETY: the path is a NUL-terminated string.
            check(unsafe { libc::chdir(workdir.as_ptr()) })
        };
        // SAFETY: the closure only makes system calls on memory allocated before the fork.
        unsafe {
            let _command = command.pre_exec(enter);
        }
        command
            .output()
            .unwrap_or_else(|error| panic!("start {}: {error}", entrypoint[0]))
    }

    #[test]
    fn the_image_starts_its_program_with_only_its_own_files() {
        let layout = env_file("DX_IMAGE");
        let wanted = env_text("DX_IMAGE_OUTPUT");
        let index = json(&layout.join("index.json"));
        let manifest = json(&blob(&layout, &index["manifests"][0]));
        let config = json(&blob(&layout, &manifest["config"]));
        let scratch = dx_test_scratch::tempdir("image-start");
        let root = scratch.path().join("root");
        fs::create_dir_all(&root).expect("the root directory");
        for layer in manifest["layers"].as_array().expect("layers") {
            unpack(&root, &blob(&layout, layer));
        }
        assert!(
            fs::symlink_metadata(inside(&root, "bin/sh")).is_err(),
            "the image has a shell, so a shell script would start in it"
        );
        let mut entrypoint = words(&config["config"]["Entrypoint"]);
        entrypoint.extend(words(&config["config"]["Cmd"]));
        let workdir = config["config"]["WorkingDir"].as_str().unwrap_or_default();
        let user = config["config"]["User"].as_str().unwrap_or_default();
        let mut env = words(&config["config"]["Env"]);
        if !env.iter().any(|pair| pair.starts_with("HOME=")) {
            env.push(format!("HOME={}", home(&root, user)));
        }
        let output = start(
            &root,
            &entrypoint,
            &env,
            if workdir.is_empty() { "/" } else { workdir },
        );
        let printed = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            output.status.success() && printed.contains(&wanted),
            "{}\n{printed}",
            output.status
        );
    }
}
