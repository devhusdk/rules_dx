use super::ansible_collections_roots;

#[test]
fn roots_are_sorted_unique_and_include_the_scratch_root() {
    let roots = ansible_collections_roots([
        "z/ansible_collections/a/b/x",
        "ansible_collections/c/d/y",
        "z/ansible_collections/a/b/y",
        "cfg/.ansible-lint",
    ])
    .expect("roots");
    assert_eq!(roots, ["", "z"]);
}

#[test]
fn the_same_collection_under_two_roots_is_rejected() {
    let err = ansible_collections_roots([
        "a/ansible_collections/x/y/f",
        "b/ansible_collections/x/y/f",
    ])
    .expect_err("duplicate");
    assert!(err.contains("x.y"), "{err}");
}
