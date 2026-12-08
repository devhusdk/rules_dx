//! Tests that typed trees record a fixed build directory, not the sandbox they were compiled in.

#[cfg(test)]
mod tests {
    use core::time::Duration;

    use dx_testing::{
        command_for, env_file, env_files, path_text, run_command, scratch_dir, write,
    };

    #[test]
    fn typed_trees_record_the_mapped_root() {
        let bin = env_file("OCAMLC")
            .parent()
            .expect("compiler bin directory")
            .to_path_buf();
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
        let script = scratch_dir("builddir").join("builddir.ml");
        write(
            &script,
            "let () = Array.iteri (fun i f -> if i > 0 then print_endline (Cmt_format.read_cmt f).Cmt_format.cmt_builddir) Sys.argv\n",
        );
        let stdlib = bin.join("../lib/ocaml");
        let mut command =
            command_for(&bin.join("ocaml"), &[("OCAMLLIB", &path_text(&stdlib))]).expect("command");
        let _unused = command
            .args(["-I", "+compiler-libs", "ocamlcommon.cma"])
            .arg(&script)
            .args(&trees);
        let run = run_command(&mut command, Duration::from_secs(60)).expect("ocaml runs");
        assert!(run.status.success(), "ocaml failed: {}", run.combined());
        assert_eq!(run.stdout, "/dx/root\n".repeat(trees.len()), "{trees:?}");
    }
}
