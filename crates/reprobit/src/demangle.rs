//! Reads a linker symbol's class, method, parameter types and flags.
//!
//! The schemes are tried in a fixed order: `CodeWarrior`, MSVC, Itanium. A scheme claims only
//! the symbols that begin the way it writes them, because a `__` inside an Itanium or MSVC name
//! would otherwise read as a `CodeWarrior` split. A flag stays `None` where the scheme does not
//! encode it: `CodeWarrior` marks no virtuals, and Itanium's text carries neither virtual nor
//! static.

use msvc_demangler::{
    DemangleFlags, Name, NameSequence, Params, ParseResult, Symbol, Type, VarStorageKind,
};
use reprobit_cwdemangle::DemangleOptions;
use serde::Serialize;

/// One symbol, read. Every field but `symbol` and `mangled` is `None` for a name that no
/// scheme reads, and a flag the scheme leaves out is `None` rather than false.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub(crate) struct Reading {
    pub(crate) symbol: String,
    pub(crate) mangled: bool,
    pub(crate) scheme: Option<&'static str>,
    pub(crate) demangled: Option<String>,
    pub(crate) class: Option<String>,
    pub(crate) method: Option<String>,
    pub(crate) params: Option<Vec<String>>,
    #[serde(rename = "const")]
    pub(crate) is_const: Option<bool>,
    #[serde(rename = "static")]
    pub(crate) is_static: Option<bool>,
    #[serde(rename = "virtual")]
    pub(crate) is_virtual: Option<bool>,
}

/// What a scheme read; `Reading` adds the symbol and the scheme's name.
#[derive(Debug, Default)]
struct Parts {
    demangled: String,
    class: Option<String>,
    method: String,
    params: Option<Vec<String>>,
    is_const: Option<bool>,
    is_static: Option<bool>,
    is_virtual: Option<bool>,
}

type Reader = fn(&str) -> Option<Parts>;

/// Reads `symbol` with the first scheme that takes it, or reports it as not mangled.
pub(crate) fn demangle(symbol: &str) -> Reading {
    let schemes: [(&'static str, Reader); 3] = [
        ("codewarrior", codewarrior),
        ("msvc", msvc),
        ("itanium", itanium),
    ];
    for (scheme, read) in schemes {
        if let Some(parts) = read(symbol) {
            return Reading {
                symbol: symbol.to_owned(),
                mangled: true,
                scheme: Some(scheme),
                demangled: Some(parts.demangled),
                class: parts.class,
                method: Some(parts.method),
                params: parts.params,
                is_const: parts.is_const,
                is_static: parts.is_static,
                is_virtual: parts.is_virtual,
            };
        }
    }
    Reading {
        symbol: symbol.to_owned(),
        ..Reading::default()
    }
}

/// The demangled name of `symbol`, when a scheme reads it and the text differs from the symbol.
pub(crate) fn readable(symbol: &str) -> Option<String> {
    demangle(symbol).demangled.filter(|name| name != symbol)
}

/// A function that takes only `void` takes nothing.
fn without_void(mut params: Vec<String>) -> Vec<String> {
    if params == ["void"] {
        params.clear();
    }
    params
}

fn codewarrior(symbol: &str) -> Option<Parts> {
    if symbol.starts_with('?') || symbol.starts_with("_Z") {
        return None;
    }
    let options = DemangleOptions {
        omit_empty_parameters: false,
        mw_extensions: false,
    };
    let read = reprobit_cwdemangle::demangle_parts(symbol, &options)?;
    let member_function = read.class.is_some() && read.params.is_some();
    // Without parameters, a name that a class qualifies and the programmer wrote is a static
    // data member; a vtable is the compiler's.
    let static_member = read.class.is_some() && read.params.is_none() && !read.is_special;
    Some(Parts {
        demangled: read.full,
        class: read.class,
        method: read.name,
        params: read.params.map(without_void),
        is_const: member_function.then_some(read.is_const),
        is_static: static_member.then_some(true),
        is_virtual: None,
    })
}

/// A name, and the names it sits inside, written out as `a::b::name`.
fn msvc_path(name: Name<'_>, scope: Vec<Name<'_>>) -> String {
    let path = ParseResult {
        symbol: Symbol {
            name,
            scope: NameSequence { names: scope },
        },
        symbol_type: Type::None,
    };
    msvc_demangler::serialize(&path, DemangleFlags::NAME_ONLY)
}

fn msvc_params(params: &Params<'_>) -> Vec<String> {
    let types = params
        .types
        .iter()
        .map(|ty| {
            let alone = ParseResult {
                symbol: Symbol {
                    name: Name::NonTemplate(b""),
                    scope: NameSequence { names: Vec::new() },
                },
                symbol_type: ty.clone(),
            };
            msvc_demangler::serialize(&alone, DemangleFlags::llvm())
                .trim()
                .to_owned()
        })
        .collect();
    without_void(types)
}

fn msvc(symbol: &str) -> Option<Parts> {
    if !symbol.starts_with('?') {
        return None;
    }
    let read = msvc_demangler::parse(symbol).ok()?;
    let demangled = msvc_demangler::serialize(&read, DemangleFlags::llvm());
    let mut scope = read.symbol.scope.names.clone();
    let class = (!scope.is_empty()).then(|| {
        let innermost = scope.remove(0);
        msvc_path(innermost, scope)
    });
    let method = msvc_path(read.symbol.name.clone(), Vec::new());
    let mut parts = Parts {
        demangled,
        class,
        method,
        ..Parts::default()
    };
    match &read.symbol_type {
        Type::MemberFunction(class, _, params, this, _) => {
            parts.params = Some(msvc_params(params));
            parts.is_const = Some(this.contains(msvc_demangler::StorageClass::CONST));
            parts.is_static = Some(class.contains(msvc_demangler::FuncClass::STATIC));
            parts.is_virtual = Some(class.contains(msvc_demangler::FuncClass::VIRTUAL));
        }
        Type::NonMemberFunction(_, params, _, _) => parts.params = Some(msvc_params(params)),
        Type::Var(
            _,
            VarStorageKind::PrivateStatic
            | VarStorageKind::ProtectedStatic
            | VarStorageKind::PublicStatic,
            _,
        ) => parts.is_static = Some(true),
        _ => {}
    }
    Some(parts)
}

fn itanium(symbol: &str) -> Option<Parts> {
    if !symbol.starts_with("_Z") {
        return None;
    }
    let read = cpp_demangle::Symbol::new(symbol).ok()?;
    let demangled = read.demangle().ok()?;
    let bare = read
        .demangle_with_options(
            &cpp_demangle::DemangleOptions::new()
                .no_params()
                .no_return_type(),
        )
        .ok()?;
    let (list, qualifiers) = split_params(&demangled).unzip();
    let params = list.map(split_arguments);
    let (class, method) = split_class(bare.trim_end_matches(" const"));
    let is_const = class
        .is_some()
        .then(|| params.is_some().then(|| qualifiers == Some("const")))
        .flatten();
    Some(Parts {
        demangled,
        class,
        method,
        params: params.map(without_void),
        is_const,
        is_static: None,
        is_virtual: None,
    })
}

/// The text inside a name's last parameter list, and what follows it (`const`, or nothing);
/// `None` when the name has no parameter list.
fn split_params(name: &str) -> Option<(&str, &str)> {
    let end = name.rfind(')')?;
    let mut depth = 0_usize;
    for (at, byte) in name[..=end].bytes().enumerate().rev() {
        match byte {
            b')' => depth += 1,
            b'(' => {
                depth -= 1;
                if depth == 0 {
                    return Some((&name[at + 1..end], name[end + 1..].trim()));
                }
            }
            _ => {}
        }
    }
    None
}

/// Splits a parameter list at the commas that are not inside `<>`, `()` or `[]`.
fn split_arguments(list: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut depth = 0_usize;
    let mut start = 0;
    for (at, byte) in list.bytes().enumerate() {
        match byte {
            b'<' | b'(' | b'[' => depth += 1,
            b'>' | b')' | b']' => depth = depth.saturating_sub(1),
            b',' if depth == 0 => {
                parts.push(list[start..at].trim().to_owned());
                start = at + 1;
            }
            _ => {}
        }
    }
    let last = list[start..].trim();
    if !last.is_empty() {
        parts.push(last.to_owned());
    }
    parts
}

/// Splits `a::b::name` at its last `::` outside `<>` and `()`.
fn split_class(path: &str) -> (Option<String>, String) {
    let mut depth = 0_usize;
    let mut split = None;
    for (at, byte) in path.bytes().enumerate() {
        match byte {
            b'<' | b'(' => depth += 1,
            b'>' | b')' => depth = depth.saturating_sub(1),
            b':' if depth == 0 && path[..at].ends_with(':') => split = Some(at - 1),
            _ => {}
        }
    }
    match split {
        Some(at) => (Some(path[..at].to_owned()), path[at + 2..].to_owned()),
        None => (None, path.to_owned()),
    }
}

#[cfg(test)]
mod tests;
