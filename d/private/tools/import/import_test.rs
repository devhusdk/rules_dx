#[cfg(test)]
mod tests {
    use dx_import::{Imported, Request};
    use dx_test_scratch::{tempdir, write_file};

    const APP: &str = r#"name "app"
description "An app"
targetType "executable"
sourcePaths "code" "more"
importPaths "windows" platform="windows"
dependency "vibe-d:http" version="~>0.9.4" // web
dependency "app:sub" version="*"
dependency "mir-core" version=">=1.7.1 <2.0.0" optional=true default=true
dependency "near" path="../near"
dependency "forked" repository="git+https://user:secret@example.com/f.git" version="0123abc"
dependency "tip" version="~master"
dependency "bare"
configuration "unittest" {
  dependency "silly" version="~>1.1.1"
}
subPackage {
  name "sub"
  dependency "dxml" version="~>0.4.3"
}
"#;

    const APP_OUT: &str = r#"{
  "dependencies": {
    "dxml": "~>0.4.3",
    "mir-core": {
      "default": true,
      "optional": true,
      "version": ">=1.7.1 <2.0.0"
    },
    "silly": "~>1.1.1",
    "vibe-d:http": "~>0.9.4"
  },
  "importPaths-windows": [
    "windows"
  ],
  "name": "app",
  "sourcePaths": [
    "code",
    "more"
  ],
  "targetType": "executable"
}
"#;

    const SETTINGS: &str = r#"name "app"
license "MIT"
versions "Foo" "Bar"
libs "ssl"
libs "ws2_32" platform="windows"
lflags "-s"
subConfiguration "vibe-stream:tls" "openssl-3.0"
preBuildCommands "./gen.sh"
configuration "fast" {
  dflags "-O3"
}
"#;

    const SETTINGS_OUT: &str = r#"{
  "dependencies": {},
  "lflags": [
    "-s"
  ],
  "libs": [
    "ssl"
  ],
  "libs-windows": [
    "ws2_32"
  ],
  "name": "app",
  "subConfigurations": {
    "vibe-stream:tls": "openssl-3.0"
  },
  "versions": [
    "Foo",
    "Bar"
  ]
}
"#;

    const ONE: &str = "name \"one\"\ndependency \"dxml\" version=\"~>0.4.1\" optional=true\ndependency \"silly\" version=\"~>1.0.0\"\n";
    const TWO: &str = "name \"two\"\ndependency \"one\" version=\"*\"\ndependency \"dxml\" version=\"~>0.4.0\"\ndependency \"silly\" version=\"~>1.1.1\"\n";

    const MERGED_OUT: &str = r#"{
  "dependencies": {
    "dxml": "~>0.4.0",
    "silly": "~>1.1.1"
  }
}
"#;

    fn import(files: &[(&str, &str)], asked: &[&str]) -> Result<Imported, String> {
        let dir = tempdir("d-import-");
        for (rel, text) in files {
            write_file(dir.path(), rel, text);
        }
        d_import::import(&Request {
            files: asked.iter().map(|&file| file.to_owned()).collect(),
            root: dir.path().to_path_buf(),
        })
        .map_err(|error| error.to_string())
    }

    #[test]
    fn a_dub_sdl_becomes_one_dub_json() {
        for (files, asked, manifest, left) in [
            (
                &[("dub.sdl", APP)][..],
                &["dub.sdl"][..],
                APP_OUT,
                &[
                    "dub.sdl:9: near at path ../near; add its `d_library` to `deps`",
                    "dub.sdl:10: forked from git+https://example.com/f.git; dx takes only packages of code.dlang.org; copy its sources into the repository",
                    "dub.sdl:11: tip ~master; add it to dub.json with a released version",
                    "dub.sdl:12: bare without a version; add it to dub.json with a version",
                ][..],
            ),
            (
                &[("dub.sdl", SETTINGS)],
                &["dub.sdl"],
                SETTINGS_OUT,
                &[
                    "dub.sdl:8: preBuildCommands ./gen.sh; add it to dub.json",
                    "dub.sdl:9: configuration fast; add it to dub.json",
                ],
            ),
            (
                &[("one/dub.sdl", ONE), ("two/dub.sdl", TWO)],
                &["one/dub.sdl", "two/dub.sdl"],
                MERGED_OUT,
                &[
                    "one/dub.sdl:3: silly ~>1.0.0; two/dub.sdl asks for ~>1.1.1, which the import took",
                ],
            ),
        ] {
            let imported = import(files, asked).unwrap();
            assert_eq!(imported.manifest, manifest);
            let unmoved: Vec<String> = imported.unmoved.iter().map(ToString::to_string).collect();
            assert_eq!(unmoved, left);
        }
    }

    #[test]
    fn the_selected_versions_of_one_project_come_along() {
        let selections = "{\"fileVersion\": 1, \"versions\": {\"silly\": \"1.0.1\"}}";
        let files = [
            ("one/dub.sdl", ONE),
            ("one/dub.selections.json", selections),
        ];
        let imported = import(&files, &["one/dub.sdl"]).unwrap();
        assert_eq!(imported.extra["dub.selections.json"], selections);
    }

    #[test]
    fn a_broken_recipe_fails_with_its_file_and_line() {
        let error = import(&[("app/dub.sdl", "name \"app\"\nx {\n")], &["app/dub.sdl"]);
        assert_eq!(
            error.unwrap_err(),
            "app/dub.sdl: line 3: a block has no end"
        );
    }
}
