use super::*;

struct Pooled {
    _scratch: dx_test_scratch::TempDir,
    pool: PathBuf,
    slot: PathBuf,
    other: PathBuf,
}

fn pooled() -> Pooled {
    let scratch = dx_test_scratch::tempdir("dx-quality-set-");
    let root = fs::canonicalize(scratch.path()).expect("canonical");
    let main = root.join("repo");
    let pool = root.join("pool");
    fs::create_dir_all(&main).expect("main");
    fs::create_dir_all(dx_path::state::dx_dir(&pool)).expect("pool");
    fs::write(
        dx_path::state::dx_dir(&pool).join("repo"),
        main.to_string_lossy().as_bytes(),
    )
    .expect("marker");
    let (slot, other) = (pool.join("4"), pool.join("5"));
    for checkout in [&slot, &other] {
        fs::create_dir_all(dx_path::state::local_dir(checkout)).expect("local");
    }
    Pooled {
        _scratch: scratch,
        pool,
        slot,
        other,
    }
}

fn carried(workspace: &Path) -> Option<String> {
    let mut invocation = dx_plan::args::parse(&["check"]).expect("parse");
    carry_remembered(&mut invocation, workspace);
    invocation
        .raw_bazel_options()
        .iter()
        .find_map(|arg| arg.strip_prefix(&prefix()).map(str::to_owned))
}

fn known() -> Vec<String> {
    bundles(&[Command::Format, Command::Lint, Command::Typecheck], None).families
}

fn built(workspace: &Path, families: &str) {
    remember(workspace, &[format!("{}{families}", prefix())]);
}

#[test]
fn a_fresh_slot_carries_the_set_another_slot_of_its_pool_built() {
    let pooled = pooled();
    assert_eq!(carried(&pooled.slot), None);
    let families = known().join(",");
    built(&pooled.other, &families);
    assert_eq!(carried(&pooled.slot), Some(families.clone()));
    assert_eq!(read_set(&path(&pooled.pool)), Some(families));
}

#[test]
fn a_slot_keeps_the_pool_set_it_adopted_when_another_slot_builds_again() {
    let pooled = pooled();
    let known = known();
    let (first, later) = (known[0].clone(), known[1..].join(","));
    built(&pooled.other, &first);
    assert_eq!(carried(&pooled.slot), Some(first.clone()));
    built(&pooled.other, &later);
    assert_eq!(carried(&pooled.slot), Some(first.clone()));
    assert_eq!(read_set(&path(&pooled.slot)), Some(first));
}

#[test]
fn a_slot_keeps_carrying_its_own_set_over_the_pool_set() {
    let pooled = pooled();
    let known = known();
    let (own, pool) = (known[0].clone(), known[1..].join(","));
    built(&pooled.slot, &own);
    built(&pooled.other, &pool);
    assert_eq!(carried(&pooled.slot), Some(own));
}

#[test]
fn a_pool_set_naming_a_family_this_dx_does_not_ship_is_not_carried() {
    let pooled = pooled();
    let families = format!("{},not-a-family", known()[0]);
    built(&pooled.other, &families);
    assert_eq!(carried(&pooled.slot), None);
    assert_eq!(read_set(&path(&pooled.slot)), None);
}
