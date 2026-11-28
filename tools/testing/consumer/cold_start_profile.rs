use dx_testing::serde_json::{Value, json};

const SLOWEST_SHOWN: usize = 10;

const ACTION: &str = "action processing";
const FETCH: &str = "Fetching repository";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub micros: u64,
    pub category: String,
    pub name: String,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Profile {
    pub fetch_micros: u64,
    pub steps: Vec<Step>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    pub phase: &'static str,
    pub wall_micros: u64,
    pub profile: Result<Profile, String>,
}

fn fetching(category: &str) -> bool {
    category == FETCH || category.to_ascii_lowercase().contains("bzlmod")
}

fn step_name(event: &Value, name: &str) -> String {
    let args = event.get("args");
    let text = |key: &str| {
        args.and_then(|args| args.get(key))
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
    };
    let mnemonic = text("mnemonic").map_or_else(String::new, |mnemonic| format!("[{mnemonic}] "));
    let target = text("target").map_or_else(String::new, |target| format!(" ({target})"));
    format!("{mnemonic}{name}{target}")
}

fn union_micros(mut spans: Vec<(u64, u64)>) -> u64 {
    spans.sort_unstable();
    let mut total = 0u64;
    let mut open: Option<(u64, u64)> = None;
    for (start, end) in spans {
        open = match open {
            Some((from, to)) if start <= to => Some((from, to.max(end))),
            Some((from, to)) => {
                total = total.saturating_add(to - from);
                Some((start, end))
            }
            None => Some((start, end)),
        };
    }
    total.saturating_add(open.map_or(0, |(from, to)| to - from))
}

/// Reads a Bazel JSON trace profile into the time spent fetching and its action and fetch steps.
///
/// # Errors
///
/// Returns `Err` when the text is not a trace profile.
pub fn read(text: &str) -> Result<Profile, String> {
    let trace: Value =
        dx_testing::serde_json::from_str(text).map_err(|error| format!("profile: {error}"))?;
    let events = trace
        .get("traceEvents")
        .and_then(Value::as_array)
        .ok_or("profile has no traceEvents")?;
    let mut spans = Vec::new();
    let mut steps = Vec::new();
    for event in events {
        let field = |key: &str| event.get(key).and_then(Value::as_str);
        let (Some(category), Some(micros)) =
            (field("cat"), event.get("dur").and_then(Value::as_u64))
        else {
            continue;
        };
        let name = field("name").unwrap_or_default();
        let fetch = fetching(category);
        if fetch {
            let start = event.get("ts").and_then(Value::as_u64).unwrap_or(0);
            spans.push((start, start.saturating_add(micros)));
        }
        if fetch || category == ACTION {
            steps.push(Step {
                micros,
                category: category.to_owned(),
                name: step_name(event, name),
            });
        }
    }
    Ok(Profile {
        fetch_micros: union_micros(spans),
        steps,
    })
}

fn seconds(micros: u64) -> String {
    format!("{}.{}s", micros / 1_000_000, micros / 100_000 % 10)
}

fn phase_micros(commands: &[Command]) -> Vec<(&'static str, u64)> {
    let mut fetch_micros = 0u64;
    let mut phases: Vec<(&'static str, u64)> = Vec::new();
    for command in commands {
        let fetch = command
            .profile
            .as_ref()
            .map_or(0, |profile| profile.fetch_micros);
        fetch_micros = fetch_micros.saturating_add(fetch);
        let rest = command.wall_micros.saturating_sub(fetch);
        match phases.iter_mut().find(|(phase, _)| *phase == command.phase) {
            Some((_, micros)) => *micros = micros.saturating_add(rest),
            None => phases.push((command.phase, rest)),
        }
    }
    let total = commands
        .iter()
        .fold(0u64, |sum, command| sum.saturating_add(command.wall_micros));
    phases.insert(0, ("fetch", fetch_micros));
    phases.push(("total", total));
    phases
}

fn slowest(commands: &[Command]) -> Vec<&Step> {
    let mut steps: Vec<&Step> = commands
        .iter()
        .filter_map(|command| command.profile.as_ref().ok())
        .flat_map(|profile| &profile.steps)
        .collect();
    steps.sort_by(|left, right| {
        right
            .micros
            .cmp(&left.micros)
            .then_with(|| left.name.cmp(&right.name))
    });
    steps.truncate(SLOWEST_SHOWN);
    steps
}

/// Renders the phase seconds and the slowest steps of the cold start `stem` as text and as JSON.
#[must_use]
pub fn report(stem: &str, commands: &[Command]) -> (String, Value) {
    let phases = phase_micros(commands);
    let slow = slowest(commands);
    let listed: Vec<String> = phases
        .iter()
        .map(|(phase, micros)| format!("{phase} {}", seconds(*micros)))
        .collect();
    let mut text = format!("{stem} cold start takes {}\n", listed.join(", "));
    for command in commands {
        if let Err(error) = &command.profile {
            text.push_str(&format!(
                "{stem} {} profile unreadable: {error}\n",
                command.phase
            ));
        }
    }
    text.push_str(&format!("{stem} cold start slowest steps:\n"));
    for step in &slow {
        text.push_str(&format!(
            "  {} {}: {}\n",
            seconds(step.micros),
            step.category,
            step.name
        ));
    }
    let value = json!({
        "phases_ms": phases
            .iter()
            .map(|(phase, micros)| ((*phase).to_owned(), json!(micros / 1000)))
            .collect::<dx_testing::serde_json::Map<String, Value>>(),
        "slowest": slow
            .iter()
            .map(|step| json!({"ms": step.micros / 1000, "category": step.category, "name": step.name}))
            .collect::<Vec<Value>>(),
    });
    (text, value)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRACE: &str = r#"{"traceEvents":[
        {"cat":"build phase marker","name":"Launch Blaze","ph":"i","ts":0},
        {"cat":"Fetching repository","name":"@@go_sdk","ph":"X","ts":100,"dur":400},
        {"cat":"Fetching repository","name":"@@rules_cc+","ph":"X","ts":300,"dur":400},
        {"cat":"bzlmod","name":"module extension go_sdk","ph":"X","ts":1000,"dur":50},
        {"cat":"action processing","name":"Compiling a.go","ph":"X","ts":2000,"dur":3000,"args":{"mnemonic":"GoCompilePkg","target":"//:a"}},
        {"cat":"general information","name":"runAnalysisPhase","ph":"X","ts":0,"dur":9000}
    ]}"#;

    #[test]
    fn fetch_time_is_the_union_of_fetch_spans_and_steps_are_actions_and_fetches() {
        let profile = read(TRACE).unwrap_or_default();
        assert_eq!(profile.fetch_micros, 650);
        let names: Vec<&str> = profile
            .steps
            .iter()
            .map(|step| step.name.as_str())
            .collect();
        assert_eq!(
            names,
            [
                "@@go_sdk",
                "@@rules_cc+",
                "module extension go_sdk",
                "[GoCompilePkg] Compiling a.go (//:a)",
            ]
        );
        assert!(read("{}").is_err());
    }

    #[test]
    fn each_phase_is_its_wall_time_less_its_fetches() {
        let profile = |fetch_micros| {
            Ok(Profile {
                fetch_micros,
                steps: vec![Step {
                    micros: fetch_micros,
                    category: FETCH.to_owned(),
                    name: format!("@@r{fetch_micros}"),
                }],
            })
        };
        let commands = [
            Command {
                phase: "analysis",
                wall_micros: 10_000_000,
                profile: profile(4_000_000),
            },
            Command {
                phase: "build",
                wall_micros: 20_000_000,
                profile: profile(1_500_000),
            },
            Command {
                phase: "test",
                wall_micros: 3_000_000,
                profile: Err("missing".to_owned()),
            },
        ];
        let (text, value) = report("go", &commands);
        assert_eq!(
            text,
            "go cold start takes fetch 5.5s, analysis 6.0s, build 18.5s, test 3.0s, total 33.0s\n\
             go test profile unreadable: missing\n\
             go cold start slowest steps:\n  \
             4.0s Fetching repository: @@r4000000\n  \
             1.5s Fetching repository: @@r1500000\n"
        );
        assert_eq!(value["phases_ms"]["fetch"], 5500);
        assert_eq!(value["phases_ms"]["total"], 33_000);
        assert_eq!(value["slowest"][0]["ms"], 4000);
    }
}
