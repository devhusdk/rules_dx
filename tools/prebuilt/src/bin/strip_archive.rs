use std::env;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Read, Seek, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use dx_archive::{Entry, EntryKind, Format, Limits, TarWriter};

const OBJECT_MAGICS: [&[u8]; 2] = [b"\x7fELF", b"!<arch>\n"];

const MAX_ENTRIES: usize = 1 << 20;

type Strip<'strip> = dyn FnMut(&[u8]) -> io::Result<Vec<u8>> + 'strip;

fn copy_entry(
    writer: &mut TarWriter,
    entry: &Entry<'_>,
    body: &mut dyn Read,
    strip: &mut Strip<'_>,
) -> io::Result<()> {
    let name = entry.name;
    let invalid = |what: &str| io::Error::new(io::ErrorKind::InvalidData, format!("{name}: {what}"));
    let mode = entry.mode.ok_or_else(|| invalid("has no mode"))?;
    match entry.kind {
        EntryKind::Dir => writer.add_dir(name, mode),
        EntryKind::File => {
            let mut data = Vec::new();
            let _read = body.read_to_end(&mut data)?;
            if OBJECT_MAGICS.iter().any(|magic| data.starts_with(magic)) {
                data = strip(&data)?;
            }
            writer.add_file(name, &data, mode)
        }
        EntryKind::Symlink => {
            let target = entry
                .link_target
                .ok_or_else(|| invalid("is a symlink without a target"))?;
            writer.add_symlink(name, target)
        }
        EntryKind::HardLink | EntryKind::Other => {
            Err(invalid("is not a file, directory or symlink"))
        }
    }
}

fn repack(source: impl Read + Seek, strip: &mut Strip<'_>) -> io::Result<Vec<u8>> {
    let mut writer = TarWriter::new();
    let limits = Limits {
        max_entries: MAX_ENTRIES,
        ..Limits::default()
    };
    dx_archive::visit_entries(source, Format::TarGz, limits, |entry, body| {
        copy_entry(&mut writer, entry, body, strip)
    })?;
    writer.finish()
}

fn strip_debug(tool: &Path, scratch: &Path, data: &[u8]) -> io::Result<Vec<u8>> {
    fs::write(scratch, data)?;
    let status = Command::new(tool).arg("-g").arg(scratch).status()?;
    if !status.success() {
        return Err(io::Error::other(format!("{}: {status}", tool.display())));
    }
    let stripped = fs::read(scratch)?;
    fs::remove_file(scratch)?;
    Ok(stripped)
}

fn run(args: &[OsString]) -> io::Result<()> {
    let [tool, input, output] = args else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "usage: strip_archive <llvm-strip> <input.tar.gz> <output.tar.gz>",
        ));
    };
    let tool = PathBuf::from(tool);
    let mut scratch = output.clone();
    scratch.push(".object");
    let scratch = PathBuf::from(scratch);
    let packed = repack(File::open(input)?, &mut |data| {
        strip_debug(&tool, &scratch, data)
    })?;
    fs::write(output, packed)
}

fn main() -> ExitCode {
    let args: Vec<OsString> = env::args_os().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            drop(writeln!(io::stderr(), "strip_archive: {error}"));
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::repack;
    use dx_archive::{EntryKind, Format, Limits, TarWriter};
    use std::io::{self, Cursor};

    type Member = (String, EntryKind, u32, Vec<u8>);

    fn members(archive: &[u8]) -> Vec<Member> {
        let mut found = Vec::new();
        dx_archive::visit_entries(
            Cursor::new(archive),
            Format::TarGz,
            Limits::default(),
            |entry, body| {
                let mut data = Vec::new();
                let _read = body.read_to_end(&mut data)?;
                if let Some(target) = entry.link_target {
                    data = target.as_bytes().to_vec();
                }
                found.push((
                    entry.name.to_owned(),
                    entry.kind,
                    entry.mode.unwrap_or_default(),
                    data,
                ));
                Ok(())
            },
        )
        .expect("archive");
        found
    }

    fn upstream() -> Vec<u8> {
        let mut writer = TarWriter::new();
        writer.add_dir("ruby", 0o755).expect("dir");
        writer
            .add_file("ruby/ruby", b"\x7fELF debug", 0o755)
            .expect("executable");
        writer
            .add_file("ruby/libruby.a", b"!<arch>\ndebug", 0o644)
            .expect("library");
        writer
            .add_file("ruby/set.rb", b"ELF = 1", 0o644)
            .expect("script");
        writer.add_symlink("ruby/irb", "ruby").expect("symlink");
        writer.finish().expect("upstream")
    }

    fn member(name: &str, kind: EntryKind, mode: u32, data: &[u8]) -> Member {
        (name.to_owned(), kind, mode, data.to_vec())
    }

    #[test]
    fn strips_objects_and_keeps_every_other_member() {
        let packed = repack(Cursor::new(upstream()), &mut |data| {
            Ok(data[..4].to_vec())
        })
        .expect("repacked");

        assert_eq!(
            members(&packed),
            [
                member("ruby", EntryKind::Dir, 0o755, b""),
                member("ruby/ruby", EntryKind::File, 0o755, b"\x7fELF"),
                member("ruby/libruby.a", EntryKind::File, 0o644, b"!<ar"),
                member("ruby/set.rb", EntryKind::File, 0o644, b"ELF = 1"),
                member("ruby/irb", EntryKind::Symlink, 0o777, b"ruby"),
            ]
        );
    }

    #[test]
    fn fails_when_an_object_cannot_be_stripped() {
        let error = repack(Cursor::new(upstream()), &mut |_data| {
            Err(io::Error::other("bad object"))
        })
        .expect_err("no archive");

        assert_eq!(error.to_string(), "bad object");
    }
}
