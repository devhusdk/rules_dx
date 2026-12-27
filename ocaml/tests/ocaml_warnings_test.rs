#[cfg(test)]
mod tests {
    use core::iter;
    use core::sync::atomic::{AtomicUsize, Ordering};
    use std::collections::BTreeSet;
    use std::path::PathBuf;

    use dx_testing::{Run, command_for, env_file, path_text, read, scratch_dir, write};

    const EXCLUDED: &[(u32, &str)] = &[
        (
            4,
            "fragile-match fights the wildcard arm that open variants and errors need",
        ),
        (
            40,
            "a type annotation picks the record or constructor, as the OCaml manual teaches",
        ),
        (
            41,
            "a constructor of two types in scope takes the last one unless the type is known",
        ),
        (
            42,
            "a compatibility warning that fights type-directed disambiguation",
        ),
        (
            44,
            "a local open such as Alcotest.(check (float eps)) shadows Stdlib on purpose",
        ),
        (45, "the same as 44 for constructors and record fields"),
        (
            70,
            "an interface file for every module, entry points included, which rules cannot always supply",
        ),
    ];

    const TRIGGERS: &[(u32, &str)] = &[
        (5, "let f x y = x + y\nlet () = ignore (f 1)\n"),
        (8, "let f = function Some x -> x\n"),
        (10, "let () = 1; ()\n"),
        (11, "let f = function _ -> 1 | 2 -> 3\n"),
        (14, "let s = \"\\q\"\n"),
        (16, "let f ?(a = 1) = a\n"),
        (21, "let f () = (raise Exit; 1)\n"),
        (23, "type t = { a : int }\nlet f x = { x with a = 1 }\n"),
        (26, "let f () = let x = 1 in 2\n"),
        (
            51,
            "let rec f x = if x = 0 then 0 else 1 + (f [@tailcall]) (x - 1)\n",
        ),
        (53, "let x = (1 [@inline])\n"),
        (
            57,
            "let f = function (Some x, _ | _, Some x) when x > 0 -> x | _ -> 0\n",
        ),
        (71, "let[@tail_mod_cons] f x = x\n"),
        (73, "module F () = struct end\nmodule M = F (struct end)\n"),
        (33, "open List\nlet x = 1\n"),
    ];

    static RUNS: AtomicUsize = AtomicUsize::new(0);

    const CLEAN: &str = "\
module Stock = struct type item = { name : string; quantity : int } end
module Check = struct let float eps = eps *. 2. end
let apple quantity : Stock.item = { name = \"apple\"; quantity }
let precision = Check.(float 0.001)
";

    type Set = BTreeSet<u32>;

    fn options() -> Vec<String> {
        let json = read(&env_file("WARNING_OPTS"));
        serde_json::from_str(&json).expect("warning options json")
    }

    fn ocamlc(args: &[String]) -> Run {
        let stdlib = env_file("STDLIB_CMI");
        let lib = path_text(stdlib.parent().expect("stdlib directory"));
        let mut command = command_for(&env_file("OCAMLC"), &[("OCAMLLIB", &lib)]).expect("command");
        let _configured = command.args(args);
        dx_testing::run_command(&mut command).expect("ocamlc runs")
    }

    fn real_warnings() -> Set {
        let out = ocamlc(&["-warn-help".to_owned()]);
        assert!(out.status.success(), "{}", out.combined());
        out.combined()
            .lines()
            .filter_map(|line| {
                let digits: String = line
                    .trim_start()
                    .chars()
                    .take_while(char::is_ascii_digit)
                    .collect();
                let indented = line.starts_with(' ');
                (indented && !digits.is_empty()).then(|| digits.parse().expect("warning number"))
            })
            .collect()
    }

    fn enabled(spec: &str, all: &Set) -> Set {
        let mut on = Set::new();
        let mut rest = spec;
        while let Some(sign) = rest.chars().next() {
            assert!(sign == '+' || sign == '-', "unsupported spec {spec}");
            let tail = rest.get(1..).unwrap_or_default();
            let body: String = tail
                .chars()
                .take_while(char::is_ascii_alphanumeric)
                .collect();
            rest = tail.get(body.len()..).unwrap_or_default();
            let touched: Set = if body == "a" {
                all.clone()
            } else {
                iter::once(body.parse().expect("warning number")).collect()
            };
            if sign == '+' {
                on.extend(touched);
            } else {
                on = on.difference(&touched).copied().collect();
            }
        }
        on
    }

    fn spec() -> String {
        let opts = options();
        assert_eq!(opts.first().map(String::as_str), Some("-w"), "{opts:?}");
        opts[1].clone()
    }

    fn compile(source: &str, spec_text: &str, errors: bool) -> Run {
        let scratch = scratch_dir(&format!(
            "ocaml_warnings_{}",
            RUNS.fetch_add(1usize, Ordering::Relaxed)
        ));
        let file: PathBuf = scratch.join("fixture.ml");
        write(&file, source);
        let mut args = vec!["-c".to_owned(), "-w".to_owned(), spec_text.to_owned()];
        if errors {
            args.extend(["-warn-error".to_owned(), "+a".to_owned()]);
        }
        args.push(path_text(&file));
        ocamlc(&args)
    }

    #[test]
    fn the_default_is_every_warning_of_the_pinned_compiler_minus_the_documented_exclusions() {
        let all = real_warnings();
        assert!(
            all.len() > 60usize,
            "the warning list did not parse: {all:?}"
        );
        let excluded: Set = EXCLUDED.iter().map(|entry| entry.0).collect();
        assert!(
            excluded.is_subset(&all),
            "excluded warnings the compiler lacks"
        );
        let want: Set = all.difference(&excluded).copied().collect();
        assert_eq!(enabled(&spec(), &all), want);
    }

    #[test]
    fn the_default_catches_each_trigger_and_accepts_clean_code() {
        let spec = spec();
        let clean = compile(CLEAN, &spec, true);
        assert!(clean.status.success(), "{}", clean.combined());
        for trigger in TRIGGERS {
            let (number, source) = (trigger.0, trigger.1);
            let out = compile(source, &spec, true);
            assert!(
                !out.status.success(),
                "warning {number} did not fail:\n{source}\n{}",
                out.combined()
            );
            assert!(
                out.combined().contains(&format!("warning {number} ")),
                "warning {number} is not the one reported:\n{}",
                out.combined()
            );
            let quiet = compile(source, "-a", true);
            assert!(quiet.status.success(), "{}", quiet.combined());
        }
    }
}
