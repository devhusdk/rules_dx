use dx_testing_artifacts::macho::unresolved_loads;
use std::path::{Path, PathBuf};

const TOOLS: [&str; 7] = [
    "bin/lrelease",
    "bin/qmlformat",
    "bin/qmllint",
    "libexec/moc",
    "libexec/qmltyperegistrar",
    "libexec/rcc",
    "libexec/uic",
];

fn walk(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("read runfiles").flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk(&path, found);
        } else {
            found.push(path);
        }
    }
}

#[test]
fn tool_dylibs_are_runfiles_inputs() {
    let root = PathBuf::from(std::env::var_os("RUNFILES_DIR").expect("RUNFILES_DIR"));
    let mut files = Vec::new();
    walk(&root, &mut files);
    let mut images: Vec<PathBuf> = TOOLS
        .iter()
        .map(|tool| {
            files
                .iter()
                .find(|path| path.ends_with(tool))
                .unwrap_or_else(|| panic!("{tool} is not in the runfiles"))
                .clone()
        })
        .collect();
    images.extend(
        files
            .iter()
            .filter(|path| {
                path.extension().is_some_and(|ext| ext == "dylib")
                    && path.components().any(|part| part.as_os_str() == "plugins")
            })
            .cloned(),
    );
    assert_eq!(unresolved_loads(images), Vec::<String>::new());
}
