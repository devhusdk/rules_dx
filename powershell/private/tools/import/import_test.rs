#[cfg(test)]
mod tests {
    use dx_import::{Imported, Request};
    use dx_lock::{Download, Error};
    use dx_test_scratch::tempdir;
    use std::cell::RefCell;
    use std::fs;

    const HOST: &str = "https://www.powershellgallery.com/";

    type Entry = (&'static str, &'static str, &'static str);

    struct Gallery {
        asked: RefCell<Vec<String>>,
        next: String,
    }

    impl Gallery {
        fn new() -> Self {
            Self {
                asked: RefCell::default(),
                next: format!("{HOST}page2"),
            }
        }
    }

    fn feed(name: &str, entries: &[Entry], next: Option<&str>) -> Vec<u8> {
        let entries: String = entries
            .iter()
            .map(|(version, published, needs)| {
                format!(
                    "<entry><title type=\"text\">{name}</title><author><name /></author><m:properties><d:Version>{version}</d:Version><d:Published m:type=\"Edm.DateTime\">{published}-01-01T00:00:00</d:Published><d:Dependencies>{needs}</d:Dependencies></m:properties></entry>"
                )
            })
            .collect::<Vec<_>>()
            .concat();
        let next = next.map_or_else(String::new, |url| {
            format!("<link rel=\"next\" href=\"{url}\" />")
        });
        format!("<?xml version=\"1.0\"?><feed xmlns:d=\"d\" xmlns:m=\"m\"><title />{entries}{next}</feed>")
            .into_bytes()
    }

    impl Download for Gallery {
        fn bytes(&self, url: &str) -> Result<Vec<u8>, Error> {
            if url == self.next {
                return Ok(feed("Pester", &[("5.10.0", "2024", "")], None));
            }
            let name = url
                .strip_prefix(HOST)
                .and_then(|rest| rest.split('\'').nth(1))
                .ok_or_else(|| Error::new(format!("unexpected download of {url}")))?;
            self.asked.borrow_mut().push(name.to_owned());
            Ok(match name.to_lowercase().as_str() {
                "pester" => feed(
                    "Pester",
                    &[
                        ("4.10.1", "2020", ""),
                        ("5.6.1", "2024", ""),
                        ("6.0.0-alpha1", "2024", ""),
                    ],
                    Some(&self.next),
                ),
                "tools" => feed(
                    "Tools",
                    &[
                        ("1.0", "2019", ""),
                        (
                            "1.4.0",
                            "2020",
                            "Base:[1.0.0, 2.0.0):|Core:[2.4.0, 2.4.0]:net|:",
                        ),
                        ("1.9.0", "1900", ""),
                        ("2.0.0", "2021", "Base:2.0.0:"),
                    ],
                    None,
                ),
                "base" => feed(
                    "Az.Base",
                    &[
                        ("1.0.0", "2020", ""),
                        ("1.8.2.1", "2020", ""),
                        ("2.1.0", "2021", ""),
                    ],
                    None,
                ),
                "core" => feed(
                    "Core",
                    &[("2.4.0", "1900", ""), ("2.5.0", "2021", "")],
                    None,
                ),
                _ => feed("", &[], None),
            })
        }
    }

    fn import(files: &[(&str, &[u8])], gallery: &Gallery) -> Result<Imported, String> {
        let dir = tempdir("powershell-import-");
        for &(rel, text) in files {
            let path = dir.path().join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        powershell_import::import(
            &Request {
                files: files.iter().map(|&(rel, _)| rel.to_owned()).collect(),
                root: dir.path().to_path_buf(),
            },
            gallery,
        )
        .map_err(|error| error.to_string())
    }

    #[test]
    fn module_files_become_exact_gallery_versions() {
        const DEPEND: &str = "@{
    PSDependOptions = @{ Target = 'CurrentUser' }
    pester = 'latest'
    Tools = @{ Version = '1.4.0'; Parameters = @{ Repository = 'PSGallery' } }
    'owner/repo' = 'main'
    'Git::https://user:secret@example.com/x.git' = 'v1'
    Private = @{ Version = '1.0'; Parameters = @{ Repository = 'Corp' } }
    Odd = '1.x'
}
";
        const SHOP: &str = "@{
    ModuleVersion = '1.0.0'
    RequiredModules = @(
        'Helpers', '.\\near\\Near.psd1', 'Microsoft.PowerShell.Utility',
        @{ ModuleName = 'Tools'; ModuleVersion = '1.0'; MaximumVersion = '1.*' }
        @{ ModuleName = 'Pester'; RequiredVersion = '4.10.1' }
    )
}
";
        const OTHER: &str = "@{ RequiredModules = @(@{ ModuleName = 'Pester'; ModuleVersion = '5.0' }, @{ ModuleName = 'Core'; ModuleVersion = '9.0' }) }";
        let wide: Vec<u8> = format!("\u{feff}{OTHER}")
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        for (files, manifest, left) in [
            (
                &[("build.depend.psd1", DEPEND.as_bytes())][..],
                "@{\n    'Az.Base' = '1.8.2.1'\n    Core = '2.4.0'\n    Pester = '5.10.0'\n    Tools = '1.4.0'\n}\n",
                &[
                    "build.depend.psd1:5: owner/repo; dx takes only modules of the PowerShell Gallery; copy its sources into the repository",
                    "build.depend.psd1:6: https://example.com/x.git (Git); dx takes only modules of the PowerShell Gallery; copy its sources into the repository",
                    "build.depend.psd1:7: Private from Corp; dx takes only modules of the PowerShell Gallery; copy its sources into the repository",
                    "build.depend.psd1:8: Odd 1.x; add it to PSGallery.requirements.psd1 with the version from the PowerShell Gallery",
                ][..],
            ),
            (
                &[
                    ("Helpers/Helpers.psd1", b"@{ ModuleVersion = '1.0' }"),
                    ("en-US/Text.psd1", b"ConvertFrom-StringData @'\nA=1\n'@\n"),
                    ("Shop/Shop.psd1", SHOP.as_bytes()),
                ],
                "@{\n    'Az.Base' = '1.8.2.1'\n    Core = '2.4.0'\n    Pester = '4.10.1'\n    Tools = '1.4.0'\n}\n",
                &[
                    "Shop/Shop.psd1:4: Microsoft.PowerShell.Utility; the PowerShell Gallery does not have it; nothing to do if it comes with PowerShell, otherwise copy its sources into the repository",
                ],
            ),
            (
                &[
                    ("Other.psd1", &wide),
                    (
                        "requirements.psd1",
                        b"@{ Tools = '[2.0,3.0)'; Pester = '4.10.1' }",
                    ),
                ],
                "@{\n    'Az.Base' = '2.1.0'\n    Pester = '4.10.1'\n    Tools = '2.0.0'\n}\n",
                &[
                    "Other.psd1:1: Core 9.0 or newer; add it to PSGallery.requirements.psd1 with the version from the PowerShell Gallery",
                    "Other.psd1:1: Pester 5.0 or newer; the import took 4.10.1",
                ],
            ),
            (&[("Alone.psd1", b"@{ ModuleVersion = '1.0' }")], "", &[]),
        ] {
            let imported = import(files, &Gallery::new()).unwrap();
            assert_eq!(imported.manifest, manifest);
            let mut unmoved: Vec<String> =
                imported.unmoved.iter().map(ToString::to_string).collect();
            unmoved.sort();
            assert_eq!(unmoved, left);
        }
    }

    #[test]
    fn a_module_is_looked_up_once_and_only_on_the_gallery() {
        let files = [("requirements.psd1", &b"@{ Pester = ''; Tools = '1.0' }"[..])];
        let gallery = Gallery::new();
        let _imported = import(&files, &gallery).unwrap();
        assert_eq!(*gallery.asked.borrow(), ["Pester", "Tools"]);
        let elsewhere = Gallery {
            next: "https://example.com/page2".to_owned(),
            ..Gallery::new()
        };
        let error = import(&files, &elsewhere).unwrap_err();
        assert!(
            error.ends_with("the next page is at https://example.com/page2"),
            "{error}"
        );
    }

    #[test]
    fn a_broken_file_fails_only_where_modules_can_be_lost() {
        for (file, text) in [
            ("requirements.psd1", "@{ Pester = "),
            ("Shop.psd1", "@{ RequiredModules = @('Pester' }"),
        ] {
            let error = import(&[(file, text.as_bytes())], &Gallery::new()).unwrap_err();
            assert!(error.starts_with(&format!("{file}: line 1: ")), "{error}");
        }
    }
}
