use crate::module_path::module_path;
use std::path::{Path, PathBuf};

#[test]
fn a_module_is_imported_by_the_name_it_declares() {
    for (file, source, path) in [
        ("src/a.d", "module a;", "a.d"),
        ("src/a.d", "module b.c;\nimport d;", "b/c.d"),
        ("src/a.di", "module b . c ;", "b/c.di"),
        ("src/a.d", "module b./* x */c // y\n;", "b/c.d"),
        ("src/a.d", "int modules;\nmodule b;", "a.d"),
        ("src/a.d", "import b;", "a.d"),
        ("src/a.d", "", "a.d"),
        ("src/a.d", "\u{feff}module b;", "b.d"),
        ("src/a.d", "#!/usr/bin/env rdmd\nmodule b;", "b.d"),
        ("src/a.d", "// module x;\r\nmodule b;", "b.d"),
        ("src/a.d", "/** module x; */ module b;", "b.d"),
        (
            "src/a.d",
            "/+ /+ module x; +/ module y; +/ module b;",
            "b.d",
        ),
        ("src/a.d", "/+/ module x; +/ module b;", "b.d"),
        ("src/a.d", "deprecated module b;", "b.d"),
        ("src/a.d", "deprecated(\"use \\\") c\") module b;", "b.d"),
        ("src/a.d", "@(\"x)\", ')', `\\`) @(1) module b;", "b.d"),
        ("src/a.d", "@x.y!int(z(1)) @w module b;", "b.d"),
        ("src/a.d", "@safe:\nvoid f();", "a.d"),
        ("src/b/package.d", "module b;", "b/package.d"),
    ] {
        assert_eq!(
            module_path(Path::new(file), source),
            Some(PathBuf::from(path)),
            "{source}"
        );
    }
}
