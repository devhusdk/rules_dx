#[cfg(test)]
mod tests {
    use std::env;

    use dx_import::{Imported, Request};
    use dx_test_scratch::{tempdir, write_file};
    use dx_testing::resolve_runfiles;

    const LOGIC: &str = r#"my $mojo = '9.0';
requires 'perl', '5.010';
requires "Mojolicious", ">= $mojo";
requires $_ for qw(JSON::PP Try::Tiny);
requires 'Never' if $] < 5;
requires 'Dotted', v1.2.3;
recommends 'Cpanel::JSON::XS', 0;
conflicts 'Moose', '< 2';
on test => sub {
    requires 'Test::More', '0.98';
    suggests 'Test::Pod';
};
on 'develop' => sub { requires 'Perl::Critic' };
test_requires 'Test::Deep';
requires 'Forked', git => 'https://user:secret@example.com/forked.git';
feature 'sqlite', 'SQLite support' => sub {
    requires 'DBD::SQLite';
};
mirror 'https://cpan.example.com';
"#;

    const LOGIC_OUT: &str = "# List each module like this: requires 'Moo', '== 2.005005';

recommends 'Cpanel::JSON::XS';
requires 'Dotted', 'v1.2.3';
requires 'JSON::PP';
requires 'Mojolicious', '>= 9.0';
requires 'Try::Tiny';

on 'develop' => sub {
    requires 'Perl::Critic';
};

on 'test' => sub {
    requires 'Test::Deep';
    requires 'Test::More', '0.98';
    suggests 'Test::Pod';
};
";

    fn import(files: &[(&str, &str)], asked: &[&str]) -> Result<Imported, String> {
        let dir = tempdir("perl-import-");
        for (rel, text) in files {
            write_file(dir.path(), rel, text);
        }
        let driver = resolve_runfiles(&env::var("DRIVER").unwrap());
        let request = Request {
            files: asked.iter().map(|&file| file.to_owned()).collect(),
            root: dir.path().to_path_buf(),
        };
        perl_import::import(&driver, &request).map_err(|error| error.to_string())
    }

    #[test]
    fn perl_reads_the_modules_and_dx_writes_them_plain() {
        for (files, manifest, left, state) in [
            (
                &[
                    ("app/cpanfile", LOGIC),
                    ("app/cpanfile.snapshot", "# carton snapshot format\n"),
                ][..],
                LOGIC_OUT,
                &[
                    "app/cpanfile:2 perl 5.010",
                    "app/cpanfile:8 conflicts Moose < 2",
                    "app/cpanfile:15 Forked with git https://example.com/forked.git",
                    "app/cpanfile:17 DBD::SQLite of the feature sqlite",
                    "app/cpanfile:19 mirror https://cpan.example.com",
                ][..],
                Some("# carton snapshot format\n"),
            ),
            (
                &[("app/cpanfile", "")],
                "# List each module like this: requires 'Moo', '== 2.005005';\n",
                &[],
                None,
            ),
        ] {
            let imported = import(files, &["app/cpanfile"]).unwrap();
            assert_eq!(imported.manifest, manifest);
            let unmoved: Vec<String> = imported
                .unmoved
                .iter()
                .map(|entry| {
                    let line = entry.line.map_or_else(String::new, |line| line.to_string());
                    format!("{}:{line} {}", entry.file, entry.what)
                })
                .collect();
            assert_eq!(unmoved, left);
            assert_eq!(
                imported.extra.get("cpanfile.snapshot").map(String::as_str),
                state
            );
        }
    }

    #[test]
    fn a_cpanfile_that_perl_refuses_is_an_error_that_names_it() {
        for (text, reason) in [
            ("requires 'Moo';\nmissing('x');\n", "missing"),
            ("requires 'Moo\n", "terminator"),
        ] {
            let error = import(&[("app/cpanfile", text)], &["app/cpanfile"]).unwrap_err();
            assert!(error.starts_with("app/cpanfile: "), "{error}");
            assert!(error.contains(reason), "{error}");
        }
    }
}
