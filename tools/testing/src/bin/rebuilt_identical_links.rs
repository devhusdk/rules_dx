use std::env;
use std::error::Error;
use std::fs;
use std::iter;
use std::path::Path;

fn main() -> Result<(), Box<dyn Error>> {
    let [file] = env::args()
        .skip(1)
        .collect::<Vec<_>>()
        .try_into()
        .map_err(|args| format!("usage: links <param file>, got {args:?}"))?;
    let text = fs::read_to_string(&file).map_err(|err| format!("{file}: {err}"))?;
    let paths: Vec<&str> = text.lines().collect();
    for pair in paths.chunks(2) {
        let &[link, out] = pair else {
            return Err(format!("no output for {pair:?}").into());
        };
        let target = fs::read_link(link).map_err(|err| format!("{link}: {err}"))?;
        let written = match target.to_str() {
            Some(target) => written_target(link, target).into_bytes(),
            None => target.into_os_string().into_encoded_bytes(),
        };
        fs::write(out, written).map_err(|err| format!("{out}: {err}"))?;
    }
    Ok(())
}

// Why: on Windows Bazel joins a relative target to the directory of the link, which is in the output directory.
fn written_target(link: &str, target: &str) -> String {
    let drive = target.strip_prefix(r"\\?\").unwrap_or(target).as_bytes();
    if !matches!(drive, [letter, b':', ..] if letter.is_ascii_alphabetic()) {
        return target.to_owned();
    }
    let target = target.replace('\\', "/");
    let directories = Path::new(link).ancestors().skip(1);
    directories
        .zip(iter::successors(Some(String::new()), |up| {
            Some(format!("../{up}"))
        }))
        .find_map(|(directory, up)| {
            let directory = directory
                .to_str()
                .filter(|directory| !directory.is_empty())?;
            let (_, rest) = target.split_once(&format!("/{directory}/"))?;
            Some(format!("{up}{rest}"))
        })
        .unwrap_or(target)
}

#[cfg(test)]
mod tests {
    use super::written_target;

    const FIRST: &str = "bazel-out/wx-fastbuild-ST-1/bin/pkg/app.link";
    const SECOND: &str = "bazel-out/wx-fastbuild-ST-2/bin/pkg/app.link";

    fn on_windows(link: &str, target: &str) -> String {
        let directory = link.rsplit_once('/').map_or("", |(directory, _)| directory);
        let joined = format!(r"D:\bz\a\execroot\_main\{directory}\{target}").replace('/', r"\");
        assert_eq!(
            written_target(link, &joined),
            written_target(link, &format!(r"\\?\{joined}"))
        );
        written_target(link, &joined)
    }

    #[test]
    fn a_target_bazel_joined_to_the_link_directory_is_the_same_in_every_configuration() {
        for link in [FIRST, SECOND] {
            assert_eq!(on_windows(link, "elsewhere"), "elsewhere");
            assert_eq!(on_windows(link, "lib/elsewhere"), "lib/elsewhere");
        }
    }

    #[test]
    fn a_target_above_the_link_directory_is_relative_to_it() {
        for link in [FIRST, SECOND] {
            let bin = link.replace("/pkg/app.link", "");
            let target = format!(r"D:\bz\a\execroot\_main\{bin}\lib\elsewhere");
            assert_eq!(written_target(link, &target), "../lib/elsewhere");
        }
    }

    #[test]
    fn a_target_that_names_the_output_directory_keeps_it() {
        let named = |link: &str| on_windows(link, &link.replace("/pkg/app.link", ""));
        assert_eq!(named(FIRST), "bazel-out/wx-fastbuild-ST-1/bin");
        assert_eq!(named(SECOND), "bazel-out/wx-fastbuild-ST-2/bin");
    }

    #[test]
    fn a_target_bazel_did_not_join_stays() {
        for target in [
            "elsewhere",
            "/execroot/_main/bazel-out/wx-fastbuild-ST-1/bin/pkg/elsewhere",
        ] {
            assert_eq!(written_target(FIRST, target), target);
        }
        assert_eq!(
            written_target(FIRST, r"C:\Windows\notepad.exe"),
            "C:/Windows/notepad.exe"
        );
    }
}
