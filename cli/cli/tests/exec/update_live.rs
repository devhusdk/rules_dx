use alloc::rc::Rc;
use core::cell::RefCell;
use dx_process::{ChildStatus, Runner};
use dx_update::backend::UV_VERSION_LINE;
use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;

pub(super) struct ScriptRunner {
    pub calls: Rc<RefCell<Vec<Vec<String>>>>,
    pub codes: RefCell<HashMap<String, Option<i32>>>,
    pub hermetic_envs: RefCell<Vec<Vec<(String, String)>>>,
    pub io_error: bool,
    pub launches: RefCell<Vec<Launch>>,
    pub pinned: bool,
    pub staged_outputs: RefCell<Vec<(String, Vec<u8>)>>,
    pub version: Option<String>,
    pub writes: RefCell<Vec<(PathBuf, Vec<u8>)>>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Launch {
    pub argv: Vec<String>,
    pub cwd: PathBuf,
    pub env: Vec<(String, String)>,
    pub hermetic: bool,
}

impl ScriptRunner {
    pub(super) fn key_for(argv: &[String]) -> String {
        if argv.first() == Some(&fake_pinned("uv")) {
            let dir = argv
                .iter()
                .skip_while(|arg| *arg != "--directory")
                .nth(1)
                .cloned()
                .unwrap_or_default();
            format!("consumer-uv:{dir}")
        } else if let Some(dir) = argv
            .contains(&pnpm())
            .then(|| argv.iter().skip_while(|arg| *arg != "--dir").nth(1))
            .flatten()
            .filter(|dir| dx_path::posix_str(dir).contains("/consumer-npm/"))
        {
            let name = Path::new(dir)
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            format!("consumer-npm:{name}")
        } else if let Some(repository) = argv
            .iter()
            .find_map(|arg| arg.strip_prefix("--repo=@"))
            .filter(|_| argv.contains(&"fetch".to_owned()))
        {
            format!("consumer-cargo:{repository}")
        } else if let Some(manifest) = argv
            .iter()
            .skip_while(|arg| *arg != "--manifest-path")
            .nth(1)
            .filter(|_| argv.first() == Some(&fake_pinned("cargo")))
        {
            let dir = Path::new(manifest)
                .parent()
                .and_then(Path::file_name)
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            format!("consumer-cargo:{dir}")
        } else if argv.contains(&"//rust/tests/fixtures/hello:hello".to_owned()) {
            "cargo".to_owned()
        } else if argv.contains(&pnpm())
            && argv
                .iter()
                .any(|arg| arg.contains("javascript/private/quality"))
        {
            "npm-tools".to_owned()
        } else if argv.contains(&pnpm()) {
            "npm".to_owned()
        } else if argv.contains(&maven_pin()) {
            "maven".to_owned()
        } else if let Some(repository) = argv
            .iter()
            .find_map(|arg| arg.strip_prefix('@')?.strip_suffix("//:pin"))
        {
            format!("consumer-maven:{repository}")
        } else if dx_families::command("go", "go")
            .is_some_and(|go| argv.iter().any(|arg| arg == go))
        {
            "go".to_owned()
        } else if argv.contains(&"uv".to_owned())
            && argv
                .iter()
                .any(|arg| arg.contains("python/tests/fixtures/hello"))
        {
            "uv".to_owned()
        } else if argv.contains(&"uv".to_owned())
            && argv
                .iter()
                .any(|arg| arg.contains("core/quality/tools/python"))
        {
            "uv-tools".to_owned()
        } else if argv.contains(&"uv".to_owned())
            && argv
                .iter()
                .any(|arg| arg.contains("python/tests/fixtures/adopt_python"))
        {
            "uv-adopt".to_owned()
        } else if argv.contains(&"uv".to_owned())
            && argv
                .iter()
                .any(|arg| arg.contains("examples/adopt-polyglot"))
        {
            "uv-adopt-polyglot".to_owned()
        } else if argv
            .iter()
            .any(|arg| arg.contains("javascript/tests/fixtures/adopt_js_ts"))
        {
            "npm-adopt".to_owned()
        } else if argv
            .iter()
            .any(|arg| arg.contains("examples/adopt-polyglot"))
        {
            "npm-adopt-polyglot".to_owned()
        } else {
            argv.join(" ")
        }
    }

    fn launch(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
        hermetic: bool,
    ) -> io::Result<ChildStatus> {
        if self.io_error {
            return Err(io::Error::other("fake launch failure"));
        }
        self.launches.borrow_mut().push(Launch {
            argv: argv.to_vec(),
            cwd: cwd.to_path_buf(),
            env: env
                .iter()
                .map(|&(key, value)| (key.to_owned(), value.to_owned()))
                .collect(),
            hermetic,
        });
        self.calls.borrow_mut().push(argv.to_vec());
        for (path, bytes) in self.writes.borrow_mut().drain(..) {
            fs::write(&path, bytes)?;
        }
        let folder = argv
            .iter()
            .skip_while(|arg| *arg != "--output-folder" && *arg != "-C")
            .nth(1)
            .cloned()
            .or_else(|| {
                argv.iter().find_map(|arg| {
                    arg.strip_prefix("--run_under=cd '")?
                        .strip_suffix("' &&")
                        .map(str::to_owned)
                })
            });
        if let Some(folder_2) = folder {
            for (name, bytes) in self.staged_outputs.borrow_mut().drain(..) {
                fs::write(Path::new(&folder_2).join(name), bytes)?;
            }
        }
        let key = Self::key_for(argv);
        let code = self.codes.borrow().get(&key).copied().unwrap_or(Some(0i32));
        Ok(ChildStatus::new(code, None))
    }

    pub(super) fn new(codes: &[(&str, Option<i32>)]) -> Self {
        Self {
            calls: Rc::new(RefCell::new(Vec::new())),
            codes: RefCell::new(
                codes
                    .iter()
                    .map(|&(key, code)| (key.to_owned(), code))
                    .collect(),
            ),
            hermetic_envs: RefCell::new(Vec::new()),
            io_error: false,
            launches: RefCell::new(Vec::new()),
            pinned: true,
            staged_outputs: RefCell::new(Vec::new()),
            version: Some(UV_VERSION_LINE.to_owned()),
            writes: RefCell::new(Vec::new()),
        }
    }
}

impl Runner for ScriptRunner {
    fn pinned_tool(&self, var: &str) -> dx_process::PinnedVar {
        let name = match var {
            "DX_UV_BIN" => "uv",
            "DX_UV_PYTHON" => "python3",
            "DX_CARGO_BIN" => "cargo",
            "DX_RUSTC_BIN" => "rustc",
            _ => return dx_process::PinnedVar::Unset,
        };
        if self.pinned {
            dx_process::PinnedVar::Path(fake_pinned(name).into())
        } else {
            dx_process::PinnedVar::Unset
        }
    }

    fn run(&self, argv: &[String], cwd: &Path, env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        self.launch(argv, cwd, env, false)
    }

    fn run_hermetic(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
    ) -> io::Result<ChildStatus> {
        self.hermetic_envs.borrow_mut().push(
            env.iter()
                .map(|&(key, value)| (key.to_owned(), value.to_owned()))
                .collect(),
        );
        self.launch(argv, cwd, env, true)
    }

    fn tool_version(&self, _path: &Path) -> Option<String> {
        self.version.clone()
    }
}

fn pnpm() -> String {
    dx_families::command("javascript", "pnpm")
        .expect("pnpm")
        .to_owned()
}

fn maven_pin() -> String {
    let hub = dx_families::hub("maven").expect("setup.hubs entry maven");
    format!("@{}//:pin", hub.hub)
}

pub(super) fn fake_pinned(name: &str) -> String {
    dx_testing::hermetic_tool(name, false)
}
