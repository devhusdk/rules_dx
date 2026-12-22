#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use std::env;
    use std::fs;
    use std::process::Command;

    const CLEAN: &str = "program main
  implicit none (type, external)
  integer :: total
  total = 1
  print *, total
end program main
";
    const REJECTED: [(&str, &str, &str); 5] = [
        (
            "implicit_typing",
            "No explicit type declared for 'total'",
            "program main
  total = 1.0
  print *, total
end program main
",
        ),
        (
            "implicit_interface",
            "'tally' is an external procedure without the EXTERNAL attribute",
            "program main
  implicit none (type)
  call tally(1)
end program main
",
        ),
        (
            "nonstandard",
            "nonstandard usage: TYPE*KIND syntax",
            "program main
  implicit none (type, external)
  integer*8 :: total
  total = 1
  print *, total
end program main
",
        ),
        (
            "dangling_target",
            "[-Wnon-target-passed-to-target]",
            "module dangling
  implicit none (type, external)
  private
  public :: pass
contains
  subroutine keep(kept)
    integer, target, intent(in) :: kept
    print *, kept
  end subroutine keep
  subroutine pass(plain)
    integer, intent(in) :: plain
    call keep(plain)
  end subroutine pass
end module dangling
",
        ),
        (
            "c_logical",
            "[-Wlogical-vs-c-bool]",
            "module c_logical
  implicit none (type, external)
  private
  public :: show
contains
  subroutine show(flag) bind(c)
    logical, intent(in) :: flag
    print *, flag
  end subroutine show
end module c_logical
",
        ),
    ];

    fn check(name: &str, source: &str, copts: &[&str]) -> (bool, String) {
        let scratch = dx_test_scratch::tempdir(name);
        let file = scratch.path().join(format!("{name}.f90"));
        fs::write(&file, source).expect("write the source");
        let output = Command::new(dx_testing::env_rlocation("DX_FLANG"))
            .arg("-fsyntax-only")
            .args(copts)
            .arg(&file)
            .run_output()
            .expect("run flang");
        (
            output.status.success(),
            String::from_utf8_lossy(&output.stderr).into_owned(),
        )
    }

    #[test]
    fn the_strict_copts_reject_what_flang_accepts_by_default() {
        let joined = env::var("DX_STRICT_COPTS").expect("DX_STRICT_COPTS");
        let strict: Vec<&str> = joined.split(' ').collect();
        let (clean_ok, clean) = check("clean", CLEAN, &strict);
        assert!(clean_ok, "the clean source failed\n{clean}");
        for (name, message, source) in REJECTED {
            let (plain_ok, plain) = check(name, source, &[]);
            assert!(plain_ok, "{name} failed without the strict copts\n{plain}");
            let (strict_ok, text) = check(name, source, &strict);
            assert!(!strict_ok, "{name} compiled under the strict copts");
            assert!(text.contains(message), "{name}: {text}");
        }
    }
}
