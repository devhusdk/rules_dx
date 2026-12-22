use crate::schema::{Report, Results};

const TRACE: &[u8] = b"TypeError: boom\n    at main (node:internal)\n";

#[test]
fn a_crash_is_told_apart_from_a_result() {
    for (codes, report, code, output, crashed) in [
        (&[][..], Report::None, -0x3FFF_FFFB, &b""[..], true),
        (&[], Report::None, -0x1FBC_BD5A, b"", true),
        (&[], Report::None, -1, b"", false),
        (&[], Report::None, 127, b"", true),
        (&[], Report::None, 137, b"", true),
        (&[], Report::None, 125, b"", false),
        (&[], Report::None, 228, b"", false),
        (&[0, 137], Report::None, 137, b"", false),
        (&[0, 1], Report::None, 1, TRACE, false),
        (&[0, 1], Report::None, 2, b"", true),
        (&[0], Report::None, 1, b"", true),
        (&[0, 1], Report::Files, 0, b"", false),
        (&[0, 1], Report::Files, 1, TRACE, true),
        (&[0, 1], Report::Files, 1, b"would reformat a.toml", false),
        (
            &[0, 1],
            Report::Files,
            1,
            b"would reformat dir\\a.toml",
            false,
        ),
        (&[0, 1], Report::Files, 1, b"would reformat b.toml", true),
        (&[0, 1], Report::Json, 0, b"", false),
        (&[0, 1], Report::Json, 1, b"", true),
        (&[0, 1], Report::Json, 1, TRACE, true),
        (&[0, 1], Report::Json, 1, b"[{\"file\": \"a.t", true),
        (&[0, 1], Report::Json, 1, b"[]\n", false),
        (&[0, 1], Report::Json, 1, b"{\"a\": 1}\n{\"b\": 2}\n", false),
    ] {
        let results = Results {
            codes: codes.to_vec(),
            report,
        };
        let files = ["dir/a.toml".to_owned()];
        for outputs in [[output, b""], [b"", output]] {
            let crash = results.crash(code, &outputs, &files);
            assert_eq!(
                crash.is_some(),
                crashed,
                "{results:?} {code:?} {}: {crash:?}",
                String::from_utf8_lossy(output)
            );
        }
    }
}
