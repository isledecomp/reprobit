//! Reading mangled `extern "C"` declarations in a project's C++ and rewriting their calls into
//! the C++ they stand for. This module only reads and edits text; the command builds the
//! project to decide which edits stay.

mod class;
mod decls;
mod lex;
mod plan;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;

use serde::Serialize;

use self::class::Lookup;
use self::decls::{Decl, declarations};
use self::lex::{collapse, line_of, mask};
pub(crate) use self::plan::{Edit, plan, removal};

/// Source files by project-relative path.
pub(crate) type Texts = BTreeMap<String, String>;

/// Byte sizes by type name, from the project's `[tidy.sizes]`.
pub(crate) type Sizes = BTreeMap<String, usize>;

/// What a mangled declaration stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Kind {
    Constructor,
    Destructor,
    Method,
    StaticMethod,
    StaticData,
    NewArray,
    New,
    Other,
}

/// One declared symbol: its first declaration, what it is, and why it cannot be rewritten.
#[derive(Debug, Clone)]
pub(crate) struct Info {
    decl: Decl,
    pub(crate) kind: Kind,
    pub(crate) skip: Option<String>,
}

impl Info {
    pub(crate) fn symbol(&self) -> &str {
        &self.decl.symbol
    }

    pub(crate) fn file(&self) -> &str {
        &self.decl.file
    }

    pub(crate) fn line(&self) -> usize {
        self.decl.line
    }

    pub(crate) fn class(&self) -> Option<&str> {
        self.decl.reading.class.as_deref()
    }

    pub(crate) fn reading(&self) -> &crate::demangle::Reading {
        &self.decl.reading
    }
}

/// One call of a declared symbol.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct Call {
    pub(crate) file: String,
    pub(crate) line: usize,
    pub(crate) text: String,
}

/// Where the project declares a class.
#[derive(Debug, Clone, Default, Serialize)]
pub(crate) struct Declared {
    pub(crate) found: bool,
    pub(crate) defined: bool,
    pub(crate) file: Option<String>,
}

/// The mangled symbols the project declares, each by its first declaration, in name order.
pub(crate) fn survey(texts: &Texts) -> BTreeMap<String, Info> {
    let mut infos = BTreeMap::new();
    for (file, text) in texts {
        let masked = mask(text);
        for decl in declarations(file, text, &masked) {
            infos.entry(decl.symbol.clone()).or_insert_with(|| {
                let (kind, skip) = classify(&decl);
                Info { decl, kind, skip }
            });
        }
    }
    infos
}

/// The kind of `decl`, and the reason it stays as it is when the form is one tidy does not
/// rewrite.
fn classify(decl: &Decl) -> (Kind, Option<String>) {
    let reading = &decl.reading;
    let symbol = decl.symbol.as_str();
    let arity = decl.params.len();
    let named = |kind| (kind, None);
    let skip = |kind, why: &str| (kind, Some(why.to_owned()));
    if symbol.starts_with("__nwa__") {
        return named(Kind::NewArray);
    }
    if symbol.starts_with("__nw__") {
        return named(Kind::New);
    }
    if symbol.starts_with("__dl__") || symbol.starts_with("__dla__") {
        return skip(Kind::Other, "a delete form is not rewritten");
    }
    let Some(class) = reading.class.as_deref() else {
        return skip(Kind::Other, "not a class member");
    };
    if class.contains("::") || class.contains('<') {
        return skip(Kind::Other, "nested and template classes are not rewritten");
    }
    if reading
        .method
        .as_deref()
        .is_some_and(|method| method.starts_with("operator"))
    {
        return skip(Kind::Other, "operators are not rewritten");
    }
    if decl.data {
        return named(Kind::StaticData);
    }
    let mangled = reading.params.as_ref().map_or(0, Vec::len);
    if symbol.starts_with("__ct__") {
        return if arity == mangled + 1 {
            named(Kind::Constructor)
        } else {
            skip(
                Kind::Constructor,
                "the declaration does not take this plus the mangled parameters",
            )
        };
    }
    if symbol.starts_with("__dt__") {
        return if arity == 2 {
            named(Kind::Destructor)
        } else {
            skip(Kind::Destructor, "a destructor takes this and a flag")
        };
    }
    if arity == mangled + 1 {
        named(Kind::Method)
    } else if arity == mangled {
        named(Kind::StaticMethod)
    } else {
        skip(
            Kind::Other,
            "the declaration's parameters do not fit the mangled ones",
        )
    }
}

/// Every call of `symbol` in `texts`, and how many other uses it has.
pub(crate) fn calls(texts: &Texts, symbol: &str) -> (Vec<Call>, usize) {
    let mut found = Vec::new();
    let mut others = 0;
    for (file, text) in texts {
        let masked = mask(text);
        for item in plan::uses_of(file, text, &masked, symbol) {
            match item.call {
                Some((_, close)) => found.push(Call {
                    file: file.clone(),
                    line: line_of(text, item.at),
                    text: collapse(&text[item.at..=close]),
                }),
                None => others += 1,
            }
        }
    }
    (found, others)
}

/// How many uses of `symbol` the file `file` has.
pub(crate) fn use_count(texts: &Texts, file: &str, symbol: &str) -> usize {
    let text = &texts[file];
    plan::uses_of(file, text, &mask(text), symbol).len()
}

/// Whether, and where, the project declares `class`.
pub(crate) fn declared(texts: &Texts, class: &str) -> Declared {
    let masks: Vec<(&str, String)> = texts
        .iter()
        .map(|(file, text)| (file.as_str(), mask(text)))
        .collect();
    let views: Vec<(&str, &str)> = masks
        .iter()
        .map(|(file, text)| (*file, text.as_str()))
        .collect();
    match class::find(&views, class) {
        Lookup::Defined(found) => Declared {
            found: true,
            defined: true,
            file: Some(found.file),
        },
        Lookup::Forward => Declared {
            found: true,
            ..Declared::default()
        },
        Lookup::Absent => Declared::default(),
    }
}

/// The order tidy rewrites kinds in: a constructor first, since it consumes a `__nw__` call.
pub(crate) const fn rank(kind: Kind) -> u8 {
    match kind {
        Kind::Constructor => 0,
        Kind::Destructor => 1,
        Kind::Method => 2,
        Kind::StaticMethod => 3,
        Kind::StaticData => 4,
        Kind::NewArray => 5,
        Kind::New => 6,
        Kind::Other => 7,
    }
}
