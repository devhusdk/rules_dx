//! Tests that the bootstrapped dune is byte-identical across builds and runs from any root.

#[cfg(test)]
mod tests {
    use core::time::Duration;
    use std::fs;

    use dx_testing::{
        command_for, copy_executable, env_file, path_text, run_command, scratch_dir, write,
    };

    #[test]
    fn two_bootstraps_are_byte_identical() {
        let first = fs::read(env_file("DUNE_FIRST")).expect("read first dune");
        let second = fs::read(env_file("DUNE_SECOND")).expect("read second dune");
        assert!(first == second, "the two dune.exe builds differ");
    }

    #[test]
    fn dune_builds_from_another_root() {
        let ocamlc = env_file("OCAMLC");
        let bin = ocamlc.parent().expect("compiler bin directory");
        let stdlib = bin.join("../lib/ocaml");
        let root = scratch_dir("other_root");
        let dune = root.join("dune.exe");
        copy_executable(&env_file("DUNE_FIRST"), &dune);
        let project = root.join("project");
        write(&project.join("dune-project"), "(lang dune 3.0)\n");
        write(
            &project.join("dune"),
            "(executable (name main) (modes byte))\n",
        );
        write(
            &project.join("main.ml"),
            "let () = print_string (String.uppercase_ascii \"ok\")\n",
        );
        let home = root.join("home");
        fs::create_dir_all(&home).expect("home");
        let mut command = command_for(
            &dune,
            &[
                ("DUNE_CACHE", "disabled"),
                ("HOME", &path_text(&home)),
                ("OCAMLLIB", &path_text(&stdlib)),
                ("PATH", &path_text(bin)),
            ],
        )
        .expect("command");
        let _unused = command
            .current_dir(&project)
            .args(["build", "--display=quiet", "./main.bc"]);
        let run = run_command(&mut command, Duration::from_secs(120)).expect("dune runs");
        assert!(run.status.success(), "dune failed: {}", run.combined());
        assert!(project.join("_build/default/main.bc").is_file());
    }
}
