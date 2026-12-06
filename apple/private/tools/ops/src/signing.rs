use crate::xcode::CODESIGN;
use alloc::collections::BTreeSet;
use std::collections::HashMap;
use std::env;
use std::fs;
use std::fs::File;
use std::path::{Path, PathBuf};

use crate::util::{Env, Failure, exit_code, usage};
use crate::xcode::{OPENSSL, PLUTIL, SECURITY, Tools};

/// The flags.
pub struct Flags(HashMap<String, String>);

impl Flags {
    /// Implements get.
    #[inline]
    pub fn get(&self, name: &str) -> &str {
        self.0.get(name).map_or("", String::as_str)
    }

    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn parse(args: &[String], names: &[&str], help: &str) -> Result<Self, Failure> {
        let mut found = HashMap::new();
        let mut rest = args.iter();
        while let Some(arg) = rest.next() {
            let Some(flag) = arg.strip_prefix("--") else {
                return Err(usage(format!("unexpected argument; {help}")));
            };
            let (name, inline) = match flag.split_once('=') {
                Some((name, value)) => (name, Some(value.to_owned())),
                None => (flag, None),
            };
            if !names.contains(&name) {
                return Err(usage(format!("unexpected argument; {help}")));
            }
            let value = match inline {
                Some(value) => value,
                None => rest
                    .next()
                    .cloned()
                    .ok_or_else(|| usage(format!("--{name} needs a value; {help}")))?,
            };
            let _unused2 = found.insert(name.to_owned(), value);
        }
        Ok(Self(found))
    }
}

/// The identity.
pub struct Identity {
    /// The p12.
    pub p12: PathBuf,
    /// The password.
    pub password: String,
    /// The sha1.
    pub sha1: String,
}

/// The keychain.
pub struct Keychain<'a> {
    /// The path.
    pub path: PathBuf,
    saved: Option<Vec<String>>,
    tools: &'a Tools<'a>,
}

impl<'a> Keychain<'a> {
    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn open(
        tools: &'a Tools<'a>,
        work: &Path,
        identity: &Identity,
        cert: &Path,
        label: &str,
    ) -> Result<Self, Failure> {
        let listing = tools.tool(SECURITY, &["list-keychains", "-d", "user"]);
        if !listing.success() {
            return Err(usage("cannot list the user keychains"));
        }
        let saved = search_list(&listing.stdout);
        let secret = random(tools)?;
        let path = work.join(format!("{label}.keychain-db"));
        let mut keychain = Keychain {
            path,
            saved: None,
            tools,
        };
        let at = text(&keychain.path);
        let p12 = text(&identity.p12);
        let steps: [(Vec<&str>, String); 5] = [
            (
                vec!["create-keychain", "-p", &secret, &at],
                format!("cannot create the {label} keychain"),
            ),
            (
                vec!["set-keychain-settings", &at],
                format!("cannot configure the {label} keychain"),
            ),
            (
                vec!["unlock-keychain", "-p", &secret, &at],
                format!("cannot unlock the {label} keychain"),
            ),
            (
                vec![
                    "import",
                    &p12,
                    "-k",
                    &at,
                    "-f",
                    "pkcs12",
                    "-P",
                    &identity.password,
                    "-T",
                    CODESIGN,
                ],
                format!("cannot import {} into the {label} keychain", cert.display()),
            ),
            (
                vec![
                    "set-key-partition-list",
                    "-S",
                    "apple-tool:,apple:",
                    "-s",
                    "-k",
                    &secret,
                    &at,
                ],
                format!("cannot grant codesign access to the {label} keychain"),
            ),
        ];
        for (args, message) in steps {
            if !tools.tool(SECURITY, &args).success() {
                return Err(usage(message));
            }
        }
        keychain.saved = Some(saved.clone());
        let mut list = vec!["list-keychains", "-d", "user", "-s", &at];
        list.extend(saved.iter().map(String::as_str));
        if !tools.tool(SECURITY, &list).success() {
            return Err(usage(format!(
                "cannot add the {label} keychain to the search list"
            )));
        }
        let found = tools.tool(SECURITY, &["find-identity", "-v", "-p", "codesigning", &at]);
        if !found.success() || !found.stdout.contains(&identity.sha1) {
            return Err(usage(format!(
                "{} holds no valid code signing identity {}",
                cert.display(),
                identity.sha1
            )));
        }
        Ok(keychain)
    }
}

impl Drop for Keychain<'_> {
    #[inline]
    fn drop(&mut self) {
        if let Some(saved) = &self.saved {
            let mut list = vec!["list-keychains", "-d", "user", "-s"];
            list.extend(saved.iter().map(String::as_str));
            drop(self.tools.tool(SECURITY, &list));
        }
        drop(
            self.tools
                .tool(SECURITY, &["delete-keychain", &text(&self.path)]),
        );
    }
}

#[expect(unsafe_code, reason = "umask has no safe std API")]
/// Implements private files.
#[inline]
pub fn private_files() {
    // SAFETY: umask has no failure mode and only changes the creation mask of this process.
    unsafe {
        let _unused1 = libc::umask(0o077);
    }
}

#[must_use]
/// Implements text.
#[inline]
pub fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// Implements caller.
#[inline]
pub fn caller(env: Env<'_>) -> PathBuf {
    env("BUILD_WORKING_DIRECTORY")
        .map(PathBuf::from)
        .or_else(|| env::current_dir().ok())
        .unwrap_or_default()
}

#[must_use]
/// Implements absolute.
#[inline]
pub fn absolute(path: &str, base: &Path) -> PathBuf {
    let candidate = Path::new(path);
    if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        base.join(candidate)
    }
}

/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn output_path(out: &Path, env: Env<'_>, suffix: &str, what: &str) -> Result<PathBuf, Failure> {
    if !text(out).ends_with(suffix) {
        return Err(usage(format!("--out {} must name {what}", out.display())));
    }
    let parent = out.parent().unwrap_or_else(|| Path::new("."));
    let dir = parent.canonicalize().map_err(|error| {
        usage(format!(
            "--out directory {} does not exist: {error}",
            parent.display()
        ))
    })?;
    let target = dir.join(out.file_name().unwrap_or_default());
    outside_bazel_out(
        &dir,
        &target,
        env,
        &format!("--out {}", target.display()),
        what,
    )?;
    Ok(target)
}

/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn outside_bazel_out(
    dir: &Path,
    shown: &Path,
    env: Env<'_>,
    flag: &str,
    advice: &str,
) -> Result<(), Failure> {
    let Some(workspace) = env("BUILD_WORKSPACE_DIRECTORY") else {
        return Ok(());
    };
    let Ok(bazel_out) = Path::new(&workspace).join("bazel-out").canonicalize() else {
        return Ok(());
    };
    let whole = text(&bazel_out);
    let base = whole
        .split_once("/execroot/")
        .map_or(whole.as_str(), |(base, _)| base);
    for root in [bazel_out.as_path(), Path::new(base)] {
        if dir.starts_with(root) {
            return Err(usage(format!(
                "{flag} is inside the Bazel output base; {advice} outside bazel-out ({})",
                shown.display()
            )));
        }
    }
    Ok(())
}

#[must_use]
/// Implements entries.
#[inline]
pub fn entries(dir: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = fs::read_dir(dir)
        .map(|read| {
            read.filter_map(Result::ok)
                .map(|entry| entry.path())
                .collect()
        })
        .unwrap_or_default();
    found.sort();
    found
}

#[must_use]
/// Implements is link.
#[inline]
pub fn is_link(path: &Path) -> bool {
    path.symlink_metadata()
        .is_ok_and(|meta| meta.file_type().is_symlink())
}

#[must_use]
/// Implements descendants.
#[inline]
pub fn descendants(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in entries(dir) {
        let below = !is_link(&entry) && entry.is_dir();
        found.push(entry.clone());
        if below {
            found.extend(descendants(&entry));
        }
    }
    found
}

#[must_use]
/// Implements macho.
#[inline]
pub fn macho(path: &Path) -> bool {
    use std::io::Read as _;
    if is_link(path) || !path.is_file() {
        return false;
    }
    let mut magic = [0u8; 4];
    let read = File::open(path).and_then(|mut file| file.read_exact(&mut magic));
    read.is_ok()
        && matches!(
            magic,
            [0xce | 0xcf, 0xfa, 0xed, 0xfe]
                | [0xfe, 0xed, 0xfa, 0xce | 0xcf]
                | [0xca, 0xfe, 0xba, 0xbe | 0xbf]
        )
}

#[must_use]
/// Implements value.
#[inline]
pub fn value(tools: &Tools<'_>, key: &str, file: &Path) -> Option<String> {
    let out = tools.tool(PLUTIL, &["-extract", key, "raw", "-o", "-", &text(file)]);
    out.success()
        .then(|| out.stdout.trim_end_matches('\n').to_owned())
}

#[must_use]
/// Implements keys.
#[inline]
pub fn keys(plist: &str) -> BTreeSet<String> {
    let mut depth = 0i32;
    let mut found = BTreeSet::new();
    for line in plist.lines() {
        if line.contains("<dict>") {
            depth += 1i32;
        } else if line.contains("</dict>") {
            depth -= 1i32;
        } else if depth == 1i32 && line.contains("<key>") {
            let after = line.rsplit_once("<key>").map_or("", |(_, after)| after);
            let _unused3 = found.insert(
                after
                    .split_once("</key>")
                    .map_or(after, |(key, _)| key)
                    .to_owned(),
            );
        }
    }
    found
}

#[must_use]
/// Implements debuggable.
#[inline]
pub fn debuggable(plist: &str) -> bool {
    let squeezed: String = plist
        .chars()
        .filter(|ch| !" \t\r\n".contains(*ch))
        .collect();
    squeezed.contains("<key>com.apple.security.get-task-allow</key><true/>")
}

#[must_use]
/// Implements detail.
#[inline]
pub fn detail(details: &str, name: &str) -> String {
    details
        .lines()
        .find_map(|line| line.strip_prefix(name))
        .unwrap_or("")
        .to_owned()
}

#[must_use]
/// Implements hardened.
#[inline]
pub fn hardened(details: &str) -> bool {
    details.lines().any(|line| {
        line.starts_with("CodeDirectory ")
            && line.split("flags=").skip(1).any(|rest| {
                rest.split(' ')
                    .next()
                    .is_some_and(|flags| flags.contains("runtime"))
            })
    })
}

#[must_use]
/// Implements base64 decode.
#[inline]
pub fn base64_decode(encoded: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    let (mut bits, mut count) = (0u32, 0u32);
    for ch in encoded
        .chars()
        .filter(|ch| !ch.is_whitespace() && *ch != '=')
    {
        let digit = match ch {
            'A'..='Z' => ch as u32 - 'A' as u32,
            'a'..='z' => ch as u32 - 'a' as u32 + 26,
            '0'..='9' => ch as u32 - '0' as u32 + 52,
            '+' => 62,
            '/' => 63,
            _ => return None,
        };
        bits = (bits << 6i32) | digit;
        count += 6;
        if count >= 8 {
            count -= 8;
            bytes.push(((bits >> count) & 0xff) as u8);
        }
    }
    Some(bytes)
}

#[must_use]
/// Implements fingerprint.
#[inline]
pub fn fingerprint(tools: &Tools<'_>, file: &Path, form: &str) -> Option<String> {
    let out = tools.tool(
        OPENSSL,
        &[
            "x509",
            "-in",
            &text(file),
            "-inform",
            form,
            "-noout",
            "-fingerprint",
            "-sha1",
        ],
    );
    let line = out.stdout.lines().next()?;
    let print: String = line
        .rsplit_once('=')?
        .1
        .chars()
        .filter(|ch| *ch != ':')
        .collect::<String>()
        .to_uppercase();
    (out.success() && !print.is_empty()).then_some(print)
}

fn random(tools: &Tools<'_>) -> Result<String, Failure> {
    let out = tools.tool(OPENSSL, &["rand", "-hex", "24"]);
    let secret = out.stdout.trim().to_owned();
    if out.success() && !secret.is_empty() {
        Ok(secret)
    } else {
        Err(usage("cannot create a random password"))
    }
}

/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn read_identity(
    tools: &Tools<'_>,
    work: &Path,
    cert: &Path,
    password_file: &Path,
) -> Result<Identity, Failure> {
    let unreadable = || {
        usage(format!(
            "cannot read {} with the password in --password-file",
            cert.display()
        ))
    };
    let source = format!("file:{}", password_file.display());
    let pem = work.join("identity.pem");
    let password = random(tools)?;
    let transfer = work.join("transfer.pass");
    fs::write(&transfer, &password).map_err(|error| {
        usage(format!(
            "cannot write the transfer password for {}: {error}",
            cert.display()
        ))
    })?;
    let read = tools.tool(
        OPENSSL,
        &[
            "pkcs12",
            "-in",
            &text(cert),
            "-passin",
            &source,
            "-nodes",
            "-out",
            &text(&pem),
        ],
    );
    let p12 = work.join("identity.p12");
    let exported = read.success()
        && tools
            .tool(
                OPENSSL,
                &[
                    "pkcs12",
                    "-export",
                    "-in",
                    &text(&pem),
                    "-passout",
                    &format!("file:{}", transfer.display()),
                    "-keypbe",
                    "PBE-SHA1-3DES",
                    "-certpbe",
                    "PBE-SHA1-3DES",
                    "-macalg",
                    "sha1",
                    "-out",
                    &text(&p12),
                ],
            )
            .success();
    dx_atomic_fs::discard_file(&pem);
    if !exported || fs::metadata(&p12).map_or(true, |meta| meta.len() == 0) {
        return Err(unreadable());
    }
    let certs = work.join("identity-cert.pem");
    let listed = tools.tool(
        OPENSSL,
        &[
            "pkcs12",
            "-in",
            &text(cert),
            "-passin",
            &source,
            "-nokeys",
            "-clcerts",
            "-out",
            &text(&certs),
        ],
    );
    let fingerprinted = if listed.success() {
        fingerprint(tools, &certs, "PEM")
    } else {
        None
    };
    let sha1 = fingerprinted
        .ok_or_else(|| usage(format!("{} holds no signing certificate", cert.display())))?;
    Ok(Identity {
        p12,
        password,
        sha1,
    })
}

fn search_list(listing: &str) -> Vec<String> {
    listing
        .lines()
        .map(|line| line.trim().trim_matches('"').to_owned())
        .filter(|line| !line.is_empty())
        .collect()
}

/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn codesign(tools: &Tools<'_>, args: &[&str]) -> Result<(), Failure> {
    let out = tools.tool(CODESIGN, args);
    if out.success() {
        return Ok(());
    }
    eprint!("{}", out.stderr);
    if out.stderr.contains("timestamp service is not available") {
        return Err(Failure {
            code: 3,
            message: "the Apple timestamp service is not reachable; retry when online".to_owned(),
        });
    }
    Err(Failure {
        code: exit_code(out.code),
        message: "codesign failed".to_owned(),
    })
}

#[must_use]
/// Implements describe.
#[inline]
pub fn describe(tools: &Tools<'_>, flags: &[&str], target: &Path) -> Option<String> {
    let mut args = flags.to_vec();
    let at = text(target);
    args.push(&at);
    let out = tools.tool(CODESIGN, &args);
    out.success()
        .then(|| format!("{}{}", out.stdout, out.stderr))
}
