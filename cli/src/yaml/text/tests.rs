use super::{Doc, NodeKind, Value, parse_yaml, stringify};
use crate::text::path_segments;

#[test]
fn nodes_carry_the_byte_ranges_of_their_text() {
    let text = "é: x # c\nflow: [a, b]\nlist:\n  - y\n  - |\n    one\n\nz: 1\n";
    let doc = Doc::parse(text);
    let root = doc.root.as_ref().expect("a root");
    let (key, value) = &root.pairs()[0];
    assert_eq!(&text[key.start..key.end], "é");
    assert_eq!(doc.source(Some(value)), "x");
    let flow = root.get("flow").expect("flow");
    assert_eq!(doc.source(Some(flow)), "[a, b]");
    assert_eq!(
        &text[flow.node_end..],
        "list:\n  - y\n  - |\n    one\n\nz: 1\n"
    );
    let items = root.get("list").expect("list").items();
    assert_eq!(doc.source(Some(&items[0])), "y");
    assert_eq!(doc.source(Some(&items[1])), "|\n    one\n");
    assert_eq!(doc.line_of(root.get("z").expect("z").start), 8);
}

#[test]
fn an_alias_resolves_to_its_anchor_s_value() {
    let doc = Doc::parse("a: &x {b: [1, 2]}\nc: *x\n");
    let root = doc.root.as_ref().expect("a root");
    let alias = root.get("c").expect("c");
    assert!(matches!(alias.kind, NodeKind::Alias(id) if id > 0));
    assert!(alias.anchored());
    let anchored = Value::Map(vec![(
        Value::Str("b".into()),
        Value::Seq(vec![Value::Int(1), Value::Int(2)]),
    )]);
    assert_eq!(doc.resolve(alias), Some(anchored.clone()));
    assert_eq!(
        doc.value(),
        Ok(Value::Map(vec![
            (Value::Str("a".into()), anchored.clone()),
            (Value::Str("c".into()), anchored),
        ]))
    );
}

#[test]
fn a_duplicate_key_is_an_error_on_its_line_and_the_tree_is_still_read() {
    let text = "a: 1\nb: 2\na: 3\n";
    let doc = Doc::parse(text);
    let e = doc.error().expect("an error");
    assert_eq!(
        e.reason,
        "invalid YAML: duplicated key in mapping at line 3, column 1"
    );
    assert_eq!(e.line, 3);
    assert_eq!(doc.root.as_ref().map(|r| r.pairs().len()), Some(3));
    assert_eq!(parse_yaml(text).map_err(|e| e.line), Err(3));
    // A key and its alias are the same key; 1 and "1" are not.
    assert!(Doc::parse("&k a: 1\n*k : 2\n").error().is_some());
    assert!(parse_yaml("1: a\n\"1\": b\n").is_ok());
}

#[test]
fn a_key_that_is_not_a_scalar_is_an_error_on_its_line() {
    for (text, line) in [
        ("a: 1\n? [x, y]\n: 2\n", 2),
        ("a: 1\nb:\n  {c: 1}: 2\n", 3),
        ("x: &m {k: v}\n*m : 1\n", 2),
    ] {
        let e = parse_yaml(text).expect_err(text);
        assert_eq!(e.line, line, "{text}");
        assert!(
            e.reason
                .starts_with("invalid YAML: a key must be a plain value at line "),
            "{}",
            e.reason
        );
    }
}

#[test]
fn an_integer_above_2_pow_53_round_trips() {
    let big = 9_007_199_254_740_993_i64;
    let value = parse_yaml(&format!("n: {big}\n")).expect("parses");
    assert_eq!(value.get("n"), Some(&Value::Int(big)));
    assert_eq!(stringify(&value), format!("n: {big}\n"));
    assert_eq!(
        serde_json::to_string(&value).expect("JSON"),
        format!("{{\"n\":{big}}}")
    );
    assert_eq!(
        parse_yaml("f: 1.5\n").expect("parses").get("f"),
        Some(&Value::Float(1.5))
    );
}

#[test]
fn a_second_document_and_too_many_aliases_are_errors() {
    assert_eq!(parse_yaml("a: 1\n---\nb: 2\n").map_err(|e| e.line), Err(2));
    let mut bomb = String::from("a: &a [x, x, x, x, x, x, x, x, x, x]\n");
    for (prev, name) in ["a", "b", "c", "d", "e", "f"]
        .iter()
        .zip(["b", "c", "d", "e", "f", "g"])
    {
        bomb.push_str(&format!(
            "{name}: &{name} [*{prev}, *{prev}, *{prev}, *{prev}, *{prev}, *{prev}, *{prev}, *{prev}, *{prev}, *{prev}]\n"
        ));
    }
    let e = parse_yaml(&bomb).expect_err("past the budget");
    assert!(
        e.reason.contains("alias expansion exceeded"),
        "{}",
        e.reason
    );
}

#[test]
fn a_list_item_s_line_is_its_dash_past_comments_between_the_dash_and_the_item() {
    let at = |text: &str, path: &str| Doc::parse(text).line_of_path(&path_segments(path));
    assert_eq!(
        at("version: x\nsteps:\n  - # first\n    uses: a\n", "steps[0]"),
        Some(3)
    );
    assert_eq!(
        at(
            "version: x\nsteps:\n  - # one\n    # two\n    uses: a\n",
            "steps[0]"
        ),
        Some(3)
    );
    assert_eq!(
        at("version: x\nsteps:\n  - uses: a\n  - uses: b\n", "steps[1]"),
        Some(4)
    );
}
