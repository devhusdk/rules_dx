#[cfg(test)]
mod tests {
    use core::iter;
    use core::time::Duration;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::thread;
    use std::time::SystemTime;

    use dx_shim::fetch::{self, Request};
    use release_server::{self, Reply, Server};

    const VERSION: &str = "1.2.3";
    const ASSET: &str = "dx-linux-x86_64";

    fn install(url: &str, dest: &Path, want: &[u8]) -> Result<PathBuf, String> {
        let sha256 = dx_digest::sha256_hex(want);
        fetch::install(&Request::new(VERSION, ASSET, url, dest, &sha256))
            .map_err(|error| error.to_string())
    }

    fn cached(dest: &Path, want: &[u8]) -> Result<bool, String> {
        fetch::cached(dest, &dx_digest::sha256_hex(want)).map_err(|error| error.to_string())
    }

    fn installed(cache: &dx_test_scratch::TempDir, body: &[u8]) -> PathBuf {
        let server = Server::start().expect("server");
        server.release(VERSION, ASSET, body).expect("release");
        install(&server.url(VERSION, ASSET), &dest(cache), body).expect("installs")
    }

    fn seed(dest: &Path, body: &[u8]) {
        fs::create_dir_all(dest.parent().expect("dir")).expect("mkdir");
        fs::write(dest, body).expect("seed");
    }

    fn assert_refused(dest: &Path, want: &[u8], got: &[u8]) {
        let err = cached(dest, want).expect_err("refused");
        for part in [
            format!("dx: refusing to run {}: ", dest.display()),
            format!("want sha256 {}", dx_digest::sha256_hex(want)),
            format!("got {}", dx_digest::sha256_hex(got)),
        ] {
            assert!(err.contains(&part), "{part}: {err}");
        }
    }

    fn dest(cache: &dx_test_scratch::TempDir) -> PathBuf {
        cache.path().join("bin").join(VERSION).join(ASSET)
    }

    #[test]
    fn good_binary_installs() {
        let server = Server::start().expect("server");
        server.release(VERSION, ASSET, b"binary").expect("release");
        let cache = dx_test_scratch::tempdir("dx-shim-fetch-");
        let dest = dest(&cache);
        let url = server.url(VERSION, ASSET);
        assert_eq!(install(&url, &dest, b"binary").expect("installs"), dest);
        assert_eq!(fs::read(&dest).expect("read"), b"binary");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = fs::metadata(&dest).expect("meta").permissions().mode();
            assert_eq!(mode & 0o777, 0o755);
        }
        assert_eq!(
            names(dest.parent().expect("dir")),
            [ASSET.to_owned(), format!("{ASSET}.sha256")]
        );
    }

    #[test]
    fn another_binary_is_refused_and_leaves_nothing() {
        let server = Server::start().expect("server");
        server.release(VERSION, ASSET, b"evil").expect("release");
        let cache = dx_test_scratch::tempdir("dx-shim-fetch-");
        let dest = dest(&cache);
        let url = server.url(VERSION, ASSET);
        let err = install(&url, &dest, b"binary").expect_err("refused");
        assert!(
            err.starts_with(&format!(
                "dx: refusing to run the download from {url}: want sha256 {}, got {}; ",
                dx_digest::sha256_hex(b"binary"),
                dx_digest::sha256_hex(b"evil")
            )),
            "{err}"
        );
        assert_eq!(names(dest.parent().expect("dir")), Vec::<String>::new());
        assert!(!cached(&dest, b"binary").expect("not cached"));
    }

    #[test]
    fn windows_binary_comes_out_of_a_zip() {
        const WINDOWS: &str = "dx-windows-x86_64";
        let server = Server::start().expect("server");
        server
            .release(VERSION, WINDOWS, b"binary")
            .expect("release");
        let cache = dx_test_scratch::tempdir("dx-shim-fetch-");
        let dest = cache.path().join("bin").join(VERSION).join("dx.exe");
        let url = server.url(VERSION, WINDOWS);
        assert!(url.ends_with("/dx-windows-x86_64.zip"), "{url}");
        let sha256 = dx_digest::sha256_hex(b"binary");
        let request = Request::new(VERSION, WINDOWS, &url, &dest, &sha256);
        let _installed = fetch::install(&request).expect("installs");
        assert_eq!(fs::read(&dest).expect("read"), b"binary");
    }

    #[test]
    fn an_archive_without_the_binary_leaves_nothing() {
        let server = Server::start().expect("server");
        server
            .release_member(VERSION, ASSET, "other", b"binary")
            .expect("release");
        let cache = dx_test_scratch::tempdir("dx-shim-fetch-");
        let dest = dest(&cache);
        let url = server.url(VERSION, ASSET);
        let err = install(&url, &dest, b"binary").expect_err("refused");
        assert!(
            err.starts_with(&format!(
                "dx: cannot unpack the download from {url}: no file dx in the archive; "
            )),
            "{err}"
        );
        assert_eq!(names(dest.parent().expect("dir")), Vec::<String>::new());
    }

    #[test]
    fn a_body_that_is_no_archive_is_refused() {
        let server = Server::start().expect("server");
        server.route(
            &format!("/v{VERSION}/{ASSET}.tar.gz"),
            Reply::Ok(b"binary".to_vec()),
        );
        let cache = dx_test_scratch::tempdir("dx-shim-fetch-");
        let dest = dest(&cache);
        let url = server.url(VERSION, ASSET);
        let err = install(&url, &dest, b"binary").expect_err("refused");
        assert!(
            err.starts_with(&format!("dx: cannot unpack the download from {url}: ")),
            "{err}"
        );
        assert_eq!(names(dest.parent().expect("dir")), Vec::<String>::new());
    }

    #[test]
    fn truncated_body_is_refused() {
        let server = Server::start().expect("server");
        server.route(
            &format!("/v{VERSION}/{ASSET}.tar.gz"),
            Reply::Truncated(b"bin".to_vec(), 1000),
        );
        let cache = dx_test_scratch::tempdir("dx-shim-fetch-");
        let dest = dest(&cache);
        let url = server.url(VERSION, ASSET);
        let err = install(&url, &dest, b"bin").expect_err("truncated");
        assert!(
            err.starts_with(&format!("dx: download failed for dx {VERSION}: {url}")),
            "{err}"
        );
        assert_eq!(names(dest.parent().expect("dir")), Vec::<String>::new());
    }

    #[test]
    fn not_found_names_version_and_url() {
        let server = Server::start().expect("server");
        let cache = dx_test_scratch::tempdir("dx-shim-fetch-");
        let url = server.url(VERSION, ASSET);
        let err = install(&url, &dest(&cache), b"binary").expect_err("404");
        assert!(
            err.contains(VERSION)
                && err.contains(ASSET)
                && err.contains("404")
                && err.contains(&url),
            "{err}"
        );
    }

    #[test]
    fn offline_names_the_version_url_and_no_fallback() {
        let cache = dx_test_scratch::tempdir("dx-shim-fetch-");
        let url = format!(
            "{}/v{VERSION}/{ASSET}.tar.gz",
            release_server::dead_base().expect("dead base")
        );
        let err = install(&url, &dest(&cache), b"binary").expect_err("refused");
        assert!(
            err.starts_with(&format!("dx: download failed for dx {VERSION}: {url}: ")),
            "{err}"
        );
        assert!(
            err.contains("; no other dx version runs instead; check network and proxy settings"),
            "{err}"
        );
    }

    #[test]
    fn an_installed_binary_is_cached() {
        let cache = dx_test_scratch::tempdir("dx-shim-fetch-");
        assert!(!cached(&dest(&cache), b"binary").expect("absent"));
        let dest = installed(&cache, b"binary");
        assert!(cached(&dest, b"binary").expect("cached"));
    }

    #[test]
    fn a_binary_that_changed_after_it_was_cached_is_refused() {
        let cache = dx_test_scratch::tempdir("dx-shim-fetch-");
        let dest = installed(&cache, b"binary");
        dx_test_scratch::settle_tree(cache.path()).expect("settle");
        assert!(cached(&dest, b"binary").expect("cached"));
        fs::write(&dest, b"yranib").expect("change");
        assert_refused(&dest, b"binary", b"yranib");
        assert_refused(&dest, b"binary", b"yranib");
        assert_eq!(fs::read(&dest).expect("read"), b"yranib");
    }

    #[test]
    fn a_cached_binary_with_another_pin_is_refused() {
        let cache = dx_test_scratch::tempdir("dx-shim-fetch-");
        let dest = installed(&cache, b"old");
        assert_refused(&dest, b"new", b"old");
        assert!(cached(&dest, b"old").expect("cached"));
    }

    #[test]
    fn a_binary_without_a_stamp_is_checked_and_stamped() {
        let cache = dx_test_scratch::tempdir("dx-shim-fetch-");
        let dest = dest(&cache);
        seed(&dest, b"corrupt");
        assert_refused(&dest, b"binary", b"corrupt");
        assert!(!fetch::stamp_path(&dest).exists());
        seed(&dest, b"binary");
        assert!(cached(&dest, b"binary").expect("hashed"));
        assert!(fetch::stamp_path(&dest).exists());
    }

    #[test]
    fn an_unchanged_binary_is_not_hashed_again() {
        let cache = dx_test_scratch::tempdir("dx-shim-fetch-");
        let dest = installed(&cache, b"binary");
        let path = fetch::stamp_path(&dest);
        let stamp = fs::read_to_string(&path).expect("stamp").replace(
            &dx_digest::sha256_hex(b"binary"),
            &dx_digest::sha256_hex(b"other"),
        );
        fs::write(&path, stamp).expect("stamp");
        assert!(cached(&dest, b"other").expect("the stamp answers"));
    }

    #[test]
    fn a_stamp_of_another_file_does_not_vouch_for_the_binary() {
        let cache = dx_test_scratch::tempdir("dx-shim-fetch-");
        let dest = installed(&cache, b"binary");
        let other = cache.path().join("other");
        fs::write(&other, b"yranib").expect("other");
        fs::rename(&other, &dest).expect("replace");
        assert_refused(&dest, b"binary", b"yranib");
    }

    #[test]
    fn concurrent_installs_leave_one_file() {
        let server = Server::start().expect("server");
        let body = vec![7u8; 4 * 1024 * 1024];
        server.release(VERSION, ASSET, &body).expect("release");
        let cache = dx_test_scratch::tempdir("dx-shim-fetch-");
        let dest = dest(&cache);
        let url = server.url(VERSION, ASSET);
        thread::scope(|scope| {
            let handles: Vec<_> = iter::repeat_with(|| scope.spawn(|| install(&url, &dest, &body)))
                .take(8)
                .collect();
            for handle in handles {
                let _installed = handle.join().expect("join").expect("installs");
            }
        });
        assert_eq!(fs::read(&dest).expect("read"), body);
        assert_eq!(
            names(dest.parent().expect("dir")),
            [ASSET.to_owned(), format!("{ASSET}.sha256")]
        );
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .expect("dir")
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[cfg(unix)]
    #[test]
    fn read_only_cache_names_the_path() {
        use std::os::unix::fs::PermissionsExt as _;
        let server = Server::start().expect("server");
        server.release(VERSION, ASSET, b"binary").expect("release");
        let cache = dx_test_scratch::tempdir("dx-shim-fetch-");
        let dest = dest(&cache);
        let dir = dest.parent().expect("dir");
        fs::create_dir_all(dir).expect("mkdir");
        fs::set_permissions(dir, fs::Permissions::from_mode(0o555)).expect("chmod");
        dx_test_scratch::obey_permissions();
        let err = install(&server.url(VERSION, ASSET), &dest, b"binary").expect_err("read-only");
        fs::set_permissions(dir, fs::Permissions::from_mode(0o755)).expect("chmod");
        assert!(
            err.starts_with(&format!(
                "dx: cannot write the dx cache at {}: ",
                dir.display()
            )),
            "{err}"
        );
    }

    #[test]
    fn old_staging_files_are_swept_and_fresh_ones_kept() {
        let server = Server::start().expect("server");
        server.release(VERSION, ASSET, b"binary").expect("release");
        let cache = dx_test_scratch::tempdir("dx-shim-fetch-");
        let dest = dest(&cache);
        let dir = dest.parent().expect("dir");
        fs::create_dir_all(dir).expect("mkdir");
        let old = dir.join(format!(".{ASSET}.abc123.tmp"));
        let fresh = dir.join(format!(".{ASSET}.def456.tmp"));
        let other = dir.join(".dx-other.abc123.tmp");
        for path in [&old, &fresh, &other] {
            fs::write(path, b"partial").expect("write");
        }
        let two_hours_ago = SystemTime::now() - Duration::from_hours(2);
        for path in [&old, &other] {
            fs::File::options()
                .write(true)
                .open(path)
                .and_then(|file| file.set_modified(two_hours_ago))
                .expect("age");
        }
        let _installed = install(&server.url(VERSION, ASSET), &dest, b"binary").expect("installs");
        assert!(!old.exists());
        assert!(fresh.exists());
        assert!(other.exists());
    }
}
