//! Reading C++ text without a parser: a masked copy with comments and literals blanked, and the
//! bracket and word searches that run on it. Offsets in the mask are offsets in the text.

/// `text` with every comment, and the inside of every string and character literal, replaced by
/// spaces. Newlines stay, so lines and offsets agree with `text`.
pub(super) fn mask(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = bytes.to_vec();
    let mut at = 0;
    while at < bytes.len() {
        let rest = &bytes[at..];
        if rest.starts_with(b"//") {
            let end = rest
                .iter()
                .position(|&byte| byte == b'\n')
                .map_or(bytes.len(), |n| at + n);
            blank(&mut out, bytes, at, end);
            at = end;
        } else if rest.starts_with(b"/*") {
            let end = text[at + 2..]
                .find("*/")
                .map_or(bytes.len(), |n| at + 2 + n + 2);
            blank(&mut out, bytes, at, end);
            at = end;
        } else if rest[0] == b'"' || rest[0] == b'\'' {
            let quote = rest[0];
            let mut close = at + 1;
            while close < bytes.len() && bytes[close] != quote && bytes[close] != b'\n' {
                close += if bytes[close] == b'\\' { 2 } else { 1 };
            }
            let close = close.min(bytes.len());
            // A literal keeps its quotes; only the inside is blanked.
            blank(&mut out, bytes, at + 1, close);
            at = close + 1;
        } else {
            at += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Spaces over `from..to`, keeping newlines.
fn blank(out: &mut [u8], bytes: &[u8], from: usize, to: usize) {
    for index in from..to.min(bytes.len()) {
        if bytes[index] != b'\n' {
            out[index] = b' ';
        }
    }
}

pub(super) const fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// The offset of the bracket closing the one at `open`, counting every kind of bracket.
pub(super) fn matching(masked: &str, open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (index, byte) in masked.bytes().enumerate().skip(open) {
        match byte {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
    }
    None
}

/// `from..to` of `masked` cut at its top-level `separator`s, each piece trimmed, as ranges.
/// A range of blanks yields no piece, so `()` has no arguments.
pub(super) fn split(masked: &str, from: usize, to: usize, separator: u8) -> Vec<(usize, usize)> {
    let mut pieces = Vec::new();
    let mut depth = 0usize;
    let mut start = from;
    let bytes = masked.as_bytes();
    for index in from..=to {
        let byte = bytes
            .get(index)
            .filter(|_| index < to)
            .copied()
            .unwrap_or(separator);
        match byte {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if byte == separator && depth == 0 {
            pieces.push(trim(masked, start, index));
            start = index + 1;
        }
    }
    if pieces.len() == 1 && pieces[0].0 == pieces[0].1 {
        pieces.clear();
    }
    pieces
}

/// `from..to` without the blanks at either end.
pub(super) fn trim(masked: &str, from: usize, to: usize) -> (usize, usize) {
    let bytes = masked.as_bytes();
    let (mut from, mut to) = (from, to);
    while from < to && bytes[from].is_ascii_whitespace() {
        from += 1;
    }
    while to > from && bytes[to - 1].is_ascii_whitespace() {
        to -= 1;
    }
    (from, to)
}

/// The offsets where `word` stands as a whole word.
pub(super) fn words(masked: &str, word: &str) -> Vec<usize> {
    let bytes = masked.as_bytes();
    masked
        .match_indices(word)
        .map(|(at, _)| at)
        .filter(|&at| {
            let after = at + word.len();
            (at == 0 || !is_word(bytes[at - 1])) && (after >= bytes.len() || !is_word(bytes[after]))
        })
        .collect()
}

/// The first offset at or after `from` that is not a blank.
pub(super) fn skip_blanks(masked: &str, from: usize) -> usize {
    let bytes = masked.as_bytes();
    let mut at = from;
    while at < bytes.len() && bytes[at].is_ascii_whitespace() {
        at += 1;
    }
    at
}

/// The last non-blank offset before `before`, when there is one.
pub(super) fn last_before(masked: &str, before: usize) -> Option<usize> {
    masked.as_bytes()[..before]
        .iter()
        .rposition(|byte| !byte.is_ascii_whitespace())
}

/// The 1-based line of `offset`.
pub(super) fn line_of(text: &str, offset: usize) -> usize {
    text[..offset].matches('\n').count() + 1
}

/// The offset of the bracket opening the one that closes at `close`.
pub(super) fn open_before(masked: &str, close: usize) -> Option<usize> {
    let mut depth = 0usize;
    for index in (0..=close).rev() {
        match masked.as_bytes()[index] {
            b')' | b']' | b'}' => depth += 1,
            b'(' | b'[' | b'{' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
    }
    None
}

/// `text` with every run of blanks replaced by one space, for one-line reports.
pub(super) fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The word that ends at `end`, as an offset range, when one does.
pub(super) fn word_before(masked: &str, end: usize) -> Option<(usize, usize)> {
    let bytes = masked.as_bytes();
    let mut start = end;
    while start > 0 && is_word(bytes[start - 1]) {
        start -= 1;
    }
    (start < end).then_some((start, end))
}
