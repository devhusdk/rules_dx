use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use dx_error::tool::{Failure, Outcome, reject, usage};

use crate::util::{Captured, apks_in, capture, printed, scratch_beside};

pub(crate) const PREFIX: &str = "dx-android-apk-set";

#[inline]
#[must_use]
pub fn reason(log: &str) -> &str {
    log.lines()
        .find_map(|line| {
            let tagged = line.strip_prefix("[BT:")?;
            let (_, message) = tagged.split_once(']')?;
            message.strip_prefix(" Error: ")
        })
        .unwrap_or_default()
}

fn rejected(ran: &Captured, spec: &Path, aab: &Path, what: &str) -> Failure {
    let tagged = reason(&ran.text);
    let why = if tagged.is_empty() { ran.why() } else { tagged };
    if ran.text.contains("IncompatibleDeviceException") {
        return reject(format!(
            "device spec {} does not match {}: {why}",
            spec.display(),
            aab.display()
        ));
    }
    reject(format!("{what}: {why}"))
}

pub(crate) fn run(args: &[String]) -> Outcome {
    let [
        bundletool_arg,
        aapt2_arg,
        aab_arg,
        spec_arg,
        keystore_arg,
        apks_arg,
        out_dir_arg,
        app_id_arg,
    ] = args
    else {
        return Err(usage(
            "usage: apk-set <bundletool> <aapt2> <aab> <device_spec.json> <keystore> <out.apks> <out_dir> <out.app_id>",
        ));
    };
    let [
        bundletool,
        aapt2,
        aab,
        spec,
        keystore,
        apks,
        out_dir,
        app_id,
    ] = [
        bundletool_arg,
        aapt2_arg,
        aab_arg,
        spec_arg,
        keystore_arg,
        apks_arg,
        out_dir_arg,
        app_id_arg,
    ]
    .map(PathBuf::from);
    for (path, what) in [
        (&bundletool, "bundletool"),
        (&aapt2, "aapt2"),
        (&aab, "app bundle"),
        (&spec, "device spec"),
        (&keystore, "debug keystore"),
    ] {
        if !path.is_file() {
            return Err(usage(format!("no {what} at {}", path.display())));
        }
    }
    let work = scratch_beside(&apks)
        .map_err(|error| reject(format!("cannot create a scratch directory: {error}")))?;
    let tmp = format!("--jvm_flag=-Djava.io.tmpdir={}", work.path().display());
    let built = capture(
        Command::new(&bundletool)
            .arg(&tmp)
            .arg("build-apks")
            .arg(format!("--aapt2={}", aapt2.display()))
            .arg(format!("--bundle={}", aab.display()))
            .arg(format!("--device-spec={}", spec.display()))
            .arg(format!("--ks={}", keystore.display()))
            .args([
                "--ks-pass=pass:android",
                "--ks-key-alias=androiddebugkey",
                "--key-pass=pass:android",
                "--overwrite",
            ])
            .arg(format!("--output={}", apks.display())),
    );
    if !built.success() {
        let what = format!("bundletool build-apks rejects {}", aab.display());
        return Err(rejected(&built, &spec, &aab, &what));
    }
    fs::create_dir_all(&out_dir)
        .map_err(|error| reject(format!("cannot create {}: {error}", out_dir.display())))?;
    let extracted = capture(
        Command::new(&bundletool)
            .arg(&tmp)
            .arg("extract-apks")
            .arg(format!("--apks={}", apks.display()))
            .arg(format!("--device-spec={}", spec.display()))
            .arg(format!("--output-dir={}", out_dir.display())),
    );
    if !extracted.success() {
        let what = format!("bundletool extract-apks rejects {}", apks.display());
        return Err(rejected(&extracted, &spec, &aab, &what));
    }
    if apks_in(&out_dir).is_empty() {
        return Err(reject(format!(
            "device spec {} selects no APK from {}",
            spec.display(),
            aab.display()
        )));
    }
    let package = printed(
        Command::new(&bundletool)
            .arg(&tmp)
            .args(["dump", "manifest", "--xpath=/manifest/@package"])
            .arg(format!("--bundle={}", aab.display())),
    )
    .map_err(|why| {
        reject(format!(
            "bundletool dump manifest rejects {}: {why}",
            aab.display()
        ))
    })?;
    if package.is_empty() {
        return Err(reject(format!("{} names no application id", aab.display())));
    }
    fs::write(&app_id, package)
        .map_err(|error| reject(format!("cannot write {}: {error}", app_id.display())))?;
    Ok(0)
}
