use crate::flow;
use alloc::collections::BTreeMap;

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
