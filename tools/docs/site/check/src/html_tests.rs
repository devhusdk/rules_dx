use alloc::collections::BTreeMap;

use super::{Element, Node, parse};

fn element(name: &str, attributes: &[(&str, &str)], children: Vec<Node>) -> Node {
    Node::Element(Element {
        attributes: attributes
            .iter()
            .map(|&(key, value)| (key.to_owned(), value.to_owned()))
            .collect::<BTreeMap<_, _>>(),
        children,
        name: name.to_owned(),
        ..Element::default()
    })
}

fn text(value: &str) -> Node {
    Node::Text(value.to_owned())
}

fn without_spans(nodes: &[Node]) -> Vec<Node> {
    nodes
        .iter()
        .map(|node| match *node {
            Node::Element(ref found) => Node::Element(Element {
                attributes: found.attributes.clone(),
                children: without_spans(&found.children),
                name: found.name.clone(),
                ..Element::default()
            }),
            Node::Text(ref value) => Node::Text(value.clone()),
        })
        .collect()
}

#[test]
fn elements_nest_with_their_attributes_text_and_void_tags() {
    let html = "<metadata x=1><META name='viewport' CONTENT=\"a, b\"><meta charset=utf-8 hidden/>\
                <meta name=\"x\" name=\"y\"></metadata>\
                <p data-id=\"no\" id=\"yes\">a &amp; <code>b&lt;c</code><br>d</p>\
                <script>let a = '<a href=\"ghost.html\">';</script><ul><li class=\"x\">open";
    assert_eq!(
        without_spans(&parse(html).children),
        [
            element(
                "metadata",
                &[("x", "1")],
                vec![
                    element("meta", &[("content", "a, b"), ("name", "viewport")], vec![]),
                    element("meta", &[("charset", "utf-8"), ("hidden", "")], vec![]),
                    element("meta", &[("name", "x")], vec![]),
                ],
            ),
            element(
                "p",
                &[("data-id", "no"), ("id", "yes")],
                vec![
                    text("a & "),
                    element("code", &[], vec![text("b<c")]),
                    element("br", &[], vec![]),
                    text("d"),
                ],
            ),
            element(
                "script",
                &[],
                vec![text("let a = '<a href=\"ghost.html\">';")]
            ),
            element(
                "ul",
                &[],
                vec![element("li", &[("class", "x")], vec![text("open")])]
            ),
        ]
    );
}

#[test]
fn an_element_spans_its_tags_and_its_inner_html() {
    let html = "<body><main>\n<h1>A</h1>\n<p>b<i>c</p></main></body>";
    let document = parse(html);
    let found: Vec<(&str, &str, &str)> = document
        .elements()
        .into_iter()
        .map(|found| {
            (
                found.name.as_str(),
                &html[found.outer.clone()],
                &html[found.inner.clone()],
            )
        })
        .collect();
    assert_eq!(
        found,
        [
            (
                "body",
                "<body><main>\n<h1>A</h1>\n<p>b<i>c</p></main></body>",
                "<main>\n<h1>A</h1>\n<p>b<i>c</p></main>",
            ),
            (
                "main",
                "<main>\n<h1>A</h1>\n<p>b<i>c</p></main>",
                "\n<h1>A</h1>\n<p>b<i>c</p>",
            ),
            ("h1", "<h1>A</h1>", "A"),
            ("p", "<p>b<i>c</p>", "b<i>c"),
            ("i", "<i>c", "c"),
        ]
    );
    assert_eq!(document.named("p")[0].text(), "bc");
}
