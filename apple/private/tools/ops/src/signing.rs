use crate::xcode::CODESIGN;
use alloc::collections::BTreeSet;
use dx_error::exit_byte;
use dx_error::stdio::eprint_line;
use dx_error::tool::{Failure, missing, reject, usage};
use std::collections::HashMap;
use std::fs;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

use crate::util::{Env, Output};
use crate::xcode::{OPENSSL, PLUTIL, SECURITY, Tools};

#[derive(Debug)]
pub struct Flags(HashMap<String, String>);

impl Flags {
    #[inline]
    pub fn get(&self, name: &str) -> &str {
        self.0.get(name).map_or("", String::as_str)
    }

    #[inline]
    pub fn parse(args: &[String], names: &[&str], help: &str) -> Result<Self, Failure> {
        let mut found = HashMap::new();
        let mut rest = args.iter();
        while let Some(arg) = rest.next() {
            let Some(flag) = arg.strip_prefix("--") else {
                return Err(usage(format!("unexpected argument '{arg}'; {help}")));
            };
            let (name, inline) = match flag.split_once('=') {
                Some((name, value)) => (name, Some(value.to_owned())),
                None => (flag, None),
            };
            if !names.contains(&name) {
                return Err(usage(format!("unexpected argument '--{name}'; {help}")));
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

pub struct Identity {
    pub p12: PathBuf,
    pub password: String,
    pub sha1: String,
}

impl core::fmt::Debug for Identity {
    #[inline]
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Identity")
            .field("p12", &self.p12)
            .field("password", &"<redacted>")
            .field("sha1", &self.sha1)
            .finish()
    }
}

#[derive(Debug)]
pub struct Keychain<'a> {
    pub(crate) path: PathBuf,
    saved: Option<Vec<String>>,
    tools: &'a Tools<'a>,
}

impl<'a> Keychain<'a> {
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
            return Err(usage(listing.explain("cannot list the user keychains")));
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
        let redacted = |mut out: Output| {
            for hidden in [&secret, &identity.password] {
                if !hidden.is_empty() {
                    out.stderr = out.stderr.replace(hidden.as_str(), "<redacted>");
                }
            }
            out
        };
        for (args, message) in steps {
            tools.check_stop()?;
            let out = tools.tool(SECURITY, &args);
            if !out.success() {
                return Err(usage(redacted(out).explain(message)));
            }
        }
        dx_atomic_fs::discard_file(&identity.p12);
        tools.check_stop()?;
        keychain.saved = Some(saved.clone());
        let mut list = vec!["list-keychains", "-d", "user", "-s", &at];
        list.extend(saved.iter().map(String::as_str));
        let added = tools.tool(SECURITY, &list);
        if !added.success() {
            return Err(usage(redacted(added).explain(format!(
                "cannot add the {label} keychain to the search list"
            ))));
        }
        let found = tools.tool(SECURITY, &["find-identity", "-v", "-p", "codesigning", &at]);
        if !found.success() || !found.stdout.contains(&identity.sha1) {
            return Err(usage(redacted(found).explain(format!(
                "{} holds no valid code signing identity {}",
                cert.display(),
                identity.sha1
            ))));
        }
        tools.check_stop()?;
        Ok(keychain)
    }
}

impl Drop for Keychain<'_> {
    #[inline]
    fn drop(&mut self) {
        if let Some(saved) = &self.saved {
            let mut list = vec!["list-keychains", "-d", "user", "-s"];
            list.extend(saved.iter().map(String::as_str));
            let restored = self.tools.tool(SECURITY, &list);
            if !restored.success() {
                eprint_line(format_args!(
                    "{}",
                    restored.explain("warning: cannot restore the keychain search list")
                ));
            }
        }
        let deleted = self
            .tools
            .tool(SECURITY, &["delete-keychain", &text(&self.path)]);
        if !deleted.success() && self.path.exists() {
            eprint_line(format_args!(
                "{}",
                deleted.explain("warning: cannot delete the signing keychain")
            ));
        }
    }
}

#[must_use]
#[inline]
pub fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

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

#[inline]
pub fn entries(dir: &Path) -> Result<Vec<PathBuf>, Failure> {
    let failed = |error: io::Error| usage(format!("cannot list {}: {error}", dir.display()));
    let read = match fs::read_dir(dir) {
        Ok(read) => read,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(failed(error)),
    };
    let mut found = read
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<io::Result<Vec<_>>>()
        .map_err(failed)?;
    found.sort();
    Ok(found)
}

#[inline]
pub fn app_bundles(dir: &Path) -> Result<Vec<PathBuf>, Failure> {
    let mut found = entries(dir)?;
    found.retain(|path| path.extension().is_some_and(|end| end == "app"));
    Ok(found)
}

#[must_use]
#[inline]
pub fn is_link(path: &Path) -> bool {
    path.symlink_metadata()
        .is_ok_and(|meta| meta.file_type().is_symlink())
}

#[inline]
pub fn descendants(dir: &Path) -> Result<Vec<PathBuf>, Failure> {
    let mut found = Vec::new();
    for entry in entries(dir)? {
        let below = !is_link(&entry) && entry.is_dir();
        found.push(entry.clone());
        if below {
            found.extend(descendants(&entry)?);
        }
    }
    Ok(found)
}

#[must_use]
#[inline]
pub fn macho(path: &Path) -> bool {
    use std::io::Read as _;
    if is_link(path) || !path.is_file() {
        return false;
    }
    let mut magic = [0u8; 4];
    let read = File::open(path).and_then(|mut file| file.read_exact(&mut magic));
    read.is_ok() && mach_magic(&magic)
}

#[must_use]
#[inline]
pub fn value(tools: &Tools<'_>, key: &str, file: &Path) -> Option<String> {
    let out = tools.tool(PLUTIL, &["-extract", key, "raw", "-o", "-", &text(file)]);
    out.success()
        .then(|| out.stdout.trim_end_matches('\n').to_owned())
}

fn object_file(file: &Path) -> bool {
    use std::io::Read as _;
    let mut magic = Vec::new();
    let read = File::open(file).and_then(|file| file.take(8).read_to_end(&mut magic));
    read.is_ok() && (magic == b"!<arch>\n" || magic.get(..4).is_some_and(mach_magic))
}

fn mach_magic(magic: &[u8]) -> bool {
    matches!(
        magic,
        [0xce | 0xcf, 0xfa, 0xed, 0xfe]
            | [0xfe, 0xed, 0xfa, 0xce | 0xcf]
            | [0xca, 0xfe, 0xba, 0xbe | 0xbf]
    )
}

pub(crate) fn lipo_archs(
    tools: &Tools<'_>,
    file: &Path,
    what: &str,
) -> Result<Result<String, Output>, Failure> {
    let out = tools.xcrun(&["lipo", "-archs", &text(file)]);
    if out.success() {
        return Ok(Ok(out.stdout.trim_end_matches('\n').to_owned()));
    }
    if out.code.is_none() {
        return Err(missing(
            out.explain(format!("cannot run xcrun lipo on {what}")),
        ));
    }
    if object_file(file) {
        return Err(reject(
            out.explain(format!("cannot read the architectures of {what}")),
        ));
    }
    Ok(Err(out))
}

#[inline]
pub fn archs(tools: &Tools<'_>, binary: &str, executable: &str) -> Result<String, Failure> {
    lipo_archs(tools, Path::new(binary), executable)?
        .map_err(|out| reject(out.explain(format!("{executable} is not a Mach-O file"))))
}

#[must_use]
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
#[inline]
pub fn debuggable(plist: &str) -> bool {
    let squeezed: String = plist
        .chars()
        .filter(|ch| !" \t\r\n".contains(*ch))
        .collect();
    squeezed.contains("<key>com.apple.security.get-task-allow</key><true/>")
}

#[must_use]
#[inline]
pub fn detail(details: &str, name: &str) -> String {
    details
        .lines()
        .find_map(|line| line.strip_prefix(name))
        .unwrap_or("")
        .to_owned()
}

#[must_use]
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

#[inline]
pub fn fingerprint(tools: &Tools<'_>, file: &Path, form: &str) -> Result<String, Output> {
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
    let print = out
        .stdout
        .lines()
        .next()
        .and_then(|line| line.rsplit_once('='))
        .map(|(_, print)| print.replace(':', "").to_uppercase())
        .filter(|print| out.success() && !print.is_empty());
    print.ok_or(out)
}

fn random(tools: &Tools<'_>) -> Result<String, Failure> {
    let out = tools.tool(OPENSSL, &["rand", "-hex", "24"]);
    let secret = out.stdout.trim().to_owned();
    if out.success() && !secret.is_empty() {
        Ok(secret)
    } else {
        Err(usage(out.explain("cannot create a random password")))
    }
}

#[inline]
pub fn read_identity(
    tools: &Tools<'_>,
    work: &Path,
    cert: &Path,
    password_file: &Path,
) -> Result<Identity, Failure> {
    let unreadable = |out: &Output| {
        usage(out.explain(format!(
            "cannot read {} with the password in --password-file",
            cert.display()
        )))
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
    let exported = if read.success() {
        tools.tool(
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
    } else {
        read
    };
    dx_atomic_fs::discard_file(&pem);
    dx_atomic_fs::discard_file(&transfer);
    if !exported.success() || fs::metadata(&p12).map_or(true, |meta| meta.len() == 0) {
        return Err(unreadable(&exported));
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
        Err(listed)
    };
    let sha1 = fingerprinted.map_err(|out| {
        usage(out.explain(format!("{} holds no signing certificate", cert.display())))
    })?;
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

#[inline]
pub fn codesign(tools: &Tools<'_>, args: &[&str]) -> Result<(), Failure> {
    tools.check_stop()?;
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
        code: exit_byte(out.code),
        message: "codesign failed".to_owned(),
    })
}

#[inline]
pub fn describe(tools: &Tools<'_>, flags: &[&str], target: &Path) -> Result<String, Output> {
    let mut args = flags.to_vec();
    let at = text(target);
    args.push(&at);
    let out = tools.tool(CODESIGN, &args);
    if out.success() {
        Ok(format!("{}{}", out.stdout, out.stderr))
    } else {
        Err(out)
    }
}
