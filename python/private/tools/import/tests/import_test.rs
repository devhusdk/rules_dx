#[cfg(test)]
mod tests {
    use dx_import::{Imported, Request};
    use dx_test_scratch::{tempdir, write_file};
    use python_import::{Tools, import, run_process};
    use std::fs;
    use std::path::Path;
    use toml_edit as _;

    struct Case {
        files: &'static [(&'static str, &'static str)],
        manifest: &'static str,
        unmoved: &'static [&'static str],
    }

    const HEAD: &str = "version = \"0.0.0\"\nrequires-python = \">=3.12\"\n";

    const CASES: [Case; 10] = [
        Case {
            files: &[(
                "pyproject.toml",
                r#"[tool.poetry]
name = "My_App"
version = "1.0"
[tool.poetry.dependencies]
python = "^3.8"
requests = { version = "^2.28", extras = ["socks"] }
tomli = { version = "^2", python = "<3.11" }
psycopg2 = { version = "^2.9", optional = true }
pywin32 = { version = "*", platform = "win32" }
priv = { version = "^1", source = "corp" }
fork = { git = "https://github.com/a/fork.git", branch = "main" }
lib = { path = "../lib" }
[tool.poetry.extras]
pg = ["psycopg2"]
[tool.poetry.dev-dependencies]
black = "^22"
[tool.poetry.group.docs.dependencies]
sphinx = "~5.1"
[tool.poetry.scripts]
serve = "app:main"
[[tool.poetry.source]]
name = "corp"
url = "https://user:secret@corp.example/simple"
priority = "explicit"

[tool.ruff]
line-length = 90
"#,
            )],
            manifest: r#"[tool.ruff]
line-length = 90

[tool.uv.sources]
priv = { index = "corp" }

[[tool.uv.index]]
name = "corp"
url = "https://corp.example/simple"
explicit = true

[project]
name = "my-app"
HEAD
dependencies = [
  "fork @ git+https://github.com/a/fork.git@main",
  "priv<2,>=1",
  'pywin32 ; sys_platform == "win32"',
  "requests[socks]<3.0,>=2.28",
]

[project.optional-dependencies]
pg = [
  "psycopg2<3.0,>=2.9",
]

[dependency-groups]
dev = [
  "black<23,>=22",
]
docs = [
  "sphinx<5.2,>=5.1",
]
"#,
            unmoved: &[
                "pyproject.toml: lib from the path ../lib; build it with Bazel instead",
                "pyproject.toml: the login of the package index corp; set UV_INDEX_CORP_USERNAME and UV_INDEX_CORP_PASSWORD",
                "pyproject.toml: the scripts serve; write a python_binary for the ones you need",
            ],
        },
        Case {
            files: &[(
                "pyproject.toml",
                r#"[project]
name = "app"
version = "2"
dependencies = ["requests"]

[tool.pdm.dev-dependencies]
test = ["pytest>=8", "-e file:///${PROJECT_ROOT}/sub"]
[[tool.pdm.source]]
name = "corp"
url = "https://corp.example/simple"
"#,
            )],
            manifest: r#"[project]
name = "app"
version = "2"
requires-python = ">=3.12"
dependencies = [
  "requests",
]

[dependency-groups]
test = [
  "pytest>=8",
]

[[tool.uv.index]]
name = "corp"
url = "https://corp.example/simple"
"#,
            unmoved: &["pyproject.toml: the path sub; build it with Bazel instead"],
        },
        Case {
            files: &[(
                "Pipfile",
                r#"[[source]]
name = "pypi"
url = "https://pypi.org/simple"
[packages]
flask = "*"
django = { version = ">=4", extras = ["argon2"], sys_platform = "== 'win32'" }
tool = { git = "https://github.com/a/tool", ref = "v1" }
own = { editable = true, path = "." }
[dev-packages]
pytest = "==8.0"
[requires]
python_version = "3.9"
"#,
            )],
            manifest: r#"[project]
name = "workspace"
HEAD
dependencies = [
  'django[argon2]>=4 ; sys_platform == "win32"',
  "flask",
  "tool @ git+https://github.com/a/tool@v1",
]

[dependency-groups]
dev = [
  "pytest==8.0",
]
"#,
            unmoved: &["Pipfile: Python ==3.9.*; dx runs Python PINNED"],
        },
        Case {
            files: &[
                (
                    "requirements.txt",
                    "--index-url https://corp.example/simple\n-c constraints.txt\nflask==2.0 # web\nimportlib-metadata>=1; python_version < \"3.8\"\ngit+https://github.com/a/bee.git@v1#egg=bee\n-e .\n./libs/x\nnumpy>=1.2 \\\n  ; python_version >= \"3.6\"\n",
                ),
                ("requirements/test.txt", "-r ../requirements.txt\npytest\n"),
                ("dev-requirements.txt", "ruff\n"),
            ],
            manifest: r#"[project]
name = "workspace"
HEAD
dependencies = [
  "bee @ git+https://github.com/a/bee.git@v1",
  "flask==2.0",
  "numpy>=1.2",
]

[dependency-groups]
dev = [
  "ruff",
]
test = [
  "pytest",
]

[tool.uv]
constraint-dependencies = [
  "six<2",
]

[[tool.uv.index]]
name = "corp-example"
url = "https://corp.example/simple"
default = true
"#,
            unmoved: &["requirements.txt:7: the path ./libs/x; build it with Bazel instead"],
        },
        Case {
            files: &[
                (
                    "requirements/base.txt",
                    "-c constraints.txt\n-c pins.txt\nflask\n",
                ),
                ("requirements/constraints.txt", "flask==2.0\n"),
                ("requirements/pins.txt", "attrs==1\n"),
                ("requirements/build-constraints.txt", "cffi<2\n"),
            ],
            manifest: r#"[project]
name = "workspace"
HEAD
dependencies = [
  "flask",
]

[tool.uv]
constraint-dependencies = [
  "attrs==1",
  "cffi<2",
  "flask==2.0",
]
"#,
            unmoved: &[],
        },
        Case {
            files: &[(
                "setup.py",
                r#"import numpy
from Cython.Build import cythonize
from setuptools import setup

setup(
    name="fast",
    install_requires=["requests>=2"],
    extras_require={
        "dev": ["pytest"],
        ":sys_platform=='win32'": ["pywin32"],
        "all": ["fast[dev]"],
    },
    ext_modules=cythonize("fast.pyx"),
    include_dirs=[numpy.get_include()],
    setup_requires=["cffi"],
)
"#,
            )],
            manifest: r#"[project]
name = "fast"
HEAD
dependencies = [
  'pywin32 ; sys_platform == "win32"',
  "requests>=2",
]

[project.optional-dependencies]
all = [
  "pytest",
]
dev = [
  "pytest",
]

[dependency-groups]
build = [
  "cffi",
]
"#,
            unmoved: &[
                "setup.py: what setup.py does with Cython, numpy; the import read it without them; check the packages",
            ],
        },
        Case {
            files: &[(
                "setup.cfg",
                "[metadata]\nname = conf\n[options]\ninstall_requires =\n  attrs>1\n  old; python_version<\"3\"\n[options.extras_require]\ntest = pytest\n",
            )],
            manifest: r#"[project]
name = "conf"
HEAD
dependencies = [
  "attrs>1",
]

[project.optional-dependencies]
test = [
  "pytest",
]
"#,
            unmoved: &[],
        },
        Case {
            files: &[(
                "environment.yml",
                "name: e\ndependencies:\n - python=3.12\n - conda-forge::numpy=1.2\n - pip:\n   - flask==1\n",
            )],
            manifest: r#"[project]
name = "workspace"
HEAD
dependencies = [
  "flask==1",
]
"#,
            unmoved: &[
                "environment.yml: the conda packages numpy; add the ones that PyPI has with dx add",
            ],
        },
        Case {
            files: &[(
                "pixi.toml",
                "[dependencies]\npython = \"3.12\"\ncmake = \"*\"\n[pypi-dependencies]\nflask = \"*\"\nrich = { version = \">=1\", extras = [\"jupyter\"] }\n[feature.test.pypi-dependencies]\npytest = \"*\"\n",
            )],
            manifest: r#"[project]
name = "workspace"
HEAD
dependencies = [
  "flask",
  "rich[jupyter]>=1",
]

[dependency-groups]
test = [
  "pytest",
]
"#,
            unmoved: &[
                "pixi.toml: the conda packages cmake; add the ones that PyPI has with dx add",
            ],
        },
        Case {
            files: &[
                (
                    "pyproject.toml",
                    "[project]\nname = \"root\"\nversion = \"1\"\ndynamic = [\"dependencies\"]\n\n[tool.setuptools.dynamic]\ndependencies = { file = [\"deps.txt\"] }\n",
                ),
                (
                    "api/pyproject.toml",
                    "[project]\nname = \"api\"\nversion = \"1\"\ndependencies = [\"click\", \"attrs[yaml]\"]\n[tool.mypy]\nstrict = true\n",
                ),
                (
                    "web/setup.py",
                    "from setuptools import setup\nsetup(name='web', install_requires=['api', 'attrs; sys_platform == \"linux\"'])\n",
                ),
                ("web/setup.cfg", "[options]\ninstall_requires = twice\n"),
                ("web/requirements.txt", "flask\n"),
                ("cli/Pipfile", "[packages]\nrich = \"*\"\n"),
                ("cli/requirements.txt", "rich==1\n"),
                ("docs/pyproject.toml", "[tool.black]\nline-length = 80\n"),
            ],
            manifest: r#"[project]
name = "root"
version = "1"
requires-python = ">=3.12"
dependencies = [
  "attrs[yaml]",
  "click",
  "flask",
  "rich",
  "six~=1.0",
]

[tool.setuptools.dynamic]
dependencies = { file = ["deps.txt"] }
"#,
            unmoved: &[
                "api/pyproject.toml: the settings [tool.mypy]; copy them to pyproject.toml at the root if you still need them",
                "cli/requirements.txt: not read, because cli/Pipfile lists the packages; add what it lacks by hand",
            ],
        },
    ];

    type Sources = &'static [(&'static str, &'static str)];

    fn wheel(folder: &Path, name: &str, version: &str, needs: &str) {
        let mut zip = dx_archive_testing::RawZip::new();
        let info = format!("{name}-{version}.dist-info");
        for (file, text) in [
            (
                "METADATA",
                format!("Metadata-Version: 2.1\nName: {name}\nVersion: {version}\n{needs}"),
            ),
            (
                "WHEEL",
                "Wheel-Version: 1.0\nRoot-Is-Purelib: true\nTag: py3-none-any\n".to_owned(),
            ),
            ("RECORD", String::new()),
        ] {
            zip.add_file(&format!("{info}/{file}"), text.as_bytes())
                .unwrap();
        }
        let path = folder.join(format!("{name}-{version}-py3-none-any.whl"));
        fs::write(path, zip.finish().unwrap()).unwrap();
    }

    fn run(files: &[(&str, &str)]) -> Result<Imported, String> {
        let dir = tempdir("python-import-");
        let root = dir.path().join("work");
        let wheels = dir.path().join("wheels");
        fs::create_dir_all(&wheels).unwrap();
        for version in ["1.0", "2.0"] {
            wheel(&wheels, "kept", version, "");
        }
        let needs = "Requires-Dist: kept<2 ; python_version >= \"3.13\"\n";
        wheel(&wheels, "capped", "1.0", needs);
        wheel(&wheels, "older", "1.0", "Requires-Dist: kept<2\n");
        wheel(&wheels, "newer", "1.0", "Requires-Dist: kept>=2\n");
        wheel(&wheels, "later", "1.0", "Requires-Python: >=3.13\n");
        write_file(&root, "constraints.txt", "six<2\n");
        write_file(&root, "deps.txt", "six~=1.0\n");
        for (path, text) in files {
            write_file(&root, path, text);
        }
        let tools = Tools {
            driver: dx_testing::env_file("DRIVER"),
            uv: dx_testing::env_file("UV"),
            uv_args: ["--offline", "--no-index", "--find-links"]
                .map(str::to_owned)
                .into_iter()
                .chain([wheels.display().to_string()])
                .collect(),
        };
        let request = Request {
            files: files
                .iter()
                .map(|(path, _)| (*path).to_owned())
                .filter(|path| Path::new(path).extension() != Some("lock".as_ref()))
                .collect(),
            root,
        };
        import(&tools, &request).map_err(|error| error.to_string())
    }

    fn unmoved(imported: &Imported) -> Vec<String> {
        let mut lines: Vec<String> = imported.unmoved.iter().map(ToString::to_string).collect();
        lines.sort();
        lines
    }

    #[test]
    fn each_format_becomes_one_manifest() {
        for case in CASES {
            let imported = run(case.files).unwrap();
            let name = case.files.first().unwrap().0;
            assert_eq!(
                imported.manifest,
                case.manifest.replace("HEAD\n", HEAD),
                "{name}"
            );
            assert_eq!(imported.extra.keys().count(), 0, "{name}");
            let without_patch: Vec<String> = unmoved(&imported)
                .into_iter()
                .map(|line| match line.split_once("dx runs Python ") {
                    Some((start, _)) => format!("{start}dx runs Python PINNED"),
                    None => line,
                })
                .collect();
            assert_eq!(without_patch, case.unmoved, "{name}");
        }
    }

    #[test]
    fn the_versions_of_an_old_lock_are_kept() {
        let poetry = "[tool.poetry]\nname = \"app\"\nversion = \"1.0\"\n[tool.poetry.dependencies]\nkept = \">=1\"\n";
        let entry = "[[package]]\nname = \"kept\"\nversion = \"1.0\"\n";
        let pipfile_lock = r#"{"_meta": {}, "default": {"kept": {"version": "==1.0"}}}"#;
        let compiled = "# This file is autogenerated by pip-compile\nkept==1.0\n    # via -r requirements.in\n";
        let cases: [&[(&str, &str)]; 3] = [
            &[("pyproject.toml", poetry), ("poetry.lock", entry)],
            &[
                ("Pipfile", "[packages]\nkept = \"*\"\n"),
                ("Pipfile.lock", pipfile_lock),
            ],
            &[
                ("requirements.in", "kept\n"),
                ("requirements.txt", compiled),
            ],
        ];
        for files in cases {
            let imported = run(files).unwrap();
            assert_eq!(unmoved(&imported), Vec::<String>::new());
            let lock: toml_edit::DocumentMut =
                imported.extra.get("uv.lock").unwrap().parse().unwrap();
            let versions: Vec<_> = lock
                .get("package")
                .and_then(toml_edit::Item::as_array_of_tables)
                .unwrap()
                .iter()
                .filter(|package| package.get("name").unwrap().as_str() == Some("kept"))
                .map(|package| package.get("version").unwrap().as_str())
                .collect();
            assert_eq!(versions, [Some("1.0")]);
        }
    }

    #[test]
    fn packages_that_fit_no_later_python_are_locked_for_this_one() {
        let head = "# This file is autogenerated by pip-compile\n";
        for (kept, range, left) in [
            ("1.0", ">=3.12", &[][..]),
            (
                "2.0",
                "==3.12.*",
                &[
                    "pyproject.toml: Python versions after 3.12; no versions of the packages fit there; dx runs Python 3.12",
                ],
            ),
        ] {
            let wanted = format!("capped\nkept=={kept}\n");
            let pins = format!("{head}capped==1.0\nkept=={kept}\n");
            let files = [
                ("requirements.in", wanted.as_str()),
                ("requirements.txt", &pins),
            ];
            for count in 1..=files.len() {
                let imported = run(files.get(..count).unwrap()).unwrap();
                assert_eq!(unmoved(&imported), left);
                let lock = imported.extra.get("uv.lock").unwrap();
                for text in [&imported.manifest, lock] {
                    let doc: toml_edit::DocumentMut = text.parse().unwrap();
                    let table = doc.get("project").unwrap_or(doc.as_item());
                    let found = table.get("requires-python").unwrap().as_str();
                    assert_eq!(found, Some(range), "{text}");
                }
            }
        }
    }

    #[test]
    fn requirements_below_the_root_that_fit_no_pinned_python_are_left_out() {
        let left = "docs/requirements.txt: its packages, because no versions of them fit Python 3.12; add its packages by hand";
        let cases: [(Sources, Option<&str>); 2] = [
            (&[("docs/requirements.txt", "later==1.0\n")], None),
            (
                &[
                    ("requirements.txt", "kept==1.0\n"),
                    ("docs/requirements.txt", "later==1.0\n"),
                ],
                Some("kept"),
            ),
        ];
        for (files, locked) in cases {
            let imported = run(files).unwrap();
            assert_eq!(unmoved(&imported), [left]);
            assert_eq!(imported.manifest.is_empty(), locked.is_none());
            let names: Vec<String> = imported
                .extra
                .get("uv.lock")
                .map(|text| text.parse::<toml_edit::DocumentMut>().unwrap())
                .and_then(|doc| {
                    let packages = doc.get("package")?.as_array_of_tables()?;
                    let names = packages
                        .iter()
                        .filter_map(|package| package.get("name")?.as_str())
                        .filter(|name| *name != "root" && *name != "workspace")
                        .map(str::to_owned)
                        .collect();
                    Some(names)
                })
                .unwrap_or_default();
            assert_eq!(names, locked.into_iter().collect::<Vec<_>>());
        }
    }

    #[test]
    fn folders_whose_packages_exclude_each_other_get_a_group_each() {
        let head = "# This file is autogenerated by uv via the following command:\n";
        let older = format!("{head}kept==1.0\nolder==1.0\n");
        let newer = format!("{head}kept==2.0\nnewer==1.0\n");
        let imported = run(&[
            ("src/ads/requirements.in", "newer==1.0\n"),
            ("src/ads/requirements.txt", &newer),
            ("src/Shop_Help/requirements.in", "older==1.0\n"),
            ("src/Shop_Help/requirements.txt", &older),
            ("src/mail/requirements.in", "kept\n"),
            ("src/mail/requirements.txt", &format!("{head}kept==2.0\n")),
        ])
        .unwrap();
        assert_eq!(
            unmoved(&imported),
            [
                "pyproject.toml: one list with the packages of all folders; their versions exclude each other; dx made the dependency groups shared (src/Shop_Help, src/mail) and ads (src/ads)"
            ]
        );
        assert_eq!(
            imported.manifest,
            "[project]\nname = \"workspace\"\nHEAD\ndependencies = []\n\n[dependency-groups]\nads = [\n  \"newer==1.0\",\n]\nshared = [\n  \"kept\",\n  \"older==1.0\",\n]\n\n[tool.uv]\nconflicts = [[{ group = \"shared\" }, { group = \"ads\" }]]\n\n[tool.dx.dep-group-folders]\nshared = [\"src/Shop_Help\", \"src/mail\"]\nads = [\"src/ads\"]\n"
                .replace("HEAD\n", HEAD)
        );
        let lock: toml_edit::DocumentMut = imported.extra.get("uv.lock").unwrap().parse().unwrap();
        let mut versions: Vec<_> = lock
            .get("package")
            .and_then(toml_edit::Item::as_array_of_tables)
            .unwrap()
            .iter()
            .filter(|package| package.get("name").unwrap().as_str() == Some("kept"))
            .map(|package| package.get("version").unwrap().as_str().unwrap())
            .collect();
        versions.sort_unstable();
        assert_eq!(versions, ["1.0", "2.0"]);
    }

    #[test]
    fn folders_that_name_different_versions_get_a_group_only_when_no_version_fits_both() {
        let taken = |file: &str, asked: &str, by: &str, wanted: &str| {
            format!("{file}:1: kept {asked}; {by} asks for {wanted}, which the import took")
        };
        let ads = "ads/requirements.txt";
        let cart = "shop/cart/requirements.txt";
        let dev = "ads/requirements-dev.txt";
        for (files, groups, left) in [
            (
                &[(ads, "kept==1.0\n"), (cart, "kept==2.0\n")][..],
                &[("ads", "kept==1.0"), ("cart", "kept==2.0")][..],
                vec!["pyproject.toml: one list with the packages of all folders; their versions exclude each other; dx made the dependency groups ads (ads) and cart (shop/cart)".to_owned()],
            ),
            (
                &[(ads, "kept>=1.0\n"), (cart, "kept==2.0\n")],
                &[],
                vec![taken(ads, ">=1.0", cart, "==2.0")],
            ),
            (
                &[(ads, "kept==1.0\n"), (dev, "kept==2.0\n")],
                &[],
                vec![taken(ads, "==1.0", dev, "==2.0")],
            ),
        ] {
            let imported = run(files).unwrap();
            assert_eq!(unmoved(&imported), left);
            let doc: toml_edit::DocumentMut = imported.manifest.parse().unwrap();
            let found: Vec<(&str, &str)> = doc
                .get("dependency-groups")
                .and_then(toml_edit::Item::as_table)
                .into_iter()
                .flat_map(toml_edit::Table::iter)
                .flat_map(|(name, list)| {
                    let packages = list.as_array().unwrap().iter();
                    packages.map(move |package| (name, package.as_str().unwrap()))
                })
                .collect();
            assert_eq!(found, groups);
        }
    }

    #[test]
    fn an_old_lock_that_uv_cannot_keep_is_reported() {
        let imported = run(&[
            ("requirements.in", "gone\n"),
            (
                "requirements.txt",
                "# This file is autogenerated by pip-compile\ngone==1.0\n",
            ),
        ])
        .unwrap();
        assert_eq!(imported.extra.keys().count(), 0);
        let [line] = unmoved(&imported).try_into().unwrap();
        let start = "pyproject.toml: the versions of the old lock; dx locks the newest ones that fit; uv said: No solution found";
        assert!(line.starts_with(start), "{line}");
    }

    #[test]
    fn a_broken_file_is_reported_and_the_others_move() {
        let imported = run(&[
            ("app/setup.cfg", "no section\n"),
            ("requirements.txt", "flask\n"),
        ])
        .unwrap();
        assert!(imported.manifest.contains("\"flask\""));
        let [line] = unmoved(&imported).try_into().unwrap();
        assert!(
            line.starts_with("app/setup.cfg: the file could not be read: "),
            "{line}"
        );
        let error = run(&[("requirements.txt", "flask==\n")]).unwrap_err();
        assert!(error.starts_with("requirements.txt: "), "{error}");
    }

    #[test]
    fn a_missing_tool_exits_2() {
        assert_eq!(run_process(&["--uv=/uv".to_owned()]), 2i32);
    }
}
