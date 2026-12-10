use super::Verdict;

#[test]
fn a_verdict_is_parsed_from_its_name_and_written_back() {
    for v in [Verdict::Pass, Verdict::Fail, Verdict::Blocked] {
        assert_eq!(Verdict::parse(v.as_str()), Some(v));
        assert_eq!(
            serde_json::to_string(&v).unwrap(),
            format!("\"{}\"", v.as_str())
        );
    }
}

#[test]
fn any_other_text_is_no_verdict() {
    for text in ["", "PASS", "passed", " pass", "error"] {
        assert_eq!(Verdict::parse(text), None, "{text}");
    }
}
