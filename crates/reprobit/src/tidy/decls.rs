//! Mangled `extern "C"` declarations, and the uses of the names they declare.

use super::lex::{last_before, line_of, matching, skip_blanks, split, trim, word_before, words};
use crate::demangle::{self, Reading};

/// One `extern "C" <type> name(<params>);` or `extern "C" <type> name;` of a `CodeWarrior`-mangled name.
#[derive(Debug, Clone)]
pub(super) struct Decl {
    pub(super) symbol: String,
    pub(super) file: String,
    pub(super) line: usize,
    /// The statement, from `extern` through its `;`.
    pub(super) span: (usize, usize),
    pub(super) ret: String,
    pub(super) params: Vec<String>,
    pub(super) data: bool,
    pub(super) reading: Reading,
}

/// The declarations in `text`, whose masked copy is `masked`. `extern "C" { … }` blocks are
/// not read.
pub(super) fn declarations(file: &str, text: &str, masked: &str) -> Vec<Decl> {
    let mut found = Vec::new();
    for start in words(masked, "extern") {
        let quote = skip_blanks(masked, start + "extern".len());
        if !text.as_bytes()[quote..].starts_with(b"\"C\"") {
            continue;
        }
        let body = skip_blanks(masked, quote + 3);
        let Some(end) = statement_end(masked, body) else {
            continue;
        };
        if let Some(decl) = declaration(file, text, masked, start, body, end) {
            found.push(decl);
        }
    }
    found
}

/// The `;` that ends the statement at `from`, or `None` when a `{` comes first.
fn statement_end(masked: &str, from: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (index, byte) in masked.bytes().enumerate().skip(from) {
        match byte {
            b'(' | b'[' => depth += 1,
            b')' | b']' => depth = depth.saturating_sub(1),
            b'{' => return None,
            b';' if depth == 0 => return Some(index),
            _ => {}
        }
    }
    None
}

fn declaration(
    file: &str,
    text: &str,
    masked: &str,
    start: usize,
    body: usize,
    end: usize,
) -> Option<Decl> {
    let open = masked[body..end].find('(').map(|at| body + at);
    let name_end = match open {
        Some(open) => last_before(masked, open)? + 1,
        None => last_before(masked, end)? + 1,
    };
    let (name_start, name_end) = word_before(masked, name_end)?;
    let symbol = &text[name_start..name_end];
    let reading = demangle::demangle(symbol);
    if reading.scheme != Some("codewarrior") || !symbol.contains("__") {
        return None;
    }
    let params = match open {
        Some(open) => {
            let close = matching(masked, open)?;
            let list: Vec<String> = split(masked, open + 1, close, b',')
                .into_iter()
                .map(|(from, to)| text[from..to].to_owned())
                .collect();
            if list == ["void"] { Vec::new() } else { list }
        }
        None => Vec::new(),
    };
    let (from, to) = trim(masked, body, name_start);
    Some(Decl {
        symbol: symbol.to_owned(),
        file: file.to_owned(),
        line: line_of(text, start),
        span: (start, end + 1),
        ret: text[from..to].to_owned(),
        params,
        data: open.is_none(),
        reading,
    })
}

/// One occurrence of a declared name outside its declarations.
#[derive(Debug, Clone, Copy)]
pub(super) struct Use {
    pub(super) at: usize,
    /// The `(` and `)` of a call.
    pub(super) call: Option<(usize, usize)>,
}

/// The uses of `symbol` in `masked`, leaving out `spans` (its declarations) and names that
/// follow `.`, `->` or `::`, which are members of something else.
pub(super) fn uses(masked: &str, symbol: &str, spans: &[(usize, usize)]) -> Vec<Use> {
    let bytes = masked.as_bytes();
    words(masked, symbol)
        .into_iter()
        .filter(|&at| !spans.iter().any(|&(from, to)| at >= from && at < to))
        .filter(|&at| match last_before(masked, at) {
            Some(before) => {
                let arrow = bytes[before] == b'>' && before > 0 && bytes[before - 1] == b'-';
                !(arrow || bytes[before] == b'.' || bytes[before] == b':')
            }
            None => true,
        })
        .map(|at| {
            let next = skip_blanks(masked, at + symbol.len());
            let call = (bytes.get(next) == Some(&b'('))
                .then(|| matching(masked, next).map(|close| (next, close)))
                .flatten();
            Use { at, call }
        })
        .collect()
}
