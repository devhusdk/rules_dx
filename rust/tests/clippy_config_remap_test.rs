#[cfg(test)]
mod tests {
    use std::env;
    use std::fs;
    use std::path::{Path, PathBuf};

    fn runfile(var: &str) -> PathBuf {
        let key = env::var(var).expect("the runfile variable must be set");
        dx_testing::rlocation(&key).expect("the tool must resolve from runfiles")
    }

    fn run(label: &str, execroot: &Path, conf: &str, remap: bool) {
        fs::create_dir_all(execroot.join("pkg/deep")).expect("dirs");
        fs::write(
            execroot.join("pkg/deep/lib.rs"),
            "#![feature(no_core)]\n#![no_core]\n",
        )
        .expect("lib");
        let driver = runfile("CLIPPY_DRIVER");
        let confdir = format!("${{pwd}}/{conf}");
        let file = format!("{conf}/.clippy.toml");
        let mut command = dx_testing::command_for(
            &runfile("PROCESS_WRAPPER"),
            &[
                ("CLIPPY_CONF_DIR", confdir.as_str()),
                ("RUSTC_BOOTSTRAP", "1"),
            ],
        )
        .expect("wrapper");
        let _: &mut _ = command.current_dir(execroot).args([
            "--subst",
            "pwd=${pwd}",
            "--subst",
            "exec_root=${exec_root}",
            "--subst",
            "output_base=${output_base}",
        ]);
        if remap {
            let _: &mut _ = command.args(["--remap-canonical-path", &file]);
        }
        let run = dx_testing::run_command(command.arg("--").arg(driver).args([
            "rustc",
            "pkg/deep/lib.rs",
            "--crate-name=lib",
            "--crate-type=lib",
            "--emit=metadata=lib.rmeta,dep-info=lib.d",
            "--remap-path-prefix=${output_base}=.",
            "--remap-path-prefix=${pwd}=.",
            "--remap-path-prefix=${exec_root}=.",
        ]))
        .expect("start");
        let bytes = fs::read(execroot.join("lib.rmeta")).unwrap_or_default();
        let sum = bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
            (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3)
        });
        eprintln!(
            "EXP {label} code={:?} remap={remap} sum={sum:x} len={} cwd={}",
            run.status.code(),
            bytes.len(),
            execroot.display()
        );
        eprintln!(
            "EXP {label} deps {:?}",
            fs::read_to_string(execroot.join("lib.d"))
        );
        eprintln!(
            "EXP {label} canonical {:?} stderr {}",
            fs::canonicalize(execroot.join(&file)),
            run.stderr
        );
    }

    #[test]
    fn experiment() {
        let conf = "external/rules_rs++rules_rust+rules_rust/rust/settings";
        for round in ["one", "two"] {
            let (_dir, root) = dx_testing::canonical_tempdir("exp");
            let base = PathBuf::from(root.to_str().unwrap().trim_start_matches(r"\\?\"));
            let store = base.join("store");
            fs::create_dir_all(store.join("rust/settings")).unwrap();
            fs::write(store.join("rust/settings/.clippy.toml"), "").unwrap();
            for remap in [true, false] {
                let plain = base.join(format!("plain{remap}"));
                fs::create_dir_all(plain.join(conf)).unwrap();
                fs::write(plain.join(conf).join(".clippy.toml"), "").unwrap();
                run(&format!("{round} plain"), &plain, conf, remap);
                let hard = base.join(format!("hard{remap}"));
                fs::create_dir_all(hard.join(conf)).unwrap();
                dx_os_sys_core::fs::link_file(
                    &store.join("rust/settings/.clippy.toml"),
                    &hard.join(conf).join(".clippy.toml"),
                )
                .unwrap();
                run(&format!("{round} hard"), &hard, conf, remap);
                let junction = base.join(format!("junction{remap}"));
                fs::create_dir_all(junction.join("external")).unwrap();
                dx_os_sys_core::fs::link_dir(
                    &store,
                    &junction.join("external/rules_rs++rules_rust+rules_rust"),
                )
                .unwrap();
                run(&format!("{round} junction"), &junction, conf, remap);
            }
            let none = base.join("none");
            fs::create_dir_all(none.join(conf)).unwrap();
            run(&format!("{round} none"), &none, conf, false);
            let verb = root.join("verbatim");
            fs::create_dir_all(
                verb.join("external")
                    .join("rules_rs++rules_rust+rules_rust")
                    .join("rust")
                    .join("settings"),
            )
            .unwrap();
            fs::write(base.join("verbatim").join(conf).join(".clippy.toml"), "").unwrap();
            run(&format!("{round} verbatim"), &verb, conf, true);
        }
        let _keep: &Path = Path::new("");
        panic!("show the output");
    }
}
