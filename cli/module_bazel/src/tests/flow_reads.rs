use crate::flow;
use alloc::collections::BTreeMap;

fn reads(globals: &[&str], params: &[&str]) -> flow::Reads {
    flow::Reads {
        globals: globals.iter().map(ToString::to_string).collect(),
        params: params.iter().map(ToString::to_string).collect(),
    }
}

#[test]
fn flow_bindings_name_what_each_global_is() {
    let found = flow::bindings(
        "load(\":a.bzl\", b = \"c\")\nN = \"n\"\nM = N\nr = repository_rule(implementation = _impl, attrs = {})\nL = [1]\n\ndef _impl(ctx):\n    pass\n",
    )
    .expect("parses");
    assert_eq!(
        found,
        BTreeMap::from([
            (
                "b".to_owned(),
                flow::Binding::Load {
                    module: ":a.bzl".to_owned(),
                    symbol: "c".to_owned(),
                },
            ),
            ("N".to_owned(), flow::Binding::Str("n".to_owned())),
            ("M".to_owned(), flow::Binding::Alias("N".to_owned())),
            (
                "r".to_owned(),
                flow::Binding::Call {
                    callee: "repository_rule".to_owned(),
                    implementation: Some("_impl".to_owned()),
                },
            ),
            ("L".to_owned(), flow::Binding::Other),
            ("_impl".to_owned(), flow::Binding::Def),
        ])
    );
}

#[test]
fn flow_calls_read_their_arguments_and_the_control_around_them() {
    let found = flow::function(
        "def f(mctx, extra = D):\n    seen = []\n    for mod in mctx.modules:\n        for tag in mod.tags.pin:\n            if tag.name in SKIP:\n                continue\n            seen.append(tag.name)\n            rule(name = tag.name, src = S)\n    for name in [\"a\", \"b\"]:\n        rule(name = name, deps = seen)\n    mctx.file(\"x\", extra)\n    TEXT.format(1)\n",
        "f",
    )
    .expect("parses")
    .expect("defined");
    let tag_name = flow::Value::Attr(
        Box::new(flow::Value::Tag("pin".to_owned())),
        "name".to_owned(),
    );
    let control = reads(&["SKIP"], &["extra", "mctx"]);
    assert_eq!(
        found.params,
        vec![
            flow::Param {
                default: None,
                kind: flow::ParamKind::Normal,
                name: "mctx".to_owned(),
            },
            flow::Param {
                default: Some(flow::Arg {
                    reads: reads(&["D"], &[]),
                    value: flow::Value::Global("D".to_owned()),
                }),
                kind: flow::ParamKind::Normal,
                name: "extra".to_owned(),
            },
        ]
    );
    assert_eq!(
        found.calls,
        vec![
            flow::FlowCall {
                callee: flow::Callee::Global("rule".to_owned()),
                control: control.clone(),
                named: vec![
                    (
                        "name".to_owned(),
                        flow::Arg {
                            reads: reads(&[], &["extra", "mctx"]),
                            value: tag_name,
                        },
                    ),
                    (
                        "src".to_owned(),
                        flow::Arg {
                            reads: reads(&["S"], &[]),
                            value: flow::Value::Global("S".to_owned()),
                        },
                    ),
                ],
                positional: Vec::new(),
                unpacked: None,
            },
            flow::FlowCall {
                callee: flow::Callee::Global("rule".to_owned()),
                control: control.clone(),
                named: vec![
                    (
                        "name".to_owned(),
                        flow::Arg {
                            reads: reads(&[], &[]),
                            value: flow::Value::Str(["a".to_owned(), "b".to_owned()].into()),
                        },
                    ),
                    (
                        "deps".to_owned(),
                        flow::Arg {
                            reads: reads(&[], &["extra", "mctx"]),
                            value: flow::Value::Unknown,
                        },
                    ),
                ],
                positional: Vec::new(),
                unpacked: None,
            },
            flow::FlowCall {
                callee: flow::Callee::Member("TEXT".to_owned(), "format".to_owned()),
                control,
                named: Vec::new(),
                positional: vec![flow::Arg {
                    reads: reads(&[], &[]),
                    value: flow::Value::Unknown,
                }],
                unpacked: None,
            },
        ]
    );
    assert_eq!(
        found.writes,
        BTreeMap::from([("mctx".to_owned(), reads(&["SKIP"], &["extra"]))])
    );
    assert!(!found.opaque);
}
