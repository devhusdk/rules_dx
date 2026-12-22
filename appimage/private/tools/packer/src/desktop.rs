use std::collections::{BTreeMap, BTreeSet};

const ENTRY: &str = "Desktop Entry";
const ACTION: &str = "Desktop Action ";
const EXTENSION: &str = "X-";
const RESERVED: &str = "\"'\\><~|&;$*?#()`";
const ESCAPED: &str = "\"`$\\";

const VERSIONS: [&str; 6] = ["1.0", "1.1", "1.2", "1.3", "1.4", "1.5"];

const RESERVED_CATEGORIES: [&str; 4] = ["Applet", "Screensaver", "Shell", "TrayIcon"];

const CATEGORIES: &str = "\
    2DGraphics 3DGraphics Accessibility ActionGame Adult AdventureGame Amusement \
    ArcadeGame Archiving Art ArtificialIntelligence Astronomy Audio AudioVideo \
    AudioVideoEditing Biology BlocksGame BoardGame Building COSMIC Calculator Calendar \
    CardGame CareProvider Chart Chat Chemistry Clock Compression ComputerScience \
    ConsoleOnly Construction ContactManagement Core DDE DataVisualization Database \
    Debugger DesktopSettings Development Dialup Dictionary DiscBurning Documentation \
    Economy Education Electricity Electronics Email Emulator Engineering Exercise Feed \
    FileManager FileTools FileTransfer Filesystem Finance FlowChart GNOME GTK GUIDesigner \
    Game GameTool Geography Geology Geoscience Graphics HamRadio HardwareSettings \
    HealthFitness History Humanities IDE IRCClient ImageProcessing InstantMessaging Java \
    KDE KidsGame LXQt Languages LauncherStore Literature LogicGame Maps Math \
    MedicalSoftware Medication Midi Mindfulness Mixer Monitor Motif Music Network News \
    NumericalAnalysis Nutrition OCR Office P2P PDA PackageManager ParallelComputing \
    Photography Physics Player Presentation Printing Profiling ProjectManagement \
    Publishing Qt RasterGraphics Recorder RemoteAccess RevisionControl Robotics \
    RolePlaying Scanning Science Security Sequencer Settings Shooter Simulation Sleep \
    Spirituality Sports SportsGame Spreadsheet StrategyGame System TV Telephony \
    TelephonyTools TerminalEmulator TextEditor TextTools Translation Tuner Utility \
    VectorGraphics Video VideoConference Viewer WebBrowser WebDevelopment WordProcessor \
    XFCE";

const ENVIRONMENTS: &str = "\
    Budgie COSMIC Cinnamon DDE EDE Endless Enlightenment GNOME GNOME-Classic \
    GNOME-Flashback KDE LXDE LXQt MATE Old Pantheon Phosh ROX Razor TDE Unity XFCE";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Boolean,
    Exec,
    Localized,
    Text,
}

const ENTRY_KEYS: [(&str, Kind); 27] = [
    ("Actions", Kind::Text),
    ("Categories", Kind::Text),
    ("Comment", Kind::Localized),
    ("DBusActivatable", Kind::Boolean),
    ("DocPath", Kind::Text),
    ("Exec", Kind::Exec),
    ("GenericName", Kind::Localized),
    ("Hidden", Kind::Boolean),
    ("Icon", Kind::Localized),
    ("Implements", Kind::Text),
    ("InitialPreference", Kind::Text),
    ("Keywords", Kind::Localized),
    ("MimeType", Kind::Text),
    ("Name", Kind::Localized),
    ("NoDisplay", Kind::Boolean),
    ("NotShowIn", Kind::Text),
    ("OnlyShowIn", Kind::Text),
    ("Path", Kind::Text),
    ("PrefersNonDefaultGPU", Kind::Boolean),
    ("ServiceTypes", Kind::Text),
    ("SingleMainWindow", Kind::Boolean),
    ("StartupNotify", Kind::Boolean),
    ("StartupWMClass", Kind::Text),
    ("Terminal", Kind::Boolean),
    ("TryExec", Kind::Text),
    ("Type", Kind::Text),
    ("Version", Kind::Text),
];

const ACTION_KEYS: [(&str, Kind); 3] = [
    ("Exec", Kind::Exec),
    ("Icon", Kind::Localized),
    ("Name", Kind::Localized),
];

type Group<'text> = BTreeMap<&'text str, &'text str>;

fn require(valid: bool, message: impl FnOnce() -> String) -> Result<(), String> {
    if valid { Ok(()) } else { Err(message()) }
}

fn is_key(key: &str) -> bool {
    !key.is_empty()
        && key
            .chars()
            .all(|symbol| symbol.is_ascii_alphanumeric() || symbol == '-')
}

fn is_locale(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|symbol| symbol.is_ascii_alphanumeric() || "-.@_".contains(symbol))
}

fn is_interface(name: &str) -> bool {
    name.contains('.')
        && name.split('.').all(|part| {
            !part.starts_with(|first: char| first.is_ascii_digit())
                && !part.is_empty()
                && part
                    .chars()
                    .all(|symbol| symbol.is_ascii_alphanumeric() || symbol == '_')
        })
}

fn is_mime_type(name: &str) -> bool {
    let is_token = |token: &str| {
        !token.is_empty()
            && token
                .chars()
                .all(|symbol| symbol.is_ascii_graphic() && !"()<>@,;:\\\"/[]?=".contains(symbol))
    };
    name.split_once('/')
        .is_some_and(|(kind, subtype)| is_token(kind) && is_token(subtype))
}

fn is_registered(name: &str, registry: &str) -> bool {
    name.starts_with(EXTENSION) || registry.split_whitespace().any(|known| known == name)
}

fn items<'text>(group: &Group<'text>, key: &str) -> Vec<&'text str> {
    group.get(key).map_or_else(Vec::new, |value| {
        value.split_terminator(';').collect::<Vec<_>>()
    })
}

fn parse(text: &str) -> Result<Vec<(&str, Group<'_>)>, String> {
    let mut groups: Vec<(&str, Group<'_>)> = Vec::new();
    for line in text
        .split('\n')
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
    {
        let fail = |problem: &str| Err(format!("line {line:?} {problem}"));
        if line.chars().any(char::is_control) {
            return fail("has a control character");
        }
        if line.starts_with(' ') {
            return fail("starts with a space");
        }
        if let Some(name) = line
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
        {
            if name.contains(['[', ']']) || !name.is_ascii() {
                return fail("is not a valid group");
            }
            if groups.iter().any(|&(known, _)| known == name) {
                return fail("repeats a group");
            }
            groups.push((name, Group::new()));
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            return fail("is not a comment, a group or an entry");
        };
        let Some(&mut (_, ref mut group)) = groups.last_mut() else {
            return fail("comes before the first group");
        };
        if group
            .insert(key.trim_end_matches(' '), value.trim_start_matches(' '))
            .is_some()
        {
            return fail("repeats a key");
        }
    }
    Ok(groups)
}

fn check_exec(value: &str) -> Result<(), String> {
    let command = unescape(value)?;
    let mut quoted = false;
    let mut files = 0;
    let mut symbols = command.chars();
    while let Some(symbol) = symbols.next() {
        match symbol {
            '"' => quoted = !quoted,
            '%' => match symbols.next() {
                Some('%') => {}
                Some('c' | 'i' | 'k') if !quoted => {}
                Some('F' | 'U' | 'f' | 'u') if !quoted => files += 1,
                code => {
                    let name = code.map(String::from).unwrap_or_default();
                    return Err(format!(
                        "has the field code %{name}, which is not valid here"
                    ));
                }
            },
            '\\' if quoted => require(
                symbols.next().is_some_and(|next| ESCAPED.contains(next)),
                || "has a backslash in quotes that escapes nothing".to_owned(),
            )?,
            _ => require(
                !(if quoted { ESCAPED } else { RESERVED }).contains(symbol),
                || format!("has an unescaped {symbol}"),
            )?,
        }
    }
    require(!quoted, || "has a quote that is not closed".to_owned())?;
    require(files < 2, || {
        "has more than one of %f, %F, %u and %U".to_owned()
    })
}

fn unescape(value: &str) -> Result<String, String> {
    let mut plain = String::new();
    let mut symbols = value.chars();
    while let Some(symbol) = symbols.next() {
        plain.push(match symbol {
            '\\' => match symbols.next() {
                Some('\\') => '\\',
                Some('n') => '\n',
                Some('r') => '\r',
                Some('s') => ' ',
                Some('t') => '\t',
                _ => return Err("has an escape sequence that is not valid".to_owned()),
            },
            _ => symbol,
        });
    }
    Ok(plain)
}

fn check_value(kind: Kind, value: &str) -> Result<(), String> {
    require(kind == Kind::Localized || value.is_ascii(), || {
        "must be ASCII".to_owned()
    })?;
    match kind {
        Kind::Boolean => require(["false", "true"].contains(&value), || {
            "must be true or false".to_owned()
        }),
        Kind::Exec => check_exec(value),
        Kind::Localized | Kind::Text => Ok(()),
    }
}

fn check_keys(
    group: &Group<'_>,
    keys: Option<&[(&str, Kind)]>,
    required: &[&str],
) -> Result<(), String> {
    for key in required {
        require(group.contains_key(key), || format!("has no {key}"))?;
    }
    for (&full, &value) in group {
        let (key, locale) = full
            .strip_suffix(']')
            .and_then(|rest| rest.split_once('['))
            .map_or((full, None), |(key, locale)| (key, Some(locale)));
        require(is_key(key) && locale.is_none_or(is_locale), || {
            format!("has the invalid key {full}")
        })?;
        let Some(known) = keys else {
            continue;
        };
        if key.starts_with(EXTENSION) {
            continue;
        }
        let Some(&(_, kind)) = known.iter().find(|&&(name, _)| name == key) else {
            return Err(format!(
                "has the unknown key {key}; other keys must start with {EXTENSION}"
            ));
        };
        require(
            locale.is_none() || (kind == Kind::Localized && group.contains_key(key)),
            || format!("has {full} without a {key} to translate"),
        )?;
        check_value(kind, value).map_err(|error| format!("{full} {error}"))?;
    }
    Ok(())
}

fn check_environments(entry: &Group<'_>) -> Result<(), String> {
    let only = items(entry, "OnlyShowIn");
    let not = items(entry, "NotShowIn");
    require(
        !(entry.contains_key("OnlyShowIn") && entry.contains_key("NotShowIn")),
        || "has both OnlyShowIn and NotShowIn".to_owned(),
    )?;
    only.iter().chain(&not).try_for_each(|name| {
        require(is_registered(name, ENVIRONMENTS), || {
            format!("has the unknown desktop environment {name:?}")
        })
    })
}

fn check_categories(entry: &Group<'_>) -> Result<(), String> {
    let categories = items(entry, "Categories");
    for category in &categories {
        let reserved = RESERVED_CATEGORIES.contains(category);
        require(reserved || is_registered(category, CATEGORIES), || {
            format!("has the unknown category {category:?}")
        })?;
        require(!reserved || entry.contains_key("OnlyShowIn"), || {
            format!("has the category {category}, which needs OnlyShowIn")
        })?;
        require(
            !["Audio", "Video"].contains(category) || categories.contains(&"AudioVideo"),
            || format!("has the category {category}, which needs AudioVideo"),
        )?;
    }
    Ok(())
}

fn check_entry(entry: &Group<'_>, name: &str) -> Result<(), String> {
    check_keys(
        entry,
        Some(&ENTRY_KEYS),
        &["Categories", "Exec", "Icon", "Name", "Type"],
    )?;
    let is =
        |key: &str, valid: &dyn Fn(&str) -> bool| entry.get(key).is_none_or(|text| valid(text));
    require(is("Type", &|kind| kind == "Application"), || {
        "must have Type=Application".to_owned()
    })?;
    require(
        is("Version", &|version| VERSIONS.contains(&version)),
        || format!("must have a Version from {}", VERSIONS.join(", ")),
    )?;
    require(is("Icon", &|icon| icon == name), || {
        format!("must have Icon={name}")
    })?;
    require(
        is("Exec", &|exec| exec.split(' ').next() == Some(name)),
        || format!("must have Exec={name}"),
    )?;
    require(
        is("DBusActivatable", &|active| {
            active == "false" || name.contains('.')
        }),
        || format!("has DBusActivatable=true, but {name} is not a reverse DNS name"),
    )?;
    for action in items(entry, "Actions") {
        require(is_key(action), || {
            format!("has the invalid action {action:?}")
        })?;
    }
    for mime_type in items(entry, "MimeType") {
        require(is_mime_type(mime_type), || {
            format!("has the invalid MIME type {mime_type:?}")
        })?;
    }
    for interface in items(entry, "Implements") {
        require(is_interface(interface), || {
            format!("has the invalid interface {interface:?}")
        })?;
    }
    check_environments(entry)?;
    check_categories(entry)
}

fn check_groups(entry: &Group<'_>, others: &[(&str, Group<'_>)]) -> Result<(), String> {
    let interfaces = items(entry, "Implements");
    let mut actions: BTreeSet<&str> = items(entry, "Actions").into_iter().collect();
    for &(name, ref group) in others {
        let result = if let Some(action) = name.strip_prefix(ACTION) {
            require(actions.remove(action), || {
                "is not in the Actions of the entry".to_owned()
            })
            .and_then(|()| check_keys(group, Some(&ACTION_KEYS), &["Exec", "Name"]))
        } else {
            require(
                name.starts_with(EXTENSION) || interfaces.contains(&name),
                || format!("is unknown; other groups must start with {EXTENSION}"),
            )
            .and_then(|()| check_keys(group, None, &[]))
        };
        result.map_err(|error| format!("group {name} {error}"))?;
    }
    actions.first().map_or(Ok(()), |action| {
        Err(format!("group {ACTION}{action} is missing"))
    })
}

pub(crate) fn check(text: &str, name: &str) -> Result<(), String> {
    let groups = parse(text)?;
    let Some((&(ENTRY, ref entry), others)) = groups.split_first() else {
        return Err(format!("the first group must be {ENTRY}"));
    };
    check_entry(entry, name).map_err(|error| format!("group {ENTRY} {error}"))?;
    check_groups(entry, others)
}

#[cfg(test)]
mod tests {
    use super::*;

    const APP: &str =
        "[Desktop Entry]\nType=Application\nName=App\nExec=app\nIcon=app\nCategories=Utility;\n";
    const NEW: &str = "[Desktop Action new]\nName=New\nExec=app --new\n";

    fn accepts(text: &str) {
        assert_eq!(check(text, "app"), Ok(()), "{text}");
    }

    fn rejects(text: &str, needle: &str) {
        let error = check(text, "app").unwrap_err();
        assert!(
            error.contains(needle),
            "{error:?} lacks {needle:?} for {text}"
        );
    }

    fn with(lines: &str) -> String {
        format!("{APP}{lines}\n")
    }

    fn replaced(key: &str, value: &str) -> String {
        let (before, line) = APP.split_once(&format!("\n{key}=")).unwrap();
        let (_, after) = line.split_once('\n').unwrap();
        format!("{before}\n{key}={value}\n{after}")
    }

    #[test]
    fn complete_entries_pass() {
        accepts(APP);
        accepts(&format!("# made by hand\n\n{APP}"));
        accepts(&with(
            "Name[da]=Æble\nComment = \\s\nVersion=1.5\nTerminal=true",
        ));
        accepts(&with(
            "MimeType=text/plain;x-scheme-handler/app\nX-Vendor-Key=1",
        ));
        accepts(&with("NotShowIn=KDE;X-Other;\n[X-Vendor Group]\nkey=value"));
        accepts(&with(
            "Implements=org.app.Search;\n[org.app.Search]\nkey=value",
        ));
        accepts(&with(&format!("Actions=new;\n{NEW}")));
        accepts(&with("OnlyShowIn=GNOME;").replace("Utility;", "TrayIcon;"));
        accepts(&replaced("Categories", "AudioVideo;Audio;X-Mine"));
    }

    #[test]
    fn broken_lines_fail() {
        rejects("", "first group must be Desktop Entry");
        rejects(
            &format!("[X-Other]\n{APP}"),
            "first group must be Desktop Entry",
        );
        rejects(&format!("Name=App\n{APP}"), "before the first group");
        rejects(&APP.replace('\n', "\r\n"), "control character");
        rejects(&with(" Comment=x"), "starts with a space");
        rejects(&with("junk"), "not a comment, a group or an entry");
        rejects(&with("Name=Again"), "repeats a key");
        rejects(&with(APP), "repeats a group");
        rejects(&with("[X-[a]"), "not a valid group");
    }

    #[test]
    fn unknown_and_misused_keys_fail() {
        for key in ["Type", "Name", "Exec", "Icon", "Categories"] {
            let entry = replaced(key, "").replace(&format!("{key}=\n"), "");
            rejects(&entry, &format!("has no {key}"));
        }
        rejects(&with("URL=x"), "unknown key URL");
        rejects(&with("Na_me=x"), "invalid key Na_me");
        rejects(&with("Name[a b]=x"), "invalid key Name[a b]");
        rejects(&with("Comment[da]=x"), "without a Comment");
        rejects(&with("Terminal=true\nTerminal[da]=true"), "Terminal[da]");
        rejects(&with("Terminal=yes"), "must be true or false");
        rejects(&with("Path=/ø"), "must be ASCII");
    }

    #[test]
    fn values_must_fit_the_application() {
        rejects(&replaced("Type", "Link"), "Type=Application");
        rejects(&replaced("Icon", "app.png"), "Icon=app");
        rejects(&replaced("Exec", "application"), "Exec=app");
        rejects(&with("Version=2.0"), "Version from 1.0");
        rejects(&with("DBusActivatable=true"), "reverse DNS");
        rejects(&with("MimeType=text"), "invalid MIME type \"text\"");
        rejects(&with("MimeType=text/a b"), "invalid MIME type");
        rejects(&with("Implements=Search"), "invalid interface \"Search\"");
        rejects(&with("Implements=org.2app"), "invalid interface");
        rejects(&with("OnlyShowIn=gnome"), "unknown desktop environment");
        rejects(&with("OnlyShowIn=GNOME\nNotShowIn=KDE"), "both OnlyShowIn");
        rejects(&replaced("Categories", "Utilities;"), "unknown category");
        rejects(&replaced("Categories", "Video;"), "needs AudioVideo");
        rejects(&replaced("Categories", "Shell;"), "needs OnlyShowIn");
    }

    #[test]
    fn exec_follows_the_quoting_rules() {
        for exec in [
            "app %U",
            "app %i %c %k 100%%",
            "app \"a b;c\"",
            r#"app "\\"\\$\\`\\\\""#,
            r"app a\sb",
        ] {
            accepts(&replaced("Exec", exec));
        }
        for (exec, needle) in [
            ("app %f %U", "more than one"),
            ("app %d", "field code %d"),
            ("app %", "field code %,"),
            ("app \"%f\"", "field code %f"),
            ("app \"a", "not closed"),
            ("app $HOME", "unescaped $"),
            ("app \"$HOME\"", "unescaped $"),
            (r#"app "a\\b""#, "escapes nothing"),
            (r"app a\qb", "escape sequence"),
        ] {
            rejects(&replaced("Exec", exec), needle);
        }
    }

    #[test]
    fn actions_and_groups_match_the_entry() {
        rejects(&with("Actions=new;"), "Desktop Action new is missing");
        rejects(&with(NEW), "not in the Actions");
        rejects(&with("Actions=n_w;"), "invalid action \"n_w\"");
        let action = with(&format!("Actions=new;\n{NEW}"));
        rejects(&action.replace("Name=New\n", ""), "has no Name");
        rejects(&format!("{action}Terminal=true"), "unknown key Terminal");
        rejects(&action.replace("--new", "$new"), "unescaped $");
        rejects(&with("[org.app.Search]"), "is unknown");
        rejects(&with("[X-Vendor]\nna_me=x"), "invalid key na_me");
    }
}
