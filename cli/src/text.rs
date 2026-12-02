//! Text helpers with no import of the file system, the process or its environment.

/// `s` with its newlines and carriage returns written as `\n` and `\r`, for an error line.
pub fn escaped(s: &str) -> String {
    s.replace('\n', "\\n").replace('\r', "\\r")
}

/// `a`, `a and b`, `a, b and c`.
pub fn join_and(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// A prompt file's text with a leading BOM dropped and CRLF read as LF, its lines, and the index of the header's
/// closing `---` line (`None` when the file has no fenced header).
pub struct Header {
    pub text: String,
    pub lines: Vec<String>,
    pub end: Option<usize>,
}

/// Splits a prompt file into its text, its lines and the index of the header's closing `---` line.
pub fn split_header(raw: &str) -> Header {
    let text = raw
        .strip_prefix('\u{FEFF}')
        .unwrap_or(raw)
        .replace("\r\n", "\n");
    let lines: Vec<String> = text.split('\n').map(str::to_string).collect();
    let fence = |l: &str| l.strip_suffix('\r').unwrap_or(l) == "---";
    let end = if lines.first().is_some_and(|l| fence(l)) {
        lines
            .iter()
            .enumerate()
            .skip(1)
            .find(|(_, l)| fence(l))
            .map(|(i, _)| i)
    } else {
        None
    };
    Header { text, lines, end }
}

/// One segment of a path such as `steps[0].with.x`: a key or a list index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Segment {
    Key(String),
    Index(usize),
}

/// The segments of a path such as `steps[0].with.x`: keys and list indexes, as far as they read.
pub fn path_segments(path: &str) -> Vec<Segment> {
    let chars: Vec<char> = path.chars().collect();
    let mut out = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        if chars[at] == '[' {
            let digits: String = chars[at + 1..]
                .iter()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            let close = at + 1 + digits.chars().count();
            if !digits.is_empty() && chars.get(close) == Some(&']') {
                match digits.parse::<usize>() {
                    Ok(n) => out.push(Segment::Index(n)),
                    Err(_) => break,
                }
                at = close + 1;
                continue;
            }
        }
        let mut start = at;
        if chars[start] == '.' {
            start += 1;
        }
        let key: String = chars[start..]
            .iter()
            .take_while(|c| !matches!(c, '.' | '[' | ']'))
            .collect();
        if key.is_empty() {
            break;
        }
        at = start + key.chars().count();
        out.push(Segment::Key(key));
    }
    out
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, reason = "tests build fixtures on disk")]
mod tests {
    use super::*;

    #[test]
    fn path_segments_reads_keys_and_indexes() {
        assert_eq!(
            path_segments("steps[0].with.x"),
            vec![
                Segment::Key("steps".into()),
                Segment::Index(0),
                Segment::Key("with".into()),
                Segment::Key("x".into())
            ]
        );
        assert_eq!(
            path_segments("tasks[1]"),
            vec![Segment::Key("tasks".into()), Segment::Index(1)]
        );
    }
}
