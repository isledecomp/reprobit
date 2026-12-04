//! Finding a class in the project's text, and the members its body declares.

use super::lex::{is_word, last_before, matching, skip_blanks, word_before, words};

/// A class with a body.
#[derive(Debug, Clone)]
pub(super) struct Class {
    pub(super) file: String,
    /// The `{` and `}` of the body.
    pub(super) open: usize,
    pub(super) close: usize,
    pub(super) based: bool,
}

#[derive(Debug, Clone)]
pub(super) enum Lookup {
    Defined(Class),
    Forward,
    Absent,
}

/// `name` as the project declares it, from `(path, masked text)` pairs: a definition wins over
/// a forward declaration.
pub(super) fn find(files: &[(&str, &str)], name: &str) -> Lookup {
    let mut forward = false;
    for &(path, masked) in files {
        for at in words(masked, name) {
            match introduced(path, masked, at, name) {
                Some(Lookup::Defined(class)) => return Lookup::Defined(class),
                Some(_) => forward = true,
                None => {}
            }
        }
    }
    if forward {
        Lookup::Forward
    } else {
        Lookup::Absent
    }
}

/// What the occurrence of `name` at `at` does, when it follows `class` or `struct`.
fn introduced(path: &str, masked: &str, at: usize, name: &str) -> Option<Lookup> {
    let keyword = word_before(masked, last_before(masked, at)? + 1)?;
    if !matches!(&masked[keyword.0..keyword.1], "class" | "struct") {
        return None;
    }
    if let Some(before) = last_before(masked, keyword.0)
        && let Some(word) = word_before(masked, before + 1)
        && &masked[word.0..word.1] == "enum"
    {
        return None;
    }
    let bytes = masked.as_bytes();
    let after = skip_blanks(masked, at + name.len());
    let (open, based) = match bytes.get(after)? {
        b';' => return Some(Lookup::Forward),
        b'{' => (after, false),
        b':' if bytes.get(after + 1) != Some(&b':') => {
            let rest = &masked[after..];
            let stop = rest.find(['{', ';'])?;
            if bytes[after + stop] != b'{' {
                return None;
            }
            (after + stop, true)
        }
        _ => return None,
    };
    Some(Lookup::Defined(Class {
        file: path.to_owned(),
        open,
        close: matching(masked, open)?,
        based,
    }))
}

/// Whether `class`'s body declares `member`, and when it does, whether as `virtual`. A
/// destructor is `member` with `tilde`.
pub(super) fn declares(masked: &str, class: &Class, member: &str, tilde: bool) -> Option<bool> {
    let bytes = masked.as_bytes();
    let body = &masked[..class.close];
    for at in words(body, member)
        .into_iter()
        .filter(|&at| at > class.open)
    {
        let next = skip_blanks(masked, at + member.len());
        let marked = last_before(masked, at).is_some_and(|before| bytes[before] == b'~');
        let nested =
            masked[class.open + 1..at]
                .bytes()
                .fold((0i32, 0i32), |(braces, parens), byte| match byte {
                    b'{' => (braces + 1, parens),
                    b'}' => (braces - 1, parens),
                    b'(' => (braces, parens + 1),
                    b')' => (braces, parens - 1),
                    _ => (braces, parens),
                });
        if bytes.get(next) != Some(&b'(') || marked != tilde || nested != (0, 0) {
            continue;
        }
        let start = masked[class.open + 1..at]
            .rfind([';', '{', '}'])
            .map_or(class.open + 1, |found| class.open + 1 + found);
        return Some(!words(&masked[start..at], "virtual").is_empty());
    }
    None
}

/// Whether some `virtual` declaration in `files` names `member`.
pub(super) fn virtual_anywhere(files: &[(&str, &str)], member: &str) -> bool {
    files.iter().any(|&(_, masked)| {
        words(masked, "virtual").into_iter().any(|at| {
            let stop = masked[at..]
                .find([';', '{'])
                .map_or(masked.len(), |n| at + n);
            let bytes = masked.as_bytes();
            words(&masked[at..stop], member).into_iter().any(|word| {
                let end = at + word + member.len();
                bytes.get(skip_blanks(masked, end)) == Some(&b'(')
            })
        })
    })
}

/// Whether `name` is declared as a pointer to `class` anywhere in `files`: `Class *name`.
pub(super) fn typed_pointer(files: &[(&str, &str)], class: &str, name: &str) -> bool {
    files.iter().any(|&(_, masked)| {
        words(masked, class).into_iter().any(|at| {
            let star = skip_blanks(masked, at + class.len());
            if masked.as_bytes().get(star) != Some(&b'*') {
                return false;
            }
            let start = skip_blanks(masked, star + 1);
            masked[start..].starts_with(name)
                && !masked
                    .as_bytes()
                    .get(start + name.len())
                    .is_some_and(|&byte| is_word(byte))
        })
    })
}
