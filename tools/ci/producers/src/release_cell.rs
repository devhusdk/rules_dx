use core::iter;
use core::time::Duration;
use std::env;
use std::fs;
#[cfg(unix)]
use std::fs::Permissions;
use std::path::{Path, PathBuf};
use std::process::Command;

use dx_process_core::capture::{run_captured, run_checked};
use dx_process_core::lifecycle::{Exit, run_command_streamed};
use dx_tool_sys::fs::remove_tree;

const BAZEL: &str = "bazel";
const CODESIGN: &str = "codesign";
const CONFIG: &str = "--config=dx_build_release";
const GAZELLE: &str = "@dx_gazelle//:gazelle";
const LAUNCHER: &str = "//cli/launcher:exec_launcher";
const SHIM: &str = "//cli/shim:dx_shim_bin";
const LICENSE_CELL: &str = "dx-linux-x86_64";
const NATIVE_TOOLS: [Tool; 8] = [
    Tool {
        label: "//tools/docs/lua:ldoc_main",
        licenses: &[
            "//lua/private:lua_LICENSE.txt",
            "@dx_luafilesystem//:LICENSE",
        ],
        name: "ldoc-main",
        notice: None,
    },
    noticed(
        "buf-diff",
        "//core/quality/tools/diff:buf_diff",
        "//deploy/private/release:buf_diff_notice",
    ),
    noticed(
        "quality-exec",
        "//core/quality/exec:quality_exec",
        "//deploy/private/release:quality_exec_notice",
    ),
    noticed(
        "quality-markdown",
        "//core/quality/markdown:quality_markdown",
        "//deploy/private/release:quality_markdown_notice",
    ),
    noticed(
        "quality-notebook",
        "//core/quality/notebook:quality_notebook",
        "//deploy/private/release:quality_notebook_notice",
    ),
    noticed(
        "quality-xml",
        "//core/quality/tools/xml:quality_xml",
        "//deploy/private/release:quality_xml_notice",
    ),
    noticed(
        "terraform-preflight",
        "//core/quality/adapter/preflight:terraform_preflight",
        "//deploy/private/release:terraform_preflight_notice",
    ),
    Tool {
        label: "//cli/runtime:dx_runtime",
        licenses: &[],
        name: "runtime",
        notice: None,
    },
];
const PURE: &str = "--@rules_go//go/config:pure";
const QUERY_TIMEOUT: Duration = Duration::from_mins(30);
const RELEASE: &str = "//deploy/private/release";
const TOOL_TIMEOUT: Duration = Duration::from_mins(5);
const WINDOWS_TOOLS: [Tool; 1] = [Tool {
    label: "//rust/private/tools/msvc_paths:msvc_link",
    licenses: &[],
    name: "msvc-link",
    notice: None,
}];

struct Bazel {
    base: Option<PathBuf>,
}

struct Env {
    accept_licenses: String,
    cell: String,
    job: String,
    run_id: String,
    sha: String,
    temp: PathBuf,
    workflow_ref: String,
    workflow_sha: String,
    workspace: PathBuf,
}

struct QualifyInputs<'inputs> {
    archive: &'inputs Path,
    matrix: &'inputs Path,
    qualify_symbols: &'inputs [String],
    rebuilt_archive: &'inputs Path,
    tool: &'inputs Path,
    version: &'inputs str,
}

struct Tool {
    label: &'static str,
    licenses: &'static [&'static str],
    name: &'static str,
    notice: Option<&'static str>,
}

const fn noticed(name: &'static str, label: &'static str, notice: &'static str) -> Tool {
    Tool {
        label,
        licenses: &[],
        name,
        notice: Some(notice),
    }
}

impl Bazel {
    fn build(&self, flags: &[&str], targets: &[&str]) -> Result<(), String> {
        let mut args = vec!["build", CONFIG];
        args.extend_from_slice(flags);
        args.extend_from_slice(targets);
        self.run(&args)
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(BAZEL);
        if let Some(base) = self.base.as_ref() {
            let _configured: &mut Command =
                command.arg(format!("--output_base={}", base.display()));
        }
        let _configured: &mut Command = command.args(args);
        command
    }

    fn exec_path(&self, flags: &[&str], target: &str) -> Result<String, String> {
        let mut args = vec!["cquery", CONFIG];
        args.extend_from_slice(flags);
        args.extend_from_slice(&["--output=files", target]);
        self.output(&args)
    }

    fn execution_root(&self) -> Result<PathBuf, String> {
        self.output(&["info", CONFIG, "execution_root"])
            .map(PathBuf::from)
    }

    fn file(&self, root: &Path, flags: &[&str], target: &str) -> Result<PathBuf, String> {
        Ok(root.join(self.exec_path(flags, &format!("config({target}, target)"))?))
    }

    fn output(&self, args: &[&str]) -> Result<String, String> {
        run_output(&mut self.command(args), QUERY_TIMEOUT)
    }

    fn output_base(&self) -> Result<PathBuf, String> {
        self.output(&["info", CONFIG, "output_base"])
            .map(PathBuf::from)
    }

    fn run(&self, args: &[&str]) -> Result<(), String> {
        let exit = streamed(&self.command(args))?;
        if exit == Exit::Code(0) {
            Ok(())
        } else {
            Err(format!("bazel {} failed: {exit:?}", args.join(" ")))
        }
    }

    fn source(&self, output_base: &Path, workspace: &Path, label: &str) -> Result<PathBuf, String> {
        source_file(output_base, workspace, &self.exec_path(&[], label)?)
    }

    fn workspace(&self) -> Result<PathBuf, String> {
        self.output(&["info", CONFIG, "workspace"])
            .map(PathBuf::from)
    }
}

impl Env {
    fn read() -> Result<Self, String> {
        let env = Self {
            accept_licenses: env::var("ACCEPT_LICENSES").unwrap_or_default(),
            cell: var("CELL")?,
            job: var("JOB")?,
            run_id: var("RUN_ID")?,
            sha: var("SHA")?,
            temp: PathBuf::from(var("RUNNER_TEMP")?),
            workflow_ref: var("WORKFLOW_REF")?,
            workflow_sha: var("WORKFLOW_SHA")?,
            workspace: PathBuf::from(var("GITHUB_WORKSPACE")?),
        };
        if env.workflow_ref.is_empty() || env.workflow_sha.is_empty() {
            return Err("job.workflow_ref or job.workflow_sha is empty".to_owned());
        }
        Ok(env)
    }
}

fn var(name: &str) -> Result<String, String> {
    env::var(name).map_err(|error| format!("release-cell: set {name}: {error}"))
}

fn source_file(output_base: &Path, workspace: &Path, exec_path: &str) -> Result<PathBuf, String> {
    if exec_path.starts_with("external/") {
        Ok(output_base.join(exec_path))
    } else if exec_path.starts_with("bazel-out/") || Path::new(exec_path).is_absolute() {
        Err(format!("{exec_path} is not a source file"))
    } else {
        Ok(workspace.join(exec_path))
    }
}

fn copy(from: &Path, to: &Path) -> Result<(), String> {
    fs::copy(from, to)
        .map(|_| ())
        .map_err(|error| format!("copy {} to {}: {error}", from.display(), to.display()))
}

fn release_copy(cell: &str, from: &Path, to: &Path) -> Result<(), String> {
    copy(from, to)?;
    if !is_macos_arm64(cell) || codesign(&["--verify", "--strict"], to)? {
        return Ok(());
    }
    make_writable(to)?;
    if !codesign(&["--sign", "-"], to)? || !codesign(&["--verify", "--strict"], to)? {
        return Err(format!("ad-hoc signing {} failed", to.display()));
    }
    Ok(())
}

fn is_macos_arm64(cell: &str) -> bool {
    cell == "dx-macos-arm64"
}

#[cfg(unix)]
fn make_writable(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt as _;
    let mode = fs::metadata(path)
        .map_err(|error| format!("stat {}: {error}", path.display()))?
        .permissions()
        .mode();
    fs::set_permissions(path, Permissions::from_mode(mode | 0o200))
        .map_err(|error| format!("chmod u+w {}: {error}", path.display()))
}

#[cfg(not(unix))]
fn make_writable(_path: &Path) -> Result<(), String> {
    Err("ad-hoc signing runs only on a macOS cell".to_owned())
}

fn codesign(args: &[&str], path: &Path) -> Result<bool, String> {
    run_captured(Command::new(CODESIGN).args(args).arg(path), TOOL_TIMEOUT)
        .map(|run| run.success())
        .map_err(|error| error.to_string())
}

fn checksum_line(file: &Path, name: &str) -> Result<String, String> {
    Ok(format!("{}  {name}\n", dx_testing::sha256_file(file)?))
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    fs::write(path, text).map_err(|error| format!("write {}: {error}", path.display()))
}

fn name_of(path: &Path) -> Result<String, String> {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .ok_or_else(|| format!("{} has no file name", path.display()))
}

fn symbols_name(cell: &str) -> Option<String> {
    cell.starts_with("dx-windows-")
        .then(|| format!("{cell}-pdb.zip"))
}

fn tool_asset_name(tool: &str, cell: &str) -> String {
    format!("dx-{tool}-{}", cell.strip_prefix("dx-").unwrap_or(cell))
}

fn notice_asset_name(tool: &str, cell: &str) -> String {
    format!("{}-LICENSE", tool_asset_name(tool, cell))
}

fn shim_asset_name(cell: &str) -> String {
    let exe = if cell.starts_with("dx-windows-") {
        ".exe"
    } else {
        ""
    };
    format!("{}{exe}", tool_asset_name("shim", cell))
}

fn host_binaries(cell: &str) -> [(&'static str, String); 2] {
    [
        (LAUNCHER, tool_asset_name("launcher", cell)),
        (SHIM, shim_asset_name(cell)),
    ]
}

fn cell_tools(cell: &str) -> Vec<&'static Tool> {
    let windows: &'static [Tool] = if cell.starts_with("dx-windows-") {
        &WINDOWS_TOOLS
    } else {
        &[]
    };
    NATIVE_TOOLS.iter().chain(windows).collect()
}

fn native_licenses(cell: &str) -> Vec<&'static Tool> {
    if cell == LICENSE_CELL {
        NATIVE_TOOLS
            .iter()
            .filter(|tool| !tool.licenses.is_empty())
            .collect()
    } else {
        Vec::new()
    }
}

fn write_license(
    bazel: &Bazel,
    output_base: &Path,
    workspace: &Path,
    tool: &Tool,
    out: &Path,
) -> Result<(), String> {
    let mut text = String::new();
    for label in tool.licenses {
        let path = bazel.source(output_base, workspace, label)?;
        let part = fs::read_to_string(&path)
            .map_err(|error| format!("read {}: {error}", path.display()))?;
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(&part);
        if !text.ends_with('\n') {
            text.push('\n');
        }
    }
    write(&out.join(format!("dx-{}-LICENSE", tool.name)), &text)
}

fn same_bytes(left: &Path, right: &Path) -> Result<bool, String> {
    let read =
        |path: &Path| fs::read(path).map_err(|error| format!("read {}: {error}", path.display()));
    Ok(read(left)? == read(right)?)
}

fn rebuild_cell(
    env: &Env,
    out: &Path,
    symbols: Option<&str>,
    pdb: &str,
    gazelle_asset: &str,
    archive_name: &str,
) -> Result<(PathBuf, Vec<String>), String> {
    let rebuild_base = env.temp.join("rebuild-base");
    remove_tree(&rebuild_base).map_err(|error| error.to_string())?;
    let rebuild = Bazel {
        base: Some(rebuild_base),
    };
    let no_cache = ["--disk_cache=", "--remote_cache="];
    let mut target_labels = vec![
        format!("{RELEASE}:dx_host_cell"),
        LAUNCHER.to_owned(),
        SHIM.to_owned(),
    ];
    target_labels.extend(
        cell_tools(&env.cell)
            .iter()
            .map(|tool| tool.label.to_owned()),
    );
    if symbols.is_some() {
        target_labels.push(pdb.to_owned());
    }
    let rebuilt_targets: Vec<&str> = target_labels.iter().map(String::as_str).collect();
    rebuild.build(&no_cache, &rebuilt_targets)?;
    let rebuild_root = rebuild.execution_root()?;
    let rebuilt_archive = env.temp.join(format!("rebuilt-{archive_name}"));
    copy(
        &rebuild.file(&rebuild_root, &[], &format!("{RELEASE}:dx_host_cell"))?,
        &rebuilt_archive,
    )?;
    for (label, asset) in host_binaries(&env.cell) {
        let rebuilt_binary = env.temp.join(format!("rebuilt-{asset}"));
        release_copy(
            &env.cell,
            &rebuild.file(&rebuild_root, &[], label)?,
            &rebuilt_binary,
        )?;
        if !same_bytes(&out.join(&asset), &rebuilt_binary)? {
            return Err(format!("{asset} differs between two builds"));
        }
    }
    for tool in cell_tools(&env.cell) {
        let asset = tool_asset_name(tool.name, &env.cell);
        let rebuilt_tool = env.temp.join(format!("rebuilt-{asset}"));
        release_copy(
            &env.cell,
            &rebuild.file(&rebuild_root, &[], tool.label)?,
            &rebuilt_tool,
        )?;
        if !same_bytes(&out.join(&asset), &rebuilt_tool)? {
            return Err(format!("{asset} differs between two builds"));
        }
    }
    let qualify_symbols = match symbols {
        Some(asset) => {
            let rebuilt_symbols = env.temp.join(format!("rebuilt-{asset}"));
            copy(&rebuild.file(&rebuild_root, &[], pdb)?, &rebuilt_symbols)?;
            vec![
                "--symbols".to_owned(),
                out.join(asset).display().to_string(),
                "--symbols-rebuild".to_owned(),
                rebuilt_symbols.display().to_string(),
            ]
        }
        None => Vec::new(),
    };
    let mut gazelle_build = vec![PURE];
    gazelle_build.extend_from_slice(&no_cache);
    rebuild.build(&gazelle_build, &[GAZELLE])?;
    let rebuilt_gazelle = env.temp.join(format!("rebuilt-{gazelle_asset}"));
    release_copy(
        &env.cell,
        &rebuild.file(&rebuild_root, &[PURE], GAZELLE)?,
        &rebuilt_gazelle,
    )?;
    if !same_bytes(&out.join(gazelle_asset), &rebuilt_gazelle)? {
        return Err(format!("{gazelle_asset} differs between two builds"));
    }
    rebuild.run(&["shutdown"])?;
    Ok((rebuilt_archive, qualify_symbols))
}

fn copy_tools(main: &Bazel, env: &Env, out: &Path, root: &Path) -> Result<(), String> {
    let output_base = main.output_base()?;
    let workspace = main.workspace()?;
    for tool in cell_tools(&env.cell) {
        release_copy(
            &env.cell,
            &main.file(root, &[], tool.label)?,
            &out.join(tool_asset_name(tool.name, &env.cell)),
        )?;
        if let Some(notice) = tool.notice {
            copy(
                &main.file(root, &[], notice)?,
                &out.join(notice_asset_name(tool.name, &env.cell)),
            )?;
        }
    }
    for tool in native_licenses(&env.cell) {
        write_license(main, &output_base, &workspace, tool, out)?;
    }
    Ok(())
}

fn build_cell(env: &Env, out: &Path) -> Result<(), String> {
    let main = Bazel { base: None };
    let symbols = symbols_name(&env.cell);
    let release_targets = [
        format!("{RELEASE}:release_cell"),
        format!("{RELEASE}:release_matrix"),
        format!("{RELEASE}:dx_host_cell"),
        format!("{RELEASE}:dx_host_cell_sbom"),
    ];
    let mut targets = vec!["//cli/cli:dx", LAUNCHER, SHIM];
    targets.extend(
        cell_tools(&env.cell)
            .iter()
            .flat_map(|tool| iter::once(tool.label).chain(tool.notice)),
    );
    targets.extend(release_targets.iter().map(String::as_str));
    main.build(&[], &targets)?;
    let pdb = format!("{RELEASE}:dx_host_cell_pdb");
    let pdb_sbom = format!("{RELEASE}:dx_host_cell_pdb_sbom");
    if symbols.is_some() {
        main.build(&[], &[&pdb, &pdb_sbom])?;
    }
    let gazelle_flags = [PURE];
    main.build(&gazelle_flags, &[GAZELLE])?;
    let root = main.execution_root()?;
    let gazelle_asset = tool_asset_name("gazelle", &env.cell);
    release_copy(
        &env.cell,
        &main.file(&root, &gazelle_flags, GAZELLE)?,
        &out.join(&gazelle_asset),
    )?;
    for (label, asset) in host_binaries(&env.cell) {
        release_copy(&env.cell, &main.file(&root, &[], label)?, &out.join(asset))?;
    }
    copy_tools(&main, env, out, &root)?;
    let dx = main.file(&root, &[], "//cli/cli:dx")?;
    if is_macos_arm64(&env.cell) && !codesign(&["--verify", "--strict"], &dx)? {
        return Err(format!(
            "{} has no code signature; the macOS arm64 archive ships the linker-signed dx",
            dx.display()
        ));
    }
    let tool = main.file(&root, &[], &format!("{RELEASE}:release_cell"))?;
    let matrix = main.file(&root, &[], &format!("{RELEASE}:release_matrix"))?;
    let built = main.file(&root, &[], &format!("{RELEASE}:dx_host_cell"))?;
    let version = run_output(
        Command::new(&tool).args(["version", "--exe"]).arg(dx),
        TOOL_TIMEOUT,
    )?;
    let archive_name = name_of(&built)?;
    let archive = out.join(&archive_name);
    copy(&built, &archive)?;
    copy(
        &main.file(&root, &[], &format!("{RELEASE}:dx_host_cell_sbom"))?,
        &out.join(format!("{archive_name}.spdx.json")),
    )?;
    write(
        &out.join(format!("{archive_name}.sha256")),
        &checksum_line(&archive, &archive_name)?,
    )?;
    if let Some(asset) = symbols.as_ref() {
        let target = out.join(asset);
        copy(&main.file(&root, &[], &pdb)?, &target)?;
        copy(
            &main.file(&root, &[], &pdb_sbom)?,
            &out.join(format!("{asset}.spdx.json")),
        )?;
        write(
            &out.join(format!("{asset}.sha256")),
            &checksum_line(&target, asset)?,
        )?;
    }

    let (rebuilt_archive, qualify_symbols) = rebuild_cell(
        env,
        out,
        symbols.as_deref(),
        &pdb,
        &gazelle_asset,
        &archive_name,
    )?;

    let inputs = QualifyInputs {
        archive: &archive,
        matrix: &matrix,
        qualify_symbols: &qualify_symbols,
        rebuilt_archive: &rebuilt_archive,
        tool: &tool,
        version: &version,
    };
    qualify_cell(env, out, &inputs)
}

fn qualify_cell(env: &Env, out: &Path, inputs: &QualifyInputs<'_>) -> Result<(), String> {
    let mut qualify = Command::new(inputs.tool);
    let _configured: &mut Command = qualify
        .arg("qualify")
        .arg("--matrix")
        .arg(inputs.matrix)
        .args(["--cell", &env.cell])
        .arg("--archive")
        .arg(inputs.archive)
        .arg("--rebuild")
        .arg(inputs.rebuilt_archive)
        .arg("--work")
        .arg(env.temp.join("qualify-work"))
        .args(["--sha", &env.sha])
        .args(["--version", inputs.version])
        .args(["--workflow-ref", &env.workflow_ref])
        .args(["--workflow-sha", &env.workflow_sha])
        .args(["--run-id", &env.run_id])
        .args(["--job", &env.job])
        .arg("--consumer")
        .arg(env.workspace.join("deploy/private/release/consumer"))
        .arg("--checkout")
        .arg(&env.workspace);
    if !env.accept_licenses.is_empty() {
        let _accepted: &mut Command = qualify.args(["--accept-licenses", &env.accept_licenses]);
    }
    let _finished: &mut Command = qualify
        .arg("--out")
        .arg(out.join(format!("{}.json", env.cell)))
        .args(inputs.qualify_symbols);
    let exit = streamed(&qualify)?;
    if exit == Exit::Code(0) {
        Ok(())
    } else {
        Err(format!("release_cell qualify failed: {exit:?}"))
    }
}

fn streamed(command: &Command) -> Result<Exit, String> {
    run_command_streamed(command)
        .map_err(|error| format!("spawn {}: {error}", command.get_program().to_string_lossy()))
}

fn run_output(command: &mut Command, timeout: Duration) -> Result<String, String> {
    let out = run_checked(command, timeout).map_err(|error| error.to_string())?;
    Ok(out.stdout_text().trim().to_owned())
}

pub(crate) fn cell(args: &[String]) -> Result<(), String> {
    let (Some(target), 1) = (args.first(), args.len()) else {
        return Err("usage: producers_bin --release-cell OUT".to_owned());
    };
    let env = Env::read()?;
    let out = PathBuf::from(target);
    remove_tree(&out).map_err(|error| error.to_string())?;
    fs::create_dir_all(&out).map_err(|error| format!("create {}: {error}", out.display()))?;
    build_cell(&env, &out)
}

#[cfg(test)]
mod tests {
    use super::{
        NATIVE_TOOLS, cell_tools, is_macos_arm64, native_licenses, notice_asset_name,
        shim_asset_name, source_file, symbols_name, tool_asset_name,
    };
    use std::path::Path;

    #[test]
    fn source_files_resolve_under_the_output_base_or_the_workspace() {
        let base = Path::new("/base");
        let workspace = Path::new("/workspace");
        assert_eq!(
            source_file(base, workspace, "external/+ext+jvm_tree_sitter/LICENSE"),
            Ok(base.join("external/+ext+jvm_tree_sitter/LICENSE"))
        );
        assert_eq!(
            source_file(base, workspace, "lua/private/lua_LICENSE.txt"),
            Ok(workspace.join("lua/private/lua_LICENSE.txt"))
        );
        assert_eq!(
            source_file(base, workspace, "bazel-out/x64_windows-opt/bin/a.dll"),
            Err("bazel-out/x64_windows-opt/bin/a.dll is not a source file".to_owned())
        );
    }

    #[test]
    fn only_macos_arm64_cells_sign() {
        assert!(is_macos_arm64("dx-macos-arm64"));
        assert!(!is_macos_arm64("dx-macos-x86_64"));
        assert!(!is_macos_arm64("dx-linux-arm64"));
        assert!(!is_macos_arm64("dx-windows-arm64"));
    }

    #[test]
    fn only_windows_cells_ship_symbols() {
        assert_eq!(
            symbols_name("dx-windows-x86_64").as_deref(),
            Some("dx-windows-x86_64-pdb.zip")
        );
        assert_eq!(symbols_name("dx-linux-x86_64"), None);
    }

    #[test]
    fn tool_assets_drop_the_dx_prefix() {
        assert_eq!(
            tool_asset_name("gazelle", "dx-linux-x86_64"),
            "dx-gazelle-linux-x86_64"
        );
        assert_eq!(
            tool_asset_name("launcher", "dx-windows-arm64"),
            "dx-launcher-windows-arm64"
        );
        assert_eq!(
            tool_asset_name("runtime", "dx-macos-arm64"),
            "dx-runtime-macos-arm64"
        );
        assert_eq!(
            tool_asset_name("ldoc-main", "dx-windows-arm64"),
            "dx-ldoc-main-windows-arm64"
        );
        assert_eq!(
            notice_asset_name("quality-exec", "dx-linux-arm64"),
            "dx-quality-exec-linux-arm64-LICENSE"
        );
    }

    #[test]
    fn the_shim_ships_with_an_exe_suffix_on_windows_only() {
        assert_eq!(shim_asset_name("dx-linux-arm64"), "dx-shim-linux-arm64");
        assert_eq!(shim_asset_name("dx-macos-arm64"), "dx-shim-macos-arm64");
        assert_eq!(
            shim_asset_name("dx-windows-x86_64"),
            "dx-shim-windows-x86_64.exe"
        );
    }

    #[test]
    fn only_windows_cells_ship_msvc_link() {
        let tools = |cell| {
            cell_tools(cell)
                .iter()
                .map(|tool| tool.name)
                .collect::<Vec<_>>()
        };
        for cell in ["dx-windows-arm64", "dx-windows-x86_64"] {
            assert_eq!(
                tools(cell),
                [
                    "ldoc-main",
                    "buf-diff",
                    "quality-exec",
                    "quality-markdown",
                    "quality-notebook",
                    "quality-xml",
                    "terraform-preflight",
                    "runtime",
                    "msvc-link"
                ],
                "{cell}"
            );
        }
        for cell in ["dx-linux-arm64", "dx-linux-x86_64", "dx-macos-arm64"] {
            assert_eq!(
                tools(cell),
                [
                    "ldoc-main",
                    "buf-diff",
                    "quality-exec",
                    "quality-markdown",
                    "quality-notebook",
                    "quality-xml",
                    "terraform-preflight",
                    "runtime"
                ],
                "{cell}"
            );
        }
    }

    #[test]
    fn native_licenses_ship_from_linux_x86_64_only() {
        let tools = |cell| {
            native_licenses(cell)
                .iter()
                .map(|tool| tool.name)
                .collect::<Vec<_>>()
        };
        assert_eq!(tools("dx-linux-x86_64"), ["ldoc-main"]);
        for cell in [
            "dx-linux-arm64",
            "dx-macos-arm64",
            "dx-windows-arm64",
            "dx-windows-x86_64",
        ] {
            assert!(tools(cell).is_empty(), "{cell}");
        }
    }

    #[test]
    fn only_the_dx_runtime_ships_without_a_licence() {
        let unlicensed: Vec<_> = NATIVE_TOOLS
            .iter()
            .filter(|tool| tool.licenses.is_empty() && tool.notice.is_none())
            .map(|tool| tool.name)
            .collect();
        assert_eq!(unlicensed, ["runtime"]);
    }
}
