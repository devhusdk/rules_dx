#[cfg(test)]
mod tests {
    use core::iter;
    use core::time::Duration;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::thread;
    use std::time::SystemTime;

    use dx_shim::fetch::{self, ChecksumSource, Request};
    use release_server::{self, Reply, Server, leftovers};

    const VERSION: &str = "1.2.3";
    const ASSET: &str = "dx-linux-x86_64";

    fn install(url: &str, dest: &Path, checksum: &ChecksumSource) -> Result<PathBuf, String> {
        fetch::install(&Request::new(VERSION, ASSET, url, dest, checksum))
            .map_err(|error| error.to_string())
    }

    fn ensure(url: &str, dest: &Path) -> Result<PathBuf, String> {
        fetch::ensure(&Request::new(
            VERSION,
            ASSET,
            url,
            dest,
            &ChecksumSource::Sidecar,
        ))
        .map_err(|error| error.to_string())
    }

    fn ensure_pinned(url: &str, dest: &Path, body: &[u8]) -> Result<PathBuf, String> {
        fetch::ensure(&Request::new(
            VERSION,
            ASSET,
            url,
            dest,
            &ChecksumSource::Pinned(dx_digest::sha256_hex(body)),
        ))
        .map_err(|error| error.to_string())
    }

    fn seed(dest: &Path, body: &[u8], stamp: Option<&[u8]>) {
        fs::create_dir_all(dest.parent().expect("dir")).expect("mkdir");
        fs::write(dest, body).expect("seed");
        if let Some(stamped) = stamp {
            fs::write(
                fetch::stamp_path(dest),
                format!("{}\n", dx_digest::sha256_hex(stamped)),
            )
            .expect("stamp");
        }
    }

    fn stamp(dest: &Path) -> String {
        fs::read_to_string(fetch::stamp_path(dest)).expect("stamp")
    }

    fn dest(cache: &dx_test_scratch::TempDir) -> PathBuf {
        cache.path().join("bin").join(VERSION).join(ASSET)
    }

    #[test]
    fn good_binary_installs() {
        let server = Server::start().expect("server");
        server.release(VERSION, ASSET, b"binary", b"binary");
        let cache = dx_test_scratch::scratch("dx-shim-fetch-").expect("tempdir");
        let dest = dest(&cache);
        let url = server.url(VERSION, ASSET);
        assert_eq!(
            install(&url, &dest, &ChecksumSource::Sidecar).expect("installs"),
            dest
        );
        assert_eq!(fs::read(&dest).expect("read"), b"binary");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = fs::metadata(&dest).expect("meta").permissions().mode();
            assert_eq!(mode & 0o777, 0o755);
        }
        assert_eq!(leftovers(dest.parent().expect("dir")), Vec::<String>::new());
    }

    #[test]
    fn uppercase_sidecar_is_accepted() {
        let server = Server::start().expect("server");
        server.route(&format!("/v{VERSION}/{ASSET}"), Reply::Ok(b"bin".to_vec()));
        server.route(
            &format!("/v{VERSION}/{ASSET}.sha256"),
            Reply::Ok(dx_digest::sha256_hex(b"bin").to_uppercase().into_bytes()),
        );
        let cache = dx_test_scratch::scratch("dx-shim-fetch-").expect("tempdir");
        let dest = dest(&cache);
        let _installed = install(&server.url(VERSION, ASSET), &dest, &ChecksumSource::Sidecar)
            .expect("installs");
    }

    #[test]
    fn wrong_sidecar_is_refused_and_leaves_nothing() {
        let server = Server::start().expect("server");
        server.release(VERSION, ASSET, b"evil", b"binary");
        let cache = dx_test_scratch::scratch("dx-shim-fetch-").expect("tempdir");
        let dest = dest(&cache);
        let url = server.url(VERSION, ASSET);
        let err = install(&url, &dest, &ChecksumSource::Sidecar).expect_err("refused");
        assert!(
            err.starts_with(&format!("dx: sha256 mismatch for {url}: want '")),
            "{err}"
        );
        assert!(err.contains("refusing to run it"), "{err}");
        assert!(!dest.exists());
        assert_eq!(leftovers(dest.parent().expect("dir")), Vec::<String>::new());
    }

    #[test]
    fn garbage_sidecar_is_refused() {
        let server = Server::start().expect("server");
        server.route(&format!("/v{VERSION}/{ASSET}"), Reply::Ok(b"bin".to_vec()));
        server.route(
            &format!("/v{VERSION}/{ASSET}.sha256"),
            Reply::Ok(b"not-a-hash dx\n".to_vec()),
        );
        let cache = dx_test_scratch::scratch("dx-shim-fetch-").expect("tempdir");
        let dest = dest(&cache);
        let url = server.url(VERSION, ASSET);
        let err = install(&url, &dest, &ChecksumSource::Sidecar).expect_err("refused");
        assert!(
            err.contains(&format!("{url}.sha256")) && err.contains("no sha256"),
            "{err}"
        );
        assert_eq!(server.hits(), 1, "binary must not be requested");
        assert!(!dest.exists());
    }

    #[test]
    fn oversized_sidecar_is_refused() {
        let server = Server::start().expect("server");
        server.route(&format!("/v{VERSION}/{ASSET}"), Reply::Ok(b"bin".to_vec()));
        let mut big = dx_digest::sha256_hex(b"bin").into_bytes();
        big.resize(64 * 1024, b' ');
        server.route(&format!("/v{VERSION}/{ASSET}.sha256"), Reply::Ok(big));
        let cache = dx_test_scratch::scratch("dx-shim-fetch-").expect("tempdir");
        let dest = dest(&cache);
        let _refusal = install(&server.url(VERSION, ASSET), &dest, &ChecksumSource::Sidecar)
            .expect_err("refused");
        assert!(!dest.exists());
    }

    #[test]
    fn pinned_hash_is_used_without_the_sidecar() {
        let server = Server::start().expect("server");
        server.release(VERSION, ASSET, b"binary", b"other");
        let cache = dx_test_scratch::scratch("dx-shim-fetch-").expect("tempdir");
        let url = server.url(VERSION, ASSET);
        let pinned = ChecksumSource::Pinned(dx_digest::sha256_hex(b"binary"));
        let _installed =
            install(&url, &dest(&cache), &pinned).expect("pinned wins over the sidecar");
        let other = dx_test_scratch::scratch("dx-shim-fetch-").expect("tempdir");
        let wrong = ChecksumSource::Pinned(dx_digest::sha256_hex(b"nope"));
        let _mismatch = install(&url, &dest(&other), &wrong).expect_err("pinned mismatch");
        let hits = server.hits();
        let _refusal = install(&url, &dest(&other), &ChecksumSource::Pinned("short".into()))
            .expect_err("bad pin");
        assert_eq!(server.hits(), hits, "bad pin must not request the binary");
        assert!(!dest(&other).exists());
    }

    #[test]
    fn truncated_body_is_refused() {
        let server = Server::start().expect("server");
        server.route(
            &format!("/v{VERSION}/{ASSET}"),
            Reply::Truncated(b"bin".to_vec(), 1000),
        );
        server.route(
            &format!("/v{VERSION}/{ASSET}.sha256"),
            Reply::Ok(dx_digest::sha256_hex(b"bin").into_bytes()),
        );
        let cache = dx_test_scratch::scratch("dx-shim-fetch-").expect("tempdir");
        let dest = dest(&cache);
        let url = server.url(VERSION, ASSET);
        let err = install(&url, &dest, &ChecksumSource::Sidecar).expect_err("truncated");
        assert!(
            err.starts_with(&format!("dx: download failed for dx {VERSION}: {url}")),
            "{err}"
        );
        assert!(!dest.exists());
        assert_eq!(leftovers(dest.parent().expect("dir")), Vec::<String>::new());
    }

    #[test]
    fn not_found_names_version_and_url() {
        let server = Server::start().expect("server");
        let cache = dx_test_scratch::scratch("dx-shim-fetch-").expect("tempdir");
        let url = server.url(VERSION, ASSET);
        let err = install(&url, &dest(&cache), &ChecksumSource::Sidecar).expect_err("404");
        assert!(
            err.contains(VERSION)
                && err.contains(ASSET)
                && err.contains("404")
                && err.contains(&format!("{url}.sha256")),
            "{err}"
        );
    }

    #[test]
    fn offline_names_the_version_url_and_no_fallback() {
        let cache = dx_test_scratch::scratch("dx-shim-fetch-").expect("tempdir");
        let url = format!(
            "{}/v{VERSION}/{ASSET}",
            release_server::dead_base().expect("dead base")
        );
        let err = ensure(&url, &dest(&cache)).expect_err("refused");
        assert!(
            err.starts_with(&format!(
                "dx: download failed for dx {VERSION}: {url}.sha256: "
            )),
            "{err}"
        );
        assert!(
            err.contains("; no other dx version runs instead; check network and proxy settings"),
            "{err}"
        );
    }

    #[test]
    fn cached_binary_needs_no_network() {
        let cache = dx_test_scratch::scratch("dx-shim-fetch-").expect("tempdir");
        let dest = dest(&cache);
        fs::create_dir_all(dest.parent().expect("dir")).expect("mkdir");
        fs::write(&dest, b"cached").expect("seed");
        let url = format!(
            "{}/v{VERSION}/{ASSET}",
            release_server::dead_base().expect("dead base")
        );
        assert_eq!(ensure(&url, &dest).expect("cached"), dest);
    }

    #[test]
    fn cached_binary_with_other_pinned_hash_is_refetched() {
        let server = Server::start().expect("server");
        server.release(VERSION, ASSET, b"new", b"new");
        let cache = dx_test_scratch::scratch("dx-shim-fetch-").expect("tempdir");
        let dest = dest(&cache);
        seed(&dest, b"old", Some(b"old"));
        let url = server.url(VERSION, ASSET);
        assert_eq!(ensure_pinned(&url, &dest, b"new").expect("refetched"), dest);
        assert_eq!(fs::read(&dest).expect("read"), b"new");
        assert_eq!(stamp(&dest), format!("{}\n", dx_digest::sha256_hex(b"new")));
    }

    #[test]
    fn cached_binary_without_stamp_is_verified_once() {
        let cache = dx_test_scratch::scratch("dx-shim-fetch-").expect("tempdir");
        let dest = dest(&cache);
        seed(&dest, b"cached", None);
        let url = format!(
            "{}/v{VERSION}/{ASSET}",
            release_server::dead_base().expect("dead base")
        );
        assert_eq!(ensure_pinned(&url, &dest, b"cached").expect("hashed"), dest);
        assert_eq!(
            stamp(&dest),
            format!("{}\n", dx_digest::sha256_hex(b"cached"))
        );
        assert_eq!(
            ensure_pinned(&url, &dest, b"cached").expect("stamped"),
            dest
        );
    }

    #[test]
    fn cached_binary_without_stamp_that_differs_is_refetched() {
        let server = Server::start().expect("server");
        server.release(VERSION, ASSET, b"new", b"new");
        let cache = dx_test_scratch::scratch("dx-shim-fetch-").expect("tempdir");
        let dest = dest(&cache);
        seed(&dest, b"corrupt", None);
        let _refetched =
            ensure_pinned(&server.url(VERSION, ASSET), &dest, b"new").expect("refetched");
        assert_eq!(fs::read(&dest).expect("read"), b"new");
    }

    #[test]
    fn stale_cached_binary_fails_closed_when_the_download_fails() {
        let cache = dx_test_scratch::scratch("dx-shim-fetch-").expect("tempdir");
        let dest = dest(&cache);
        seed(&dest, b"old", Some(b"old"));
        let url = format!(
            "{}/v{VERSION}/{ASSET}",
            release_server::dead_base().expect("dead base")
        );
        let err = ensure_pinned(&url, &dest, b"new").expect_err("old binary must not run");
        assert!(
            err.starts_with(&format!("dx: download failed for dx {VERSION}: {url}: ")),
            "{err}"
        );
        assert!(!fetch::cached(
            &dest,
            Some(&ChecksumSource::Pinned(dx_digest::sha256_hex(b"new")))
        ));
    }

    #[test]
    fn concurrent_installs_leave_one_file() {
        let server = Server::start().expect("server");
        let body = vec![7u8; 4 * 1024 * 1024];
        server.release(VERSION, ASSET, &body, &body);
        let cache = dx_test_scratch::scratch("dx-shim-fetch-").expect("tempdir");
        let dest = dest(&cache);
        let url = server.url(VERSION, ASSET);
        thread::scope(|scope| {
            let handles: Vec<_> = iter::repeat_with(|| {
                scope.spawn(|| install(&url, &dest, &ChecksumSource::Sidecar))
            })
            .take(8)
            .collect();
            for handle in handles {
                let _installed = handle.join().expect("join").expect("installs");
            }
        });
        assert_eq!(fs::read(&dest).expect("read"), body);
        let dir = dest.parent().expect("dir");
        assert_eq!(leftovers(dir), Vec::<String>::new());
        assert_eq!(names(dir), [ASSET.to_owned(), format!("{ASSET}.sha256")]);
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
        server.release(VERSION, ASSET, b"binary", b"binary");
        let cache = dx_test_scratch::scratch("dx-shim-fetch-").expect("tempdir");
        let dest = dest(&cache);
        let dir = dest.parent().expect("dir");
        fs::create_dir_all(dir).expect("mkdir");
        fs::set_permissions(dir, fs::Permissions::from_mode(0o555)).expect("chmod");
        if fs::write(dir.join("probe"), b"").is_ok() {
            return;
        }
        let err = install(&server.url(VERSION, ASSET), &dest, &ChecksumSource::Sidecar)
            .expect_err("read-only");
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
        server.release(VERSION, ASSET, b"binary", b"binary");
        let cache = dx_test_scratch::scratch("dx-shim-fetch-").expect("tempdir");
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
        let _installed = install(&server.url(VERSION, ASSET), &dest, &ChecksumSource::Sidecar)
            .expect("installs");
        assert!(!old.exists());
        assert!(fresh.exists());
        assert!(other.exists());
    }
}
