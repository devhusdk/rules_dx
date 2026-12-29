#[cfg(test)]
mod tests {
    use dx_testing::{
        command_for, env_file, env_files, path_text, run_command, scratch_dir, write,
    };
    use std::fs;
    use std::path::{Path, PathBuf};

    fn read_typed_trees(name: &str, print: &str, trees: &[PathBuf]) -> String {
        let bin = env_file("OCAMLC")
            .parent()
            .expect("compiler bin directory")
            .to_path_buf();
        let script = scratch_dir(name).join("read.ml");
        write(
            &script,
            &format!(
                "let () = Array.iteri (fun i f -> if i > 0 then let cmt = Cmt_format.read_cmt f in {print}) Sys.argv\n"
            ),
        );
        let stdlib = bin.join("../lib/ocaml");
        let ocaml = bin.join(format!("ocaml{}", std::env::consts::EXE_SUFFIX));
        let mut command =
            command_for(&ocaml, &[("OCAMLLIB", &path_text(&stdlib))]).expect("command");
        let _unused = command
            .args(["-I", "+compiler-libs", "ocamlcommon.cma"])
            .arg(&script)
            .args(trees);
        let run = run_command(&mut command).expect("ocaml runs");
        assert!(run.status.success(), "ocaml failed: {}", run.combined());
        run.stdout.replace('\r', "")
    }

    fn typed_trees_below(path: &Path, found: &mut Vec<PathBuf>) {
        if path.is_dir() {
            for entry in fs::read_dir(path).expect("a readable tree") {
                typed_trees_below(&entry.expect("an entry").path(), found);
            }
        } else if path
            .extension()
            .is_some_and(|ext| ext == "cmt" || ext == "cmti")
        {
            found.push(path.to_path_buf());
        }
    }

    #[test]
    fn a_dune_library_records_no_path_of_the_building_machine() {
        let mut trees = Vec::new();
        for output in env_files("DUNE_LIBRARY") {
            typed_trees_below(&output, &mut trees);
        }
        assert!(!trees.is_empty(), "farewell writes no typed tree");
        let printed = read_typed_trees(
            "loadpath",
            "let paths = cmt.Cmt_format.cmt_loadpath in List.iter print_endline (paths.Load_path.visible @ paths.Load_path.hidden); Array.iter print_endline cmt.Cmt_format.cmt_args",
            &trees,
        );
        assert!(printed.contains("/dx/root"), "{printed}");
        for line in printed.lines() {
            assert!(
                line.starts_with("/dx/") || !Path::new(line).is_absolute(),
                "{line}"
            );
        }
    }

    #[test]
    fn typed_trees_record_the_mapped_root() {
        let trees: Vec<_> = env_files("TYPED_TREES")
            .into_iter()
            .filter(|path| {
                path.extension()
                    .is_some_and(|ext| ext == "cmt" || ext == "cmti")
            })
            .collect();
        assert_eq!(
            trees.len(),
            3,
            "want a sys .cmt, a vm .cmt and a .cmti: {trees:?}"
        );
        let printed = read_typed_trees(
            "builddir",
            "print_endline cmt.Cmt_format.cmt_builddir",
            &trees,
        );
        assert_eq!(
            printed,
            "/dx/root\n".repeat(trees.len()),
            "{trees:?}"
        );
    }
}
