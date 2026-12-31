use super::temp;
use crate::host::{Call, Host as _};
use crate::server::Servers;
use dx_test_wait::time_left;
use dx_testing::fake_tool;
use quality_worker::Inputs;
use std::ffi::OsString;
use std::io;
use std::path::Path;

fn ask(root: &Path, digest: &str, env: &[(&str, &str)], word: &str) -> io::Result<String> {
    ask_with(root, ("plugin/index.js", digest), &[], env, word)
}

fn ask_with(
    root: &Path,
    (input, digest): (&str, &str),
    reloads: &[String],
    env: &[(&str, &str)],
    word: &str,
) -> io::Result<String> {
    let inputs = Inputs::from([(input.to_owned(), digest.to_owned())]);
    let env: Vec<(OsString, OsString)> = env
        .iter()
        .map(|pair| (OsString::from(pair.0), OsString::from(pair.1)))
        .collect();
    let argv = [OsString::from(fake_tool()), OsString::from(word)];
    let answer = Servers::new(root, &inputs).call(&Call {
        argv: &argv,
        cwd: root,
        env: &env,
        limit: time_left(),
        serve: Some(reloads),
    })?;
    Ok(String::from_utf8(answer.expect("served").stdout).expect("utf8"))
}

fn server_of(answer: &str) -> &str {
    answer.split_once(' ').expect("pid and request").0
}

#[test]
fn a_server_is_reused_until_it_is_stale_or_the_largest_over_the_memory_budget() {
    let root = temp("servers");
    let first = ask(&root, "1", &[("DX_TARGET", "a")], "one").expect("first");
    let per_request = [("DX_TARGET", "b"), ("TMPDIR", "scratch_2")];
    let second = ask(&root, "1", &per_request, "two").expect("second");
    assert_eq!(server_of(&first), server_of(&second));
    assert!(second.contains("\"argv\":[\"two\"]"), "{second}");
    assert!(second.contains("\"DX_TARGET\":\"b\""), "{second}");

    let changed = ask(&root, "2", &[("DX_TARGET", "b")], "three").expect("changed input");
    assert_ne!(server_of(&second), server_of(&changed));

    let relaunched = ask(&root, "2", &[("NODE_OPTIONS", "x")], "four").expect("new launch env");
    assert_ne!(server_of(&changed), server_of(&relaunched));

    let died = ask(&root, "2", &[], "die").expect_err("the server died");
    assert_eq!(died.kind(), io::ErrorKind::InvalidData, "{died}");

    let large = [("NODE_OPTIONS", "large")];
    let small = [("NODE_OPTIONS", "small")];
    let first_large = ask(&root, "2", &large, "hold:400").expect("large");
    let first_small = ask(&root, "2", &small, "hold:200").expect("small");
    let kept = ask(&root, "2", &small, "hold:200").expect("small again");
    assert_eq!(server_of(&first_small), server_of(&kept));
    let retired = ask(&root, "2", &large, "hold:400").expect("large again");
    assert_ne!(server_of(&first_large), server_of(&retired));
}

#[test]
fn a_server_outlives_an_edited_source_that_it_reads_again() {
    let root = temp("servers-reload");
    let reloads = vec![".js".to_owned()];
    let server = |path: &str, digest: &str| {
        let answer = ask_with(&root, (path, digest), &reloads, &[], "one").expect("served");
        server_of(&answer).to_owned()
    };
    let first = server("app/a.js", "1");
    assert_eq!(first, server("app/a.js", "2"));
    let _other = server("app/tsconfig.json", "1");
    let second = server("app/tsconfig.json", "2");
    assert_ne!(first, second);
    let _loaded = server("app/node_modules/plugin/index.js", "1");
    assert_ne!(second, server("app/node_modules/plugin/index.js", "2"));
}
