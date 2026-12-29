#[cfg(test)]
mod tests {

    use ansible_lock::{Ansible, parse_requirements};
    use dx_lock::{Error, Outcome, Spec};
    use dx_lock_testing::FixtureFetch;
    use std::path::Path;

    const MANIFEST: &str = "---
# Versions are exact.
collections:
  - name: dxtest.tiny
    version: 1.0.0
  - name: \"dxtest.other\"
    version: '2.0.0'
";

    fn assert_refused(text: &str) {
        let refusal = parse_requirements(text).unwrap_err();
        assert_ne!(format!("{refusal:?}"), "");
    }

    fn archives() -> FixtureFetch {
        FixtureFetch::new(&[
            ("/dxtest-tiny-1.0.0.tar.gz", "TINY"),
            ("/dxtest-other-2.0.0.tar.gz", "OTHER"),
        ])
    }

    fn lock(dir: &Path, archives: &FixtureFetch) -> Result<Outcome, Error> {
        let hub = dx_families::hub("ansible").expect("ansible is registered");
        dx_lock_testing::lock(&Spec::from(hub), dir, &Ansible, archives)
    }

    #[test]
    fn pinned_collections_write_the_golden_lock() {
        let hub = dx_families::hub("ansible").expect("ansible is registered");
        let dir = dx_lock_testing::dir_with(&[(&hub.manifest, MANIFEST)]);
        let archives = archives();
        assert_eq!(lock(dir.path(), &archives), Ok(Outcome::Written));
        assert_eq!(archives.asked().len(), 2);
        dx_lock_testing::assert_golden(
            "GOLDEN",
            &dir.path().join(hub.lock.as_deref().expect("lock")),
            "ansible/private/tools/lock/testdata/golden.lock.json",
        );
    }

    #[test]
    fn a_fresh_lock_downloads_nothing() {
        let hub = dx_families::hub("ansible").expect("ansible is registered");
        let dir = dx_lock_testing::dir_with(&[(&hub.manifest, MANIFEST)]);
        assert_eq!(lock(dir.path(), &archives()), Ok(Outcome::Written));
        let archives = archives();
        assert_eq!(lock(dir.path(), &archives), Ok(Outcome::Fresh));
        assert_eq!(archives.asked().len(), 0usize);
    }

    #[test]
    fn an_entry_that_is_not_pinned_is_refused() {
        assert_refused("collections:\n  - name: dxtest.tiny\n");
        assert_refused("collections:\n  - name: dxtest.tiny\n    version: '>=1.0'\n");
        assert_refused("collections:\n  - name: Tiny\n    version: 1.0.0\n");
        assert_refused("collections:\n  - name: dxtest.tiny\n    source: x\n");
        assert_refused("collections: []\n");
        assert_refused("collections: [{name: a.b, version: 1.0.0}]\n");
        assert_refused(
            "collections:\n  - name: a.b\n    version: 1\n  - name: a.b\n    version: 2\n",
        );
    }

    #[test]
    fn a_byte_order_mark_and_an_empty_roles_list_are_read() {
        let text =
            "\u{feff}---\r\nroles: []\r\ncollections:\r\n- name: a.b\r\n  version: 1.0.0\r\n";
        assert_eq!(
            parse_requirements(text).expect("requirements"),
            [("a.b".to_owned(), "1.0.0".to_owned())]
        );
    }
}
