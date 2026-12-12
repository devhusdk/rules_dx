use super::{PASSPHRASE, maven_verify_detached, test_key};
use crate::Env;
use crate::maven::{MavenLaunch, maven_main};
use crate::test_support::{runfiles_env, scratch_dir};
use std::env;
use std::fs;

#[test]
fn maven_local_staging_needs_no_credentials() {
    let outdir = scratch_dir();
    let argv = vec![
        "prog".to_owned(),
        outdir.path().to_string_lossy().into_owned(),
    ];
    let jar = env::var("MAVEN_DEMO_JAR").expect("jar rloc");
    let pom = env::var("MAVEN_DEMO_POM").expect("pom rloc");
    let mut vars = vec![("DX_BUILD_MODE", Some("dx_build_dev"))];
    let run = |env: &Env| {
        maven_main(
            env,
            &MavenLaunch {
                jar_rloc: &jar,
                pom_rloc: &pom,
                sources_rloc: "",
                javadoc_rloc: "",
                group: "com.example",
                artifact: "maven_demo",
                version: "0.0.0",
                api_compat: "off",
                api_baseline: "registry",
                ..Default::default()
            },
            &argv,
        )
    };
    assert_eq!(run(&runfiles_env(&vars)), 0i32);
    let dir = outdir
        .path()
        .join("maven_demo-repo/com/example/maven_demo/0.0.0");
    assert!(dir.join("maven_demo-0.0.0.jar.sha1").is_file());
    assert!(dir.join("maven_demo-0.0.0.pom.md5").is_file());
    assert!(!dir.join("maven_demo-0.0.0.jar.asc").exists());
    let (secret, public) = test_key(false);
    vars.push(("MAVEN_GPG_KEY", Some(&secret)));
    vars.push(("MAVEN_GPG_PASSPHRASE", Some(PASSPHRASE)));
    assert_eq!(run(&runfiles_env(&vars)), 0i32);
    let jar_bytes = fs::read(dir.join("maven_demo-0.0.0.jar")).expect("jar");
    let asc = fs::read_to_string(dir.join("maven_demo-0.0.0.jar.asc")).expect("asc");
    maven_verify_detached(&public, &jar_bytes, &asc).expect("verifies");
    let staged: Vec<String> = fs::read_dir(&dir)
        .expect("list")
        .map(|entry| fs::read_to_string(entry.expect("entry").path()).unwrap_or_default())
        .collect();
    assert!(
        staged
            .iter()
            .all(|body| !body.contains("PRIVATE KEY") && !body.contains(PASSPHRASE))
    );
    let _unused1 = vars.pop();
    vars.push(("MAVEN_GPG_PASSPHRASE", Some("wrong")));
    assert_eq!(run(&runfiles_env(&vars)), 1i32);
}
