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
const LICENSE_CELL: &str = "dx-linux-x86_64";
const PURE: &str = "--@rules_go//go/config:pure";
const QUERY_TIMEOUT: Duration = Duration::from_mins(30);
const RELEASE: &str = "//deploy/private/release";
const RELEASE_ASSETS: &str = include_str!(env!("DX_RELEASE_ASSETS"));
const TOOL_TIMEOUT: Duration = Duration::from_mins(5);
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

struct Asset {
    label: &'static str,
    name: &'static str,
}

struct License {
    labels: Vec<&'static str>,
    name: &'static str,
}

struct CellAssets {
    binaries: Vec<Asset>,
    gazelle: Asset,
    licenses: Vec<License>,
    notices: Vec<Asset>,
}

impl CellAssets {
    fn of(cell: &str) -> Result<Self, String> {
        let platform = cell
            .strip_prefix("dx-")
            .unwrap_or(cell)
            .replacen('-', "_", 1);
        let mut binaries = Vec::new();
        let mut gazelle = None;
        let mut licenses = Vec::new();
        let mut notices = Vec::new();
        for line in RELEASE_ASSETS.lines() {
            match *line.split(' ').collect::<Vec<_>>().as_slice() {
                ["cell", "binary" | "shim", on, name, label] if on == platform => {
                    binaries.push(Asset { label, name });
                }
                ["cell", "notice", on, name, label] if on == platform => {
                    notices.push(Asset { label, name });
                }
                ["cell", "license", _, name, ref labels @ ..] if cell == LICENSE_CELL => {
                    licenses.push(License {
                        labels: labels.to_vec(),
                        name,
                    });
                }
                ["gazelle", "binary", on, name, label] if on == platform => {
                    gazelle = Some(Asset { label, name });
                }
                _ => {}
            }
        }
        Ok(Self {
            binaries,
            gazelle: gazelle
                .ok_or_else(|| format!("cli/prebuilt/tools.bzl ships nothing for {cell}"))?,
            licenses,
            notices,
        })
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

fn write_license(
    bazel: &Bazel,
    output_base: &Path,
    workspace: &Path,
    license: &License,
    out: &Path,
) -> Result<(), String> {
    let mut text = String::new();
    for label in &license.labels {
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
    write(&out.join(license.name), &text)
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
    assets: &CellAssets,
    archive_name: &str,
) -> Result<(PathBuf, Vec<String>), String> {
    let rebuild_base = env.temp.join("rebuild-base");
    remove_tree(&rebuild_base).map_err(|error| error.to_string())?;
    let rebuild = Bazel {
        base: Some(rebuild_base),
    };
    let no_cache = ["--disk_cache=", "--remote_cache="];
    let host_cell = format!("{RELEASE}:dx_host_cell");
    let mut rebuilt_targets = vec![host_cell.as_str()];
    rebuilt_targets.extend(assets.binaries.iter().map(|asset| asset.label));
    if symbols.is_some() {
        rebuilt_targets.push(pdb);
    }
    rebuild.build(&no_cache, &rebuilt_targets)?;
    let rebuild_root = rebuild.execution_root()?;
    let rebuilt_archive = env.temp.join(format!("rebuilt-{archive_name}"));
    copy(
        &rebuild.file(&rebuild_root, &[], &host_cell)?,
        &rebuilt_archive,
    )?;
    for asset in &assets.binaries {
        let rebuilt_binary = env.temp.join(format!("rebuilt-{}", asset.name));
        release_copy(
            &env.cell,
            &rebuild.file(&rebuild_root, &[], asset.label)?,
            &rebuilt_binary,
        )?;
        if !same_bytes(&out.join(asset.name), &rebuilt_binary)? {
            return Err(format!("{} differs between two builds", asset.name));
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
    rebuild.build(&gazelle_build, &[assets.gazelle.label])?;
    let rebuilt_gazelle = env.temp.join(format!("rebuilt-{}", assets.gazelle.name));
    release_copy(
        &env.cell,
        &rebuild.file(&rebuild_root, &[PURE], assets.gazelle.label)?,
        &rebuilt_gazelle,
    )?;
    if !same_bytes(&out.join(assets.gazelle.name), &rebuilt_gazelle)? {
        return Err(format!(
            "{} differs between two builds",
            assets.gazelle.name
        ));
    }
    rebuild.run(&["shutdown"])?;
    Ok((rebuilt_archive, qualify_symbols))
}

fn copy_assets(
    main: &Bazel,
    env: &Env,
    out: &Path,
    root: &Path,
    assets: &CellAssets,
) -> Result<(), String> {
    let output_base = main.output_base()?;
    let workspace = main.workspace()?;
    for asset in &assets.binaries {
        release_copy(
            &env.cell,
            &main.file(root, &[], asset.label)?,
            &out.join(asset.name),
        )?;
    }
    for notice in &assets.notices {
        copy(&main.file(root, &[], notice.label)?, &out.join(notice.name))?;
    }
    for license in &assets.licenses {
        write_license(main, &output_base, &workspace, license, out)?;
    }
    Ok(())
}

fn build_cell(env: &Env, out: &Path) -> Result<(), String> {
    let assets = CellAssets::of(&env.cell)?;
    let main = Bazel { base: None };
    let symbols = symbols_name(&env.cell);
    let release_targets = [
        format!("{RELEASE}:release_cell"),
        format!("{RELEASE}:release_matrix"),
        format!("{RELEASE}:dx_host_cell"),
        format!("{RELEASE}:dx_host_cell_sbom"),
    ];
    let mut targets = vec!["//cli/cli:dx"];
    targets.extend(
        assets
            .binaries
            .iter()
            .chain(&assets.notices)
            .map(|asset| asset.label),
    );
    targets.extend(release_targets.iter().map(String::as_str));
    main.build(&[], &targets)?;
    let pdb = format!("{RELEASE}:dx_host_cell_pdb");
    let pdb_sbom = format!("{RELEASE}:dx_host_cell_pdb_sbom");
    if symbols.is_some() {
        main.build(&[], &[&pdb, &pdb_sbom])?;
    }
    let gazelle_flags = [PURE];
    main.build(&gazelle_flags, &[assets.gazelle.label])?;
    let root = main.execution_root()?;
    release_copy(
        &env.cell,
        &main.file(&root, &gazelle_flags, assets.gazelle.label)?,
        &out.join(assets.gazelle.name),
    )?;
    copy_assets(&main, env, out, &root, &assets)?;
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

    let (rebuilt_archive, qualify_symbols) =
        rebuild_cell(env, out, symbols.as_deref(), &pdb, &assets, &archive_name)?;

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
    use super::{CellAssets, RELEASE_ASSETS, is_macos_arm64, source_file, symbols_name};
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

    const CELLS: [&str; 6] = [
        "dx-linux-arm64",
        "dx-linux-x86_64",
        "dx-macos-arm64",
        "dx-macos-x86_64",
        "dx-windows-arm64",
        "dx-windows-x86_64",
    ];

    fn assets(cell: &str) -> CellAssets {
        CellAssets::of(cell).expect(cell)
    }

    fn binaries(cell: &str, tool: &str) -> Vec<&'static str> {
        assets(cell)
            .binaries
            .iter()
            .map(|asset| asset.name)
            .filter(|name| name.starts_with(&format!("dx-{tool}-")))
            .collect()
    }

    #[test]
    fn the_cells_ship_every_asset_listed_for_them_once() {
        let mut shipped: Vec<&str> = CELLS
            .iter()
            .flat_map(|cell| {
                let CellAssets {
                    binaries,
                    gazelle,
                    licenses,
                    notices,
                } = assets(cell);
                binaries
                    .iter()
                    .chain(&notices)
                    .map(|asset| asset.name)
                    .chain(licenses.iter().map(|license| license.name))
                    .chain([gazelle.name])
                    .collect::<Vec<_>>()
            })
            .collect();
        let mut listed: Vec<&str> = RELEASE_ASSETS
            .lines()
            .map(|line| line.split(' ').collect::<Vec<_>>())
            .filter(|words| matches!(words[0], "cell" | "gazelle") && words[1] != "dx")
            .map(|words| words[3])
            .collect();
        shipped.sort_unstable();
        listed.sort_unstable();
        assert_eq!(shipped, listed);
    }

    #[test]
    fn a_cell_ships_the_assets_of_its_own_platform() {
        assert_eq!(
            assets("dx-linux-x86_64").gazelle.name,
            "dx-gazelle-linux-x86_64"
        );
        assert_eq!(
            binaries("dx-windows-arm64", "launcher"),
            ["dx-launcher-windows-arm64"]
        );
        assert_eq!(
            binaries("dx-macos-arm64", "runtime"),
            ["dx-runtime-macos-arm64"]
        );
        assert!(
            assets("dx-linux-arm64")
                .notices
                .iter()
                .any(|notice| notice.name == "dx-quality-exec-linux-arm64-LICENSE")
        );
        assert_eq!(
            CellAssets::of("dx-linux-riscv64").err().as_deref(),
            Some("cli/prebuilt/tools.bzl ships nothing for dx-linux-riscv64")
        );
    }

    #[test]
    fn the_shim_ships_with_an_exe_suffix_on_windows_only() {
        for (cell, shim) in [
            ("dx-linux-arm64", "dx-shim-linux-arm64"),
            ("dx-macos-arm64", "dx-shim-macos-arm64"),
            ("dx-windows-x86_64", "dx-shim-windows-x86_64.exe"),
        ] {
            assert_eq!(binaries(cell, "shim"), [shim]);
        }
    }

    #[test]
    fn only_windows_cells_ship_msvc_link() {
        for cell in CELLS {
            assert_eq!(
                !binaries(cell, "msvc-link").is_empty(),
                cell.starts_with("dx-windows-"),
                "{cell}"
            );
        }
    }

    #[test]
    fn native_licenses_ship_from_linux_x86_64_only() {
        for cell in CELLS {
            let licenses: Vec<_> = assets(cell)
                .licenses
                .iter()
                .map(|license| license.name)
                .collect();
            let expected: &[&str] = if cell == "dx-linux-x86_64" {
                &["dx-ldoc-main-LICENSE"]
            } else {
                &[]
            };
            assert_eq!(licenses, expected, "{cell}");
        }
    }

    #[test]
    fn only_the_launcher_the_runtime_and_the_shim_ship_without_a_licence() {
        let CellAssets {
            binaries,
            licenses,
            notices,
            ..
        } = assets("dx-linux-x86_64");
        let stems: Vec<&str> = notices
            .iter()
            .map(|notice| notice.name)
            .chain(licenses.iter().map(|license| license.name))
            .filter_map(|name| name.strip_suffix("-LICENSE"))
            .collect();
        let unlicensed: Vec<_> = binaries
            .iter()
            .map(|asset| asset.name)
            .filter(|name| !stems.iter().any(|stem| name.starts_with(stem)))
            .collect();
        assert_eq!(
            unlicensed,
            [
                "dx-launcher-linux-x86_64",
                "dx-runtime-linux-x86_64",
                "dx-shim-linux-x86_64"
            ]
        );
    }
}
