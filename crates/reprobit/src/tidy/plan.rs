//! One rewrite of one use of a mangled symbol, as new text for the files it touches.

use std::collections::BTreeMap;

use super::class::{self, Lookup};
use super::decls::{Use, declarations, uses};
use super::lex::{
    collapse, is_word, last_before, line_of, mask, matching, open_before, skip_blanks, split,
    word_before,
};
use super::{Info, Kind, Sizes, Texts};

/// The new text of each file a rewrite changes, and what it replaced.
#[derive(Debug)]
pub(crate) struct Edit {
    pub(crate) file: String,
    pub(crate) line: usize,
    pub(crate) before: String,
    pub(crate) after: String,
    pub(crate) texts: Texts,
    /// Symbols whose calls the rewrite absorbed, so their declarations may now be unused.
    pub(crate) consumed: Vec<String>,
}

/// The uses of `symbol` in one file.
pub(super) fn uses_of(file: &str, text: &str, masked: &str, symbol: &str) -> Vec<Use> {
    let spans: Vec<(usize, usize)> = declarations(file, text, masked)
        .iter()
        .filter(|decl| decl.symbol == symbol)
        .map(|decl| decl.span)
        .collect();
    uses(masked, symbol, &spans)
}

/// A member to add to a class body.
struct Member {
    class: String,
    file: String,
    text: String,
}

/// The text range to replace, what replaces it, and what follows from it.
struct Rewrite {
    start: usize,
    end: usize,
    after: String,
    consumed: Vec<String>,
    member: Option<Member>,
}

/// Everything one rewrite reads.
struct Cx<'a> {
    masked: &'a str,
    views: &'a [(&'a str, &'a str)],
    infos: &'a BTreeMap<String, Info>,
    info: &'a Info,
    sizes: &'a Sizes,
    at: usize,
}

/// The rewrite of the `k`-th use of `symbol` in `file`, or why it stays.
///
/// # Errors
///
/// The reason the use is left as it is.
pub(crate) fn plan(
    texts: &Texts,
    infos: &BTreeMap<String, Info>,
    sizes: &Sizes,
    symbol: &str,
    file: &str,
    k: usize,
) -> Result<Edit, String> {
    let info = infos
        .get(symbol)
        .ok_or_else(|| format!("{symbol} is not declared"))?;
    if let Some(why) = &info.skip {
        return Err(why.clone());
    }
    let text = &texts[file];
    let masked = mask(text);
    let item = uses_of(file, text, &masked, symbol)
        .get(k)
        .copied()
        .ok_or_else(|| "the use is gone".to_owned())?;
    let masks: Vec<(&str, String)> = texts
        .iter()
        .map(|(path, body)| (path.as_str(), mask(body)))
        .collect();
    let views: Vec<(&str, &str)> = masks
        .iter()
        .map(|(path, body)| (*path, body.as_str()))
        .collect();
    let cx = Cx {
        masked: &masked,
        views: &views,
        infos,
        info,
        sizes,
        at: item.at,
    };
    let rewrite = if info.kind == Kind::StaticData {
        static_data(&cx)?
    } else {
        let (open, close) = item
            .call
            .ok_or_else(|| "the name is used without a call".to_owned())?;
        let args: Vec<&str> = split(&masked, open + 1, close, b',')
            .into_iter()
            .map(|(from, to)| &text[from..to])
            .collect();
        match info.kind {
            Kind::Method => method(&cx, close, &args)?,
            Kind::StaticMethod => static_method(&cx, close, &args)?,
            Kind::Constructor => constructor(&cx, close, &args)?,
            Kind::Destructor => destructor(&cx, close, &args)?,
            Kind::NewArray => new_array(&cx, close, &args)?,
            Kind::New => {
                return Err(
                    "a `__nw__` call no constructor call takes: the class is unknown".into(),
                );
            }
            Kind::StaticData | Kind::Other => return Err("not rewritten".into()),
        }
    };
    Ok(finish(texts, file, text, &item, &rewrite))
}

fn finish(texts: &Texts, file: &str, text: &str, item: &Use, rewrite: &Rewrite) -> Edit {
    let mut next = format!(
        "{}{}{}",
        &text[..rewrite.start],
        rewrite.after,
        &text[rewrite.end..]
    );
    let mut changed = Texts::new();
    if let Some(member) = &rewrite.member {
        let mut body = if member.file == file {
            std::mem::take(&mut next)
        } else {
            texts[&member.file].clone()
        };
        let masked = mask(&body);
        if let Lookup::Defined(class) = class::find(&[(&member.file, &masked)], &member.class) {
            let lead = if body[..class.close].ends_with('\n') {
                ""
            } else {
                "\n"
            };
            body.insert_str(
                class.close,
                &format!("{lead}public:\n    {}\n", member.text),
            );
        }
        if member.file == file {
            next = body;
        } else {
            changed.insert(member.file.clone(), body);
        }
    }
    changed.insert(file.to_owned(), next);
    Edit {
        file: file.to_owned(),
        line: line_of(text, item.at),
        before: collapse(&text[rewrite.start..rewrite.end]),
        after: collapse(&rewrite.after),
        texts: changed,
        consumed: rewrite.consumed.clone(),
    }
}

/// The class `info` belongs to, whether the call must be qualified, and the member text to add
/// when the class body lacks it.
struct Resolved {
    name: String,
    file: String,
    qualify: bool,
    declare: bool,
}

fn resolve(cx: &Cx<'_>, member: &str, tilde: bool) -> Result<Resolved, String> {
    let name = cx
        .info
        .class()
        .ok_or_else(|| "not a class member".to_owned())?
        .to_owned();
    let class = match class::find(cx.views, &name) {
        Lookup::Defined(class) => class,
        Lookup::Forward => return Err(format!("class {name} is only forward-declared")),
        Lookup::Absent => return Err(format!("no declaration of class {name} in the project")),
    };
    let body = cx
        .views
        .iter()
        .find(|(path, _)| *path == class.file)
        .map_or("", |(_, body)| *body);
    let found = class::declares(body, &class, member, tilde);
    if found.is_none()
        && class.based
        && cx.info.kind == Kind::Method
        && class::virtual_anywhere(cx.views, member)
    {
        return Err(format!(
            "{member} is virtual elsewhere; declaring it in {name} could override it"
        ));
    }
    Ok(Resolved {
        name,
        file: class.file,
        qualify: found == Some(true),
        declare: found.is_none(),
    })
}

fn member_of(resolved: &Resolved, text: String) -> Option<Member> {
    resolved.declare.then(|| Member {
        class: resolved.name.clone(),
        file: resolved.file.clone(),
        text,
    })
}

fn method_name(cx: &Cx<'_>) -> String {
    let name = cx.info.reading().method.clone().unwrap_or_default();
    name.trim_start_matches('~').to_owned()
}

fn params_after_first(cx: &Cx<'_>) -> String {
    cx.info.decl.params[1..].join(", ")
}

fn check_arity(cx: &Cx<'_>, args: &[&str]) -> Result<(), String> {
    let wanted = cx.info.decl.params.len();
    if args.len() == wanted {
        Ok(())
    } else {
        Err(format!(
            "the call passes {} arguments, the declaration has {wanted}",
            args.len()
        ))
    }
}

fn method(cx: &Cx<'_>, close: usize, args: &[&str]) -> Result<Rewrite, String> {
    check_arity(cx, args)?;
    let name = method_name(cx);
    let resolved = resolve(cx, &name, false)?;
    let constant = cx.info.reading().is_const == Some(true);
    let (ty, tail) = if constant {
        ("const ", " const")
    } else {
        ("", "")
    };
    let qualifier = if resolved.qualify {
        format!("{}::", resolved.name)
    } else {
        String::new()
    };
    let after = format!(
        "(({ty}{class}*)({first}))->{qualifier}{name}({rest})",
        class = resolved.name,
        first = args[0],
        rest = args[1..].join(", ")
    );
    let declaration = format!(
        "{} {name}({}){tail};",
        cx.info.decl.ret,
        params_after_first(cx)
    );
    Ok(Rewrite {
        start: cx.at,
        end: close + 1,
        after,
        consumed: Vec::new(),
        member: member_of(&resolved, declaration),
    })
}

fn static_method(cx: &Cx<'_>, close: usize, args: &[&str]) -> Result<Rewrite, String> {
    check_arity(cx, args)?;
    let name = method_name(cx);
    let resolved = resolve(cx, &name, false)?;
    let declaration = format!(
        "static {} {name}({});",
        cx.info.decl.ret,
        cx.info.decl.params.join(", ")
    );
    Ok(Rewrite {
        start: cx.at,
        end: close + 1,
        after: format!("{}::{name}({})", resolved.name, args.join(", ")),
        consumed: Vec::new(),
        member: member_of(&resolved, declaration),
    })
}

fn static_data(cx: &Cx<'_>) -> Result<Rewrite, String> {
    let name = method_name(cx);
    let resolved = resolve(cx, &name, false)?;
    let declaration = format!("static {} {name};", cx.info.decl.ret);
    Ok(Rewrite {
        start: cx.at,
        end: cx.at + cx.info.symbol().len(),
        after: format!("{}::{name}", resolved.name),
        consumed: Vec::new(),
        member: member_of(&resolved, declaration),
    })
}

/// The `(` and the inner text, blanks removed, of a cast that ends just before `at`.
fn cast_before(cx: &Cx<'_>, at: usize) -> Option<(usize, String)> {
    let end = last_before(cx.masked, at)?;
    if cx.masked.as_bytes()[end] != b')' {
        return None;
    }
    let open = open_before(cx.masked, end)?;
    let inner: String = cx.masked[open + 1..end]
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .collect();
    Some((open, inner))
}

fn constructor(cx: &Cx<'_>, close: usize, args: &[&str]) -> Result<Rewrite, String> {
    check_arity(cx, args)?;
    let resolved = resolve(
        cx,
        &cx.info.reading().method.clone().unwrap_or_default(),
        false,
    )?;
    let first = args[0].trim();
    let word: String = first.chars().take_while(|&ch| is_word(ch as u8)).collect();
    let inner = cx.infos.get(&word).filter(|info| info.kind == Kind::New);
    if inner.is_none() || !is_one_call(first, word.len()) {
        return Err(
            "the constructor's first argument is not a `__nw__` call: placement and stack construction are not rewritten"
                .into(),
        );
    }
    let start = match cast_before(cx, cx.at) {
        Some((open, cast)) if cast == format!("{}*", resolved.name) => open,
        _ => cx.at,
    };
    let rest = args[1..].join(", ");
    let declaration = format!("{}({});", resolved.name, params_after_first(cx));
    Ok(Rewrite {
        start,
        end: close + 1,
        after: format!("new {}({rest})", resolved.name),
        consumed: vec![word],
        member: member_of(&resolved, declaration),
    })
}

/// Whether `call`, after its leading word of `name` bytes, is one parenthesised argument list
/// and nothing more.
fn is_one_call(call: &str, name: usize) -> bool {
    let masked = mask(call);
    let open = skip_blanks(&masked, name);
    masked.as_bytes().get(open) == Some(&b'(')
        && matching(&masked, open).is_some_and(|close| close + 1 == masked.trim_end().len())
}

fn destructor(cx: &Cx<'_>, close: usize, args: &[&str]) -> Result<Rewrite, String> {
    check_arity(cx, args)?;
    if args[1].trim() != "1" {
        return Err("the destructor's flag is not the literal 1".into());
    }
    let resolved = resolve(
        cx,
        &cx.info.reading().class.clone().unwrap_or_default(),
        true,
    )?;
    let semicolon = skip_blanks(cx.masked, close + 1);
    if cx.masked.as_bytes().get(semicolon) != Some(&b';') {
        return Err("the destructor call is used as an expression".into());
    }
    let wrapped = statement_body(cx)?;
    let target = args[0].trim();
    let plain = target.chars().all(|ch| is_word(ch as u8));
    let operand = if plain && class::typed_pointer(cx.views, &resolved.name, target) {
        target.to_owned()
    } else {
        format!("({}*)({target})", resolved.name)
    };
    let after = if wrapped {
        format!("{{ delete {operand}; }}")
    } else {
        format!("delete {operand};")
    };
    let declaration = format!("~{}();", resolved.name);
    Ok(Rewrite {
        start: cx.at,
        end: semicolon + 1,
        after,
        consumed: Vec::new(),
        member: member_of(&resolved, declaration),
    })
}

/// Whether the statement at `cx.at` is the unbraced body of `if`, `for`, `while` or `else`
/// (so it needs braces once it is a `delete`); an error when it starts no statement at all.
fn statement_body(cx: &Cx<'_>) -> Result<bool, String> {
    let before = last_before(cx.masked, cx.at)
        .ok_or_else(|| "the call does not start a statement".to_owned())?;
    let word = |end: usize| word_before(cx.masked, end).map(|(from, to)| &cx.masked[from..to]);
    match cx.masked.as_bytes()[before] {
        b';' | b'{' | b'}' => Ok(false),
        b')' => {
            let open = open_before(cx.masked, before)
                .ok_or_else(|| "the call does not start a statement".to_owned())?;
            let keyword = last_before(cx.masked, open).and_then(|end| word(end + 1));
            if matches!(keyword, Some("if" | "for" | "while")) {
                Ok(true)
            } else {
                Err("the call does not start a statement".into())
            }
        }
        _ if word(before + 1) == Some("else") => Ok(true),
        _ => Err("the call does not start a statement".into()),
    }
}

fn new_array(cx: &Cx<'_>, close: usize, args: &[&str]) -> Result<Rewrite, String> {
    check_arity(cx, args)?;
    let (open, cast) = cast_before(cx, cx.at)
        .filter(|(_, cast)| cast.ends_with('*'))
        .ok_or_else(|| "no `(T*)` cast says the element type".to_owned())?;
    let element = &cast[..cast.len() - 1];
    let size = size_of(cx.sizes, element)?;
    let pieces: Vec<&str> = {
        let argument = args[0];
        let masked = mask(argument);
        split(&masked, 0, masked.len(), b'*')
            .into_iter()
            .map(|(from, to)| &argument[from..to])
            .collect()
    };
    let number = |piece: &str| {
        let piece = piece.trim();
        piece.strip_prefix("0x").map_or_else(
            || piece.parse::<usize>().ok(),
            |hex| usize::from_str_radix(hex, 16).ok(),
        )
    };
    let count = match pieces.as_slice() {
        [count] if size == 1 => (*count).to_owned(),
        [first, second] if number(second) == Some(size) => (*first).to_owned(),
        [first, second] if number(first) == Some(size) => (*second).to_owned(),
        _ => return Err(format!("the size argument is not a count times {size}")),
    };
    Ok(Rewrite {
        start: open,
        end: close + 1,
        after: format!("new {element}[{}]", count.trim()),
        consumed: Vec::new(),
        member: None,
    })
}

/// The size of `element` in the project's `[tidy.sizes]`: `pointer` for any `T*`, else the
/// type's words without qualifiers (`unsigned` alone is `int`).
fn size_of(sizes: &Sizes, element: &str) -> Result<usize, String> {
    let key = if element.ends_with('*') {
        "pointer".to_owned()
    } else {
        let words: Vec<&str> = element
            .split(|ch: char| ch.is_whitespace())
            .filter(|word| !matches!(*word, "const" | "volatile" | "unsigned" | "signed" | ""))
            .collect();
        if words.is_empty() {
            "int".to_owned()
        } else {
            words.join(" ")
        }
    };
    sizes.get(&key).copied().ok_or_else(|| {
        format!(
            "the size of {element} is not known: `[tidy.sizes]` in reprobit.toml has no `{key}`"
        )
    })
}

/// Removes the declarations of `symbol` in `file` once nothing uses it: nothing in the file, or
/// in any file when `file` is a header.
pub(crate) fn removal(texts: &Texts, symbol: &str, file: &str, headers: &[String]) -> Option<Edit> {
    let text = &texts[file];
    let masked = mask(text);
    let spans: Vec<(usize, usize)> = declarations(file, text, &masked)
        .iter()
        .filter(|decl| decl.symbol == symbol)
        .map(|decl| decl.span)
        .collect();
    let first = *spans.first()?;
    let extension = file.rsplit('.').next().unwrap_or_default();
    let header = headers
        .iter()
        .any(|item| item.eq_ignore_ascii_case(extension));
    let used = if header {
        texts
            .iter()
            .any(|(path, body)| !uses_of(path, body, &mask(body), symbol).is_empty())
    } else {
        !uses_of(file, text, &masked, symbol).is_empty()
    };
    if used {
        return None;
    }
    let mut next = text.clone();
    for &(from, to) in spans.iter().rev() {
        let line = next[..from].rfind('\n').map_or(0, |at| at + 1);
        let alone = next[line..from].trim().is_empty() && next[to..].starts_with('\n');
        if alone {
            next.replace_range(line..=to, "");
        } else {
            next.replace_range(from..to, "");
        }
    }
    Some(Edit {
        file: file.to_owned(),
        line: line_of(text, first.0),
        before: collapse(&text[first.0..first.1]),
        after: String::new(),
        texts: Texts::from([(file.to_owned(), next)]),
        consumed: Vec::new(),
    })
}
