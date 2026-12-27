#[cfg(test)]
mod tests {
    use core::cell::{Cell, RefCell};
    use dx_android_ops::run::{Boot, Host, Output, run};
    use dx_test_scratch::TempDir;
    use dx_testing::cli::strings;
    use dx_testing::path_text;
    use std::fs;
    use std::io;
    use std::path::Path;

    struct Stopped(Option<String>);

    impl Boot for Stopped {
        fn ended(&mut self) -> Option<String> {
            self.0.take()
        }
    }

    struct Fake {
        avds: &'static str,
        boots_after: Cell<u32>,
        calls: RefCell<Vec<String>>,
        crash: Option<&'static str>,
        devices: &'static str,
        opens: &'static str,
        running_avd: &'static str,
        screen: &'static str,
        streamed: u8,
        taken_ports: &'static [u16],
    }

    impl Default for Fake {
        fn default() -> Self {
            Self {
                avds: "",
                boots_after: Cell::new(0),
                calls: RefCell::default(),
                crash: None,
                devices: "",
                opens: "Starting: Intent { }",
                running_avd: "",
                screen: "org.example/.Main",
                streamed: 0,
                taken_ports: &[],
            }
        }
    }

    impl Fake {
        fn note(&self, program: &Path, args: &[&str]) {
            let name = program.file_stem().expect("program name").to_string_lossy();
            self.calls
                .borrow_mut()
                .push(format!("{name} {}", args.join(" ")));
        }
    }

    impl Host for Fake {
        fn boot(&self, emulator: &Path, args: &[&str]) -> io::Result<Box<dyn Boot>> {
            self.note(emulator, args);
            Ok(Box::new(Stopped(self.crash.map(str::to_owned))))
        }

        fn capture(&self, program: &Path, args: &[&str]) -> Output {
            let answer = |stdout: &str| Output {
                code: Some(0),
                stderr: String::new(),
                stdout: stdout.to_owned(),
            };
            match args {
                ["devices"] => answer(&format!("List of devices attached\n{}\n", self.devices)),
                ["-list-avds"] => answer(self.avds),
                [_, _, "emu", ..] => answer(&format!("{}\r\nOK\r\n", self.running_avd)),
                [.., "getprop", "sys.boot_completed"] => match self.boots_after.get() {
                    0 => answer("1\n"),
                    left => {
                        self.boots_after.set(left - 1);
                        Output {
                            code: Some(1),
                            stderr: "error: device offline".to_owned(),
                            stdout: String::new(),
                        }
                    }
                },
                [.., "resolve-activity", _, _, _, _] => {
                    answer(&format!("priority=0\n{}\n", self.screen))
                }
                [.., "pidof", _, _] => answer("4321\n"),
                _ => {
                    self.note(program, args);
                    answer(self.opens)
                }
            }
        }

        fn env(&self, _name: &str) -> Option<String> {
            None
        }

        fn pause(&self) {}

        fn port_free(&self, port: u16) -> bool {
            !self.taken_ports.contains(&port)
        }

        fn stream(&self, program: &Path, args: &[&str]) -> io::Result<u8> {
            self.note(program, args);
            Ok(self.streamed)
        }
    }

    struct Sdk {
        dir: TempDir,
    }

    impl Sdk {
        fn new() -> Self {
            let dir = dx_test_scratch::tempdir("android_run");
            for name in ["adb", "emulator"] {
                fs::write(dir.path().join(name), "").expect("write a tool");
            }
            Self { dir }
        }

        fn run(&self, host: &Fake, args: &[&str]) -> Result<u8, (u8, String)> {
            let mut all = vec![
                format!("--adb={}", path_text(&self.dir.path().join("adb"))),
                format!(
                    "--emulator={}",
                    path_text(&self.dir.path().join("emulator"))
                ),
                "--apk=app.apk".to_owned(),
                "--app=org.example".to_owned(),
            ];
            all.extend(strings(args));
            run(host, &all).map_err(|failure| (failure.code, failure.message))
        }

        fn refusal(&self, host: &Fake, args: &[&str]) -> (u8, String) {
            self.run(host, args).expect_err("refused")
        }
    }

    #[test]
    fn flags_choose_what_happens_on_the_device() {
        let sdk = Sdk::new();
        let install = "adb -s phone install -r app.apk";
        let open = "adb -s phone shell am start -n 'org.example/.Main'";
        for (args, wanted) in [
            (&[][..], &[install, open][..]),
            (&["--no-install"], &[open]),
            (&["--no-open"], &[install]),
            (
                &["--log"],
                &[install, open, "adb -s phone logcat --pid=4321"],
            ),
            (&["--dump-log"], &["adb -s phone logcat -d"]),
            (
                &["--no-install", "--activity=.Other"],
                &["adb -s phone shell am start -n 'org.example/.Other'"],
            ),
            (
                &["--no-install", "--activity=com.lib/com.lib.Screen"],
                &["adb -s phone shell am start -n 'com.lib/com.lib.Screen'"],
            ),
        ] {
            let host = Fake {
                devices: "phone\tdevice",
                ..Fake::default()
            };
            assert_eq!(sdk.run(&host, args), Ok(0), "{args:?}");
            assert_eq!(host.calls.into_inner(), wanted, "{args:?}");
        }
    }

    #[test]
    fn a_device_is_found_or_an_emulator_is_started() {
        let sdk = Sdk::new();
        let two = "phone\tdevice\nemulator-5554\tdevice";
        for (devices, args, started, serial) in [
            ("phone\tdevice", &[][..], None, "phone"),
            ("phone\toffline\nother\tdevice", &[], None, "other"),
            ("emulator-5554\toffline", &[], None, "emulator-5554"),
            (two, &["--device=phone"], None, "phone"),
            (two, &["--device=Running"], None, "emulator-5554"),
            (
                two,
                &["--device=Pixel"],
                Some("emulator -avd Pixel -port 5558"),
                "emulator-5558",
            ),
            (
                "",
                &[],
                Some("emulator -avd Pixel -port 5554"),
                "emulator-5554",
            ),
        ] {
            let host = Fake {
                avds: "INFO    | Storing crashdata\nPixel\n",
                boots_after: Cell::new(3),
                devices,
                running_avd: "Running",
                taken_ports: if devices.is_empty() { &[] } else { &[5557] },
                ..Fake::default()
            };
            let mut all = vec!["--no-open"];
            all.extend(args);
            assert_eq!(sdk.run(&host, &all), Ok(0), "{devices:?} {args:?}");
            let wanted: Vec<String> = started
                .map(str::to_owned)
                .into_iter()
                .chain([format!("adb -s {serial} install -r app.apk")])
                .collect();
            assert_eq!(host.calls.into_inner(), wanted, "{devices:?} {args:?}");
        }
    }

    #[test]
    fn a_device_that_cannot_run_the_app_is_refused_with_the_fix() {
        let sdk = Sdk::new();
        for (devices, avds, args, code, wanted) in [
            (
                "a\tdevice\nb\tdevice",
                "",
                &[][..],
                2,
                "several devices are connected; name one with --device: a, b",
            ),
            (
                "",
                "One\nTwo\n",
                &[],
                2,
                "no device is connected; name the emulator to start with --device: One, Two",
            ),
            (
                "a\tdevice",
                "One\n",
                &["--device=b"],
                2,
                "no device or emulator is named \"b\"; connected: a; emulators you can start: One",
            ),
            (
                "a\tunauthorized",
                "",
                &[],
                1,
                "a does not trust this computer; accept the USB debugging prompt on its screen",
            ),
            ("a\toffline", "", &[], 1, "a is offline"),
            (
                "",
                "One\n",
                &["--dump-log"],
                1,
                "no device is connected, so there is no log to print",
            ),
        ] {
            let host = Fake {
                avds,
                devices,
                ..Fake::default()
            };
            let failure = sdk.refusal(&host, args);
            assert_eq!(failure, (code, wanted.to_owned()));
            assert!(host.calls.into_inner().is_empty(), "{wanted}");
        }
        assert_eq!(sdk.refusal(&Fake::default(), &[]).0, 127);
    }

    #[test]
    fn an_emulator_that_never_starts_ends_the_run() {
        let sdk = Sdk::new();
        for (crash, wanted) in [
            (Some("no KVM"), "before it was ready: no KVM"),
            (None, "emulator-5554 did not finish starting"),
        ] {
            let host = Fake {
                avds: "One\n",
                boots_after: Cell::new(u32::MAX),
                crash,
                ..Fake::default()
            };
            let message = sdk.refusal(&host, &[]).1;
            assert!(message.contains(wanted), "{message}");
        }
    }

    #[test]
    fn a_failed_step_ends_the_run() {
        let sdk = Sdk::new();
        let phone = || Fake {
            devices: "phone\tdevice",
            ..Fake::default()
        };
        let failed_install = Fake {
            streamed: 3,
            ..phone()
        };
        assert_eq!(sdk.run(&failed_install, &[]), Ok(3));
        assert_eq!(failed_install.calls.into_inner().len(), 1);
        let missing_screen = Fake {
            opens: "Starting: Intent { }\nError type 3\nError: does not exist",
            ..phone()
        };
        assert!(
            sdk.refusal(&missing_screen, &[])
                .1
                .contains("cannot open org.example/.Main")
        );
        let no_screen = Fake {
            screen: "No activity found",
            ..phone()
        };
        assert!(sdk.refusal(&no_screen, &[]).1.contains("--activity"));
    }

    #[test]
    fn an_apk_set_installs_its_apks_in_name_order() {
        let sdk = Sdk::new();
        let set = dx_test_scratch::tempdir("apk_set");
        let dir = set.path();
        let id = dir.join("set.app_id");
        fs::write(&id, "org.example\n").expect("write the id");
        fs::write(dir.join("toc.pb"), "").expect("write toc");
        fs::create_dir_all(dir.join("splits.apk")).expect("make a directory");
        let args = [
            format!("--adb={}", path_text(&sdk.dir.path().join("adb"))),
            format!("--apks={}", path_text(dir)),
            format!("--app-file={}", path_text(&id)),
        ];
        let host = Fake {
            devices: "phone\tdevice",
            ..Fake::default()
        };
        assert_eq!(
            run(&host, &args).expect_err("refused").message,
            format!("{} holds no APK", dir.display())
        );
        let apks = ["base-hdpi.apk", "base-master.apk", "base-x86_64.apk"];
        for index in [2, 0, 1] {
            fs::write(dir.join(apks[index]), "").expect("write an APK");
        }
        assert_eq!(run(&host, &args), Ok(0));
        let paths = apks.map(|apk| path_text(&dir.join(apk))).join(" ");
        assert_eq!(
            host.calls.into_inner(),
            [
                format!("adb -s phone install-multiple -r {paths}"),
                "adb -s phone shell am start -n 'org.example/.Main'".to_owned(),
            ]
        );
    }
}
