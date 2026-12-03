//! Moving and removing the items of a block list as lines of text, so every comment and blank line around them keeps
//! its place: what `change.yaml`'s task edits and a workflow's step edits share.

use yaml_edit::{Sequence, YamlFile};

/// The byte ranges of the comments of a parsed text.
pub(crate) fn comment_ranges(file: &YamlFile) -> Vec<(usize, usize)> {
    file.comments()
        .map(|c| {
            let r = c.text_range();
            (u32::from(r.start()) as usize, u32::from(r.end()) as usize)
        })
        .collect()
}

/// The byte offset of the start of the line holding `at`.
pub(crate) fn line_start(text: &str, at: usize) -> usize {
    text[..at].rfind('\n').map_or(0, |i| i + 1)
}

/// The byte offset after the line break ending the line holding `at`, or the text's end.
pub(crate) fn line_end(text: &str, at: usize) -> usize {
    text[at..].find('\n').map_or(text.len(), |i| at + i + 1)
}

/// The offset of a list item's `-`: the last `-` before the node's start `at` that is outside a comment, white space,
/// line breaks and comments skipped; `None` when another character comes first.
pub(crate) fn dash_before(text: &str, at: usize, comments: &[(usize, usize)]) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut i = at;
    loop {
        while i > 0 && bytes[i - 1].is_ascii_whitespace() {
            i -= 1;
        }
        if i == 0 {
            return None;
        }
        let c = i - 1;
        if bytes[c] == b'-' && !comments.iter().any(|&(s, e)| s <= c && c < e) {
            return Some(c);
        }
        match comments.iter().find(|&&(s, e)| s <= c && c < e) {
            Some(&(s, _)) => i = s,
            None => return None,
        }
    }
}

/// The byte spans of the items of a block sequence: from the full-line comments directly above an item's `-` line
/// (item 0 starts at its `-` line) to the end of its last line.
pub(crate) fn block_spans(
    text: &str,
    seq: &Sequence,
    comments: &[(usize, usize)],
) -> Option<Vec<(usize, usize)>> {
    let full_comment = |start: usize, end: usize| -> bool {
        let line = &text[start..end];
        let lead = line.len() - line.trim_start_matches([' ', '\t']).len();
        comments.iter().any(|&(s, _)| s == start + lead)
    };
    let blank_line = |start: usize, end: usize| text[start..end].trim().is_empty();
    let mut spans = Vec::new();
    for i in 0..seq.len() {
        let range = seq.get(i)?.byte_range();
        let (node_start, node_end) = (range.start as usize, range.end as usize);
        let dash = dash_before(text, node_start, comments).unwrap_or(node_start);
        let mut start = line_start(text, dash);
        if i > 0 {
            while start > 0 {
                let prev = line_start(text, start - 1);
                if !full_comment(prev, start) {
                    break;
                }
                start = prev;
            }
        }
        let mut last = line_start(text, node_end.saturating_sub(1).max(dash));
        while last > dash {
            let end = line_end(text, last);
            if !(blank_line(last, end) || full_comment(last, end)) {
                break;
            }
            last = line_start(text, last - 1);
        }
        spans.push((start, line_end(text, last.max(line_start(text, dash)))));
    }
    Some(spans)
}

/// `text` with `[s, e)` cut and put at `at` (an offset outside the cut), ending it with `lb` when it has no line
/// break, and breaking the line before it when `at` follows a line without one.
pub(crate) fn spliced(text: &str, (s, e): (usize, usize), at: usize, lb: &str) -> String {
    let mut chunk = text[s..e].to_string();
    if !chunk.ends_with('\n') {
        chunk.push_str(lb);
    }
    let lead = if at > 0 && !text[..at].ends_with('\n') && at >= e {
        lb
    } else {
        ""
    };
    if at <= s {
        format!("{}{chunk}{}{}", &text[..at], &text[at..s], &text[e..])
    } else {
        format!("{}{}{lead}{chunk}{}", &text[..s], &text[e..at], &text[at..])
    }
}

/// `text` with item `from` of the block sequence `seq` moved to position `to` (among the other items), as lines.
pub(crate) fn moved(
    text: &str,
    seq: &Sequence,
    comments: &[(usize, usize)],
    from: usize,
    to: usize,
    lb: &str,
) -> Option<String> {
    let spans = block_spans(text, seq, comments)?;
    let rest: Vec<usize> = (0..spans.len()).filter(|&i| i != from).collect();
    let at = if to < rest.len() {
        spans[rest[to]].0
    } else {
        spans[*rest.last()?].1
    };
    Some(spliced(text, spans[from], at, lb))
}

/// `text` with item `index` of the block sequence `seq` removed, as lines.
pub(crate) fn removed(
    text: &str,
    seq: &Sequence,
    comments: &[(usize, usize)],
    index: usize,
) -> Option<String> {
    let spans = block_spans(text, seq, comments)?;
    let (s, e) = *spans.get(index)?;
    Some(format!("{}{}", &text[..s], &text[e..]))
}
