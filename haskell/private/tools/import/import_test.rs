#[cfg(test)]
mod tests {
    use std::env;

    use dx_archive_testing::RawTar;
    use dx_import::{Imported, Request};
    use dx_lock::Error;
    use dx_test_scratch::{tempdir, write_file};
    use dx_testing::resolve_runfiles;
    use haskell_import::{Tools, import};

    const COMMIT: &str = "https://github.com/o/r/archive/abc.tar.gz";
    const DOCS: &str = "https://example.invalid/docs.tgz";
    const SNAPSHOT: &str = "https://raw.githubusercontent.com/commercialhaskell/stackage-snapshots/master/lts/24/15.yaml";
    const LTS: &str = "\
compiler: ghc-9.10.3
flags:
  mersenne: {fast: true, small: false}
  split: {big: true}
packages:
- hackage: mersenne-1.0@sha256:aa,1
- hackage: gone-1.0@sha256:aa,1
- hackage: split-0.2.4@sha256:aa,1
- hackage: safe-0.3.21@sha256:aa,1
";
    const STACK: &str = "\
# split-0.2.5 fixes a bug
resolver: lts-24.15
packages:
- .
- lib
- ../shared
extra-deps:
- split-0.2.5
- vendor/old
- git: https://github.com/o/r.git
  commit: abc
- https://example.invalid/docs.tgz
- git: https://git.example.invalid/x.git
  commit: abc
drop-packages: [gone]
flags:
  app: {gui: false}
  mersenne: {small: true}
allow-newer: true
allow-newer-deps: [split]
nix:
  enable: true
user-message: hello
";
    const APP: &str = "\
name: app
version: 1.0
defaults:
  local: defaults/common.yaml
executables:
  app:
    main: Main.hs
    source-dirs: app
";
    const COMMON: &str = "dependencies:\n- base\n- split >= 0.2\n";
    const LIB: &str = "\
cabal-version: 2.0
name: lib
version: 1.0
build-type: Simple

library
  build-depends: base
  default-language: Haskell2010

test-suite spec
  type: exitcode-stdio-1.0
  main-is: Spec.hs
  build-depends: base, safe
  default-language: Haskell2010
";
    const OLD: &str = "cabal-version: 2.0\nname: old\nversion: 1.0\nbuild-type: Simple\n";

    const MOVED: &str = "\
packages:
  .
  lib
  vendor/old
  https://github.com/o/r/archive/abc.tar.gz
index-state: 2026-01-31T00:00:00Z
tests: True
benchmarks: True
allow-newer: split:*
allow-older: split:*

package app
  flags: -gui

package mersenne
  flags: +small
";
    const FROZEN: &str = "\
preferences: mersenne ==1.0
preferences: safe ==0.3.21
preferences: split ==0.2.5
constraints: mersenne +fast
";
    const GENERATED: &str = "\
cabal-version: 1.12

name:           app
version:        1.0
build-type:     Simple

executable app
  main-is: Main.hs
  other-modules:
      Paths_app
  hs-source-dirs:
      app
  build-depends:
      base
    , split >=0.2
  default-language: Haskell2010
";

    fn packed(name: &str, text: &str) -> Vec<u8> {
        let mut tar = RawTar::new();
        tar.add_file(name, text.as_bytes()).unwrap();
        dx_archive::gzip(&tar.finish().unwrap()).unwrap()
    }

    fn download(url: &str) -> Result<Vec<u8>, Error> {
        match url {
            COMMIT => Ok(packed("r-abc/safe-extra.cabal", OLD)),
            DOCS => Ok(packed("docs/README", "docs")),
            SNAPSHOT => Ok(LTS.as_bytes().to_vec()),
            _ => Err(Error::new("not found")),
        }
    }

    fn run(files: &[(&str, &str)], asked: &[&str]) -> Result<Imported, String> {
        let dir = tempdir("haskell-import-");
        for (rel, text) in files {
            write_file(dir.path(), rel, text);
        }
        let request = Request {
            files: asked.iter().map(|&file| file.to_owned()).collect(),
            root: dir.path().to_path_buf(),
        };
        let tools = Tools {
            download: &download,
            ghc: "9.12.5",
            index_state: "2026-01-31T00:00:00Z",
            stack: &resolve_runfiles(&env::var("STACK").unwrap()),
        };
        import(&tools, &request).map_err(|error| error.to_string())
    }

    fn left(imported: &Imported) -> Vec<String> {
        imported
            .unmoved
            .iter()
            .map(|entry| {
                let line = entry.line.map_or_else(String::new, |line| line.to_string());
                format!("{}:{line} {}", entry.file, entry.what)
            })
            .collect()
    }

    fn extra(imported: &Imported) -> Vec<(&str, &str)> {
        imported
            .extra
            .iter()
            .map(|(name, text)| (name.as_str(), text.as_str()))
            .collect()
    }

    #[test]
    fn a_stack_project_keeps_its_folders_flags_and_versions() {
        let imported = run(
            &[
                ("defaults/common.yaml", COMMON),
                ("lib/lib.cabal", LIB),
                ("package.yaml", APP),
                ("spare/package.yaml", "name: spare\n"),
                ("stack.yaml", STACK),
                ("vendor/old/old.cabal", OLD),
            ],
            &["lib/lib.cabal", "spare/package.yaml", "stack.yaml"],
        )
        .unwrap();
        assert_eq!(imported.manifest, MOVED);
        assert_eq!(
            extra(&imported),
            [("app.cabal", GENERATED), ("cabal.project.freeze", FROZEN)]
        );
        assert_eq!(
            left(&imported),
            [
                "stack.yaml: the package in ../shared, which is outside the repository",
                "stack.yaml:12 the package from https://example.invalid/docs.tgz",
                "stack.yaml:13 the package from https://git.example.invalid/x.git",
                "spare/package.yaml: the package, which stack.yaml does not list",
                "stack.yaml:21 the setting nix",
                "stack.yaml:2 the compiler ghc-9.10.3, because rules_dx builds with ghc-9.12.5",
            ]
        );
        let last = imported.unmoved.last().unwrap();
        assert!(
            last.next.contains("dx update --apply hackage"),
            "{}",
            last.next
        );
    }

    #[test]
    fn the_newest_version_of_two_projects_wins() {
        let imported = run(
            &[
                (
                    "a/stack.yaml",
                    "snapshot: lts-24.15\ncompiler: ghc-9.12.2\nextra-deps: [safe-0.3.9]\nflags: {split: {big: true}}\n",
                ),
                ("a/a.cabal", &OLD.replace("old", "a")),
                (
                    "b/stack.yaml",
                    "snapshot: ghc-9.12.5\nextra-deps: [safe-0.3.10, split-0.3]\nflags: {split: {big: false}}\n",
                ),
                ("b/b.cabal", &OLD.replace("old", "b")),
            ],
            &["a/stack.yaml", "b/stack.yaml"],
        )
        .unwrap();
        assert_eq!(
            extra(&imported),
            [(
                "cabal.project.freeze",
                "constraints: any.gone ==1.0,\n             any.mersenne ==1.0,\n             mersenne +fast -small,\n             any.safe ==0.3.10,\n             any.split ==0.3\n"
            )]
        );
        assert_eq!(
            left(&imported),
            [
                "b/stack.yaml: the flag big of split, which another project sets the other way",
                "a/stack.yaml: safe 0.3.9, 1 versions of its snapshot, because another project has newer ones",
            ]
        );
    }

    #[test]
    fn packages_without_stack_are_listed_with_no_pins() {
        let imported = run(
            &[
                ("app/package.yaml", "name: app\nlibrary: {}\n"),
                ("lib/lib.cabal", OLD),
            ],
            &["app/package.yaml", "lib/lib.cabal"],
        )
        .unwrap();
        assert_eq!(
            imported.manifest,
            "packages:\n  app\n  lib\nindex-state: 2026-01-31T00:00:00Z\n"
        );
        assert_eq!(imported.extra.keys().collect::<Vec<_>>(), ["app/app.cabal"]);
        assert_eq!(left(&imported), [""; 0]);
    }

    #[test]
    fn a_project_that_cannot_be_read_is_an_error_that_names_it() {
        for (file, text, reason) in [
            ("stack.yaml", "packages: [.\n", "stack.yaml: "),
            (
                "stack.yaml",
                "snapshot: lts-1.1\n",
                "lts/1/1.yaml: not found",
            ),
            ("stack.yaml", "snapshot: stack.yaml\n", "name each other"),
            (
                "stack.yaml",
                "snapshot: ghc-9.12.5\npackages: [app]\n",
                "app: ",
            ),
            ("package.yaml", "name: [\n", "package.yaml"),
            ("a.cabal", "library\n", "a.cabal: "),
        ] {
            let error = run(&[(file, text)], &[file]).unwrap_err();
            assert!(error.contains(reason), "{text}: {error}");
        }
    }
}
