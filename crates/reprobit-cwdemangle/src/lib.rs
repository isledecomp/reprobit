//! A `CodeWarrior` C++ symbol demangler.
//!
//! # Usage
//! ```
//! use reprobit_cwdemangle::{DemangleOptions, demangle};
//!
//! let result = demangle("BuildLight__9CGuiLightCFv", &DemangleOptions::default());
//! assert_eq!(result, Some("CGuiLight::BuildLight() const".to_string()));
//! ```
#![no_std]
#![expect(
    clippy::too_many_lines,
    reason = "upstream cwdemangle's parser functions, kept whole so the fork diffs cleanly against 1.0.0"
)]

extern crate alloc;

use alloc::{
    format,
    str::FromStr,
    string::{String, ToString},
};

/// Options for [demangle].
#[derive(Debug)]
pub struct DemangleOptions {
    /// Replace `(void)` function parameters with `()`
    pub omit_empty_parameters: bool,
    /// Enable Metrowerks extension types (`__int128`, `__vec2x32float__`, etc.)
    ///
    /// Disabled by default since they conflict with template argument literals
    /// and can't always be demangled correctly.
    pub mw_extensions: bool,
}

impl Default for DemangleOptions {
    fn default() -> Self {
        Self {
            omit_empty_parameters: true,
            mw_extensions: false,
        }
    }
}

fn parse_qualifiers(mut str: &str) -> (String, String, &str) {
    let mut pre = String::new();
    let mut post = String::new();
    for c in str.chars() {
        match c {
            'P' => {
                if pre.is_empty() {
                    post.insert(0, '*');
                } else {
                    post.insert_str(0, format!("* {}", pre.trim_end()).as_str());
                    pre.clear();
                }
            }
            'R' => {
                if pre.is_empty() {
                    post.insert(0, '&');
                } else {
                    post.insert_str(0, format!("& {}", pre.trim_end()).as_str());
                    pre.clear();
                }
            }
            'C' => pre.push_str("const "),
            'V' => pre.push_str("volatile "),
            'U' => pre.push_str("unsigned "),
            'S' => pre.push_str("signed "),
            _ => break,
        }
        str = &str[1..];
    }
    post.truncate(post.trim_end().len());
    (pre, post, str)
}

fn parse_digits(str: &str) -> Option<(usize, &str)> {
    if let Some(idx) = str.find(|c: char| !c.is_ascii_digit()) {
        Some((usize::from_str(&str[..idx]).ok()?, &str[idx..]))
    } else {
        // all digits!
        Some((usize::from_str(str).ok()?, ""))
    }
}

fn demangle_template_args<'a>(
    mut str: &'a str,
    options: &DemangleOptions,
) -> Option<(&'a str, String)> {
    let tmpl_args = if let Some(start_idx) = str.find('<') {
        let end_idx = str.rfind('>')?;
        if end_idx < start_idx {
            return None;
        }
        let mut args = &str[start_idx + 1..end_idx];
        str = &str[..start_idx];
        let mut tmpl_args = "<".to_string();
        while !args.is_empty() {
            let (arg, arg_post, rest) = demangle_arg(args, options)?;
            tmpl_args += arg.as_str();
            tmpl_args += arg_post.as_str();
            if rest.is_empty() {
                break;
            }
            tmpl_args += ", ";
            args = &rest[1..];
        }
        tmpl_args += ">";
        tmpl_args
    } else {
        String::new()
    };
    Some((str, tmpl_args))
}

fn demangle_name<'a>(str: &'a str, options: &DemangleOptions) -> Option<(String, String, &'a str)> {
    let (size, rest) = parse_digits(str)?;
    if rest.len() < size {
        return None;
    }
    let (name, args) = demangle_template_args(&rest[..size], options)?;
    Some((name.to_string(), format!("{name}{args}"), &rest[size..]))
}

fn demangle_qualified_name<'a>(
    mut str: &'a str,
    options: &DemangleOptions,
) -> Option<(String, String, &'a str)> {
    if str.starts_with('Q') {
        if str.len() < 3 {
            return None;
        }
        let count = usize::from_str(&str[1..2]).ok()?;
        str = &str[2..];
        let mut last_class = String::new();
        let mut qualified = String::new();
        for i in 0..count {
            let (class_name, full, rest) = demangle_name(str, options)?;
            qualified += full.as_str();
            last_class = class_name;
            str = rest;
            if i < count - 1 {
                qualified += "::";
            }
        }
        Some((last_class, qualified, str))
    } else {
        demangle_name(str, options)
    }
}

fn demangle_arg<'a>(
    mut str: &'a str,
    options: &DemangleOptions,
) -> Option<(String, String, &'a str)> {
    // Negative constant
    if let Some(str) = str.strip_prefix('-') {
        let (size, rest) = parse_digits(str)?;
        let out = format!("-{size}");
        return Some((out.clone(), String::new(), rest));
    }
    let mut result = String::new();
    let (mut pre, mut post, rest) = parse_qualifiers(str);
    result += pre.as_str();
    str = rest;
    // Disambiguate arguments starting with a number
    if str.starts_with(|c: char| c.is_ascii_digit()) {
        let (num, rest) = parse_digits(str)?;
        // If the number is followed by a comma or the end of the string, it's a template argument
        if rest.is_empty() || rest.starts_with(',') {
            // ...or a Metrowerks extension type
            if options.mw_extensions
                && let Some(t) = match num {
                    1 => Some("__int128"),
                    2 => Some("__vec2x32float__"),
                    _ => None,
                }
            {
                result += t;
                return Some((result, post, rest));
            }
            result += &num.to_string();
            result += post.as_str();
            return Some((result, String::new(), rest));
        }
        // Otherwise, it's (probably) the size of a type
        let (_, qualified, rest) = demangle_name(str, options)?;
        result += qualified.as_str();
        result += post.as_str();
        return Some((result, String::new(), rest));
    }
    // Handle qualified names
    if str.starts_with('Q') {
        let (_, qualified, rest) = demangle_qualified_name(str, options)?;
        result += qualified.as_str();
        result += post.as_str();
        return Some((result, String::new(), rest));
    }
    let mut is_member = false;
    let mut const_member = false;
    if str.starts_with('M') {
        is_member = true;
        let (_, member, rest) = demangle_qualified_name(&str[1..], options)?;
        pre = format!("{member}::*{pre}");
        if !rest.starts_with('F') {
            return None;
        }
        str = rest;
    }
    if is_member || str.starts_with('F') {
        str = &str[1..];
        if is_member {
            // "const void*, const void*" or "const void*, void*"
            if str.starts_with("PCvPCv") {
                const_member = true;
                str = &str[6..];
            } else if str.starts_with("PCvPv") {
                str = &str[5..];
            } else {
                return None;
            }
        } else if post.starts_with('*') {
            post = post[1..].trim_start().to_string();
            pre = format!("*{pre}");
        } else {
            return None;
        }
        let (args, rest) = demangle_function_args(str, options)?;
        if !rest.starts_with('_') {
            return None;
        }
        let (ret_pre, ret_post, rest) = demangle_arg(&rest[1..], options)?;
        let const_str = if const_member { " const" } else { "" };
        let res_pre = format!("{ret_pre} ({pre}{post}");
        let res_post = format!(")({args}){const_str}{ret_post}");
        return Some((res_pre, res_post, rest));
    }
    if let Some(rest) = str.strip_prefix('A') {
        let (count, rest) = parse_digits(rest)?;
        if !rest.starts_with('_') {
            return None;
        }
        let (arg_pre, arg_post, rest) = demangle_arg(&rest[1..], options)?;
        if !post.is_empty() {
            post = format!("({post})");
        }
        result = format!("{pre}{arg_pre}{post}");
        let ret_post = format!("[{count}]{arg_post}");
        return Some((result, ret_post, rest));
    }
    result.push_str(match str.chars().next()? {
        'i' => "int",
        'b' => "bool",
        'c' => "char",
        's' => "short",
        'l' => "long",
        'x' => "long long",
        'f' => "float",
        'd' => "double",
        'w' => "wchar_t",
        'v' => "void",
        'e' => "...",
        '1' if options.mw_extensions => "__int128",
        '2' if options.mw_extensions => "__vec2x32float__",
        '_' => return Some((result, String::new(), rest)),
        _ => return None,
    });
    result += post.as_str();
    Some((result, String::new(), &str[1..]))
}

fn demangle_function_args<'a>(
    str: &'a str,
    options: &DemangleOptions,
) -> Option<(String, &'a str)> {
    let (params, rest) = demangle_function_params(str, options)?;
    Some((params.join(", "), rest))
}

/// The same walk as [`demangle_function_args`], keeping each parameter apart.
fn demangle_function_params<'a>(
    mut str: &'a str,
    options: &DemangleOptions,
) -> Option<(alloc::vec::Vec<String>, &'a str)> {
    let mut result = alloc::vec::Vec::new();
    while !str.is_empty() {
        let (arg, arg_post, rest) = demangle_arg(str, options)?;
        result.push(format!("{arg}{arg_post}"));
        str = rest;
        if str.starts_with('_') || str.starts_with(',') {
            break;
        }
    }
    Some((result, str))
}

fn demangle_special_function(
    str: &str,
    class_name: &str,
    options: &DemangleOptions,
) -> Option<String> {
    if let Some(rest) = str.strip_prefix("op") {
        let (arg_pre, arg_post, _) = demangle_arg(rest, options)?;
        return Some(format!("operator {arg_pre}{arg_post}"));
    }
    let (op, args) = demangle_template_args(str, options)?;
    Some(format!(
        "{}{}",
        match op {
            "dt" => return Some(format!("~{class_name}{args}")),
            "ct" => class_name,
            "nw" => "operator new",
            "nwa" => "operator new[]",
            "dl" => "operator delete",
            "dla" => "operator delete[]",
            "pl" => "operator+",
            "mi" => "operator-",
            "ml" => "operator*",
            "dv" => "operator/",
            "md" => "operator%",
            "er" => "operator^",
            "ad" => "operator&",
            "or" => "operator|",
            "co" => "operator~",
            "nt" => "operator!",
            "as" => "operator=",
            "lt" => "operator<",
            "gt" => "operator>",
            "apl" => "operator+=",
            "ami" => "operator-=",
            "amu" => "operator*=",
            "adv" => "operator/=",
            "amd" => "operator%=",
            "aer" => "operator^=",
            "aad" => "operator&=",
            "aor" => "operator|=",
            "ls" => "operator<<",
            "rs" => "operator>>",
            "ars" => "operator>>=",
            "als" => "operator<<=",
            "eq" => "operator==",
            "ne" => "operator!=",
            "le" => "operator<=",
            "ge" => "operator>=",
            "aa" => "operator&&",
            "oo" => "operator||",
            "pp" => "operator++",
            "mm" => "operator--",
            "cm" => "operator,",
            "rm" => "operator->*",
            "rf" => "operator->",
            "cl" => "operator()",
            "vc" => "operator[]",
            "vt" => "__vtable",
            _ => return Some(format!("__{op}{args}")),
        },
        args
    ))
}

/// A symbol demangled into the parts the mangling spells out.
///
/// This is the one change from upstream cwdemangle 1.0.0: [demangle] returned only the joined
/// text, so a caller could not tell the class, the parameters or `const` without re-parsing it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Demangled {
    /// The whole demangled name, as [demangle] returns it.
    pub full: String,
    /// The qualified class path, such as `std::exception`; `None` for a free function.
    pub class: Option<String>,
    /// The function or data member name alone, such as `what`, `PArray`, or `operator+`.
    pub name: String,
    /// Each parameter type in order, `void` kept as written; `None` when the symbol is not a
    /// function (a vtable or a static data member).
    pub params: Option<alloc::vec::Vec<String>>,
    /// Whether the symbol carries the `C` const marker after its class.
    pub is_const: bool,
    /// Whether the name is a compiler-made special, such as a constructor, an operator or a
    /// vtable (`__ct`, `__pl`, `__vt`), rather than a name the programmer wrote.
    pub is_special: bool,
}

/// Demangle a symbol name.
///
/// Returns `None` if the input is not a valid mangled name.
pub fn demangle(str: &str, options: &DemangleOptions) -> Option<String> {
    demangle_parts(str, options).map(|parts| parts.full)
}

/// Demangle a symbol name into its [Demangled] parts.
///
/// Returns `None` if the input is not a valid mangled name.
pub fn demangle_parts(mut str: &str, options: &DemangleOptions) -> Option<Demangled> {
    if !str.is_ascii() {
        return None;
    }

    let mut special = false;
    let mut cnst = false;
    let mut fn_name: String;
    let mut return_type_pre = String::new();
    let mut return_type_post = String::new();
    let mut qualified = String::new();
    let mut static_var = String::new();
    let mut params = None;

    // Handle new static function variables (Wii CW)
    let guard = str.starts_with("@GUARD@");
    if guard || str.starts_with("@LOCAL@") {
        str = &str[7..];
        let idx = str.rfind('@')?;
        let (rest, var) = str.split_at(idx);
        if guard {
            static_var = format!("{} guard", &var[1..]);
        } else {
            static_var = var[1..].to_string();
        }
        str = rest;
    }

    if str.starts_with("__") {
        special = true;
        str = &str[2..];
    }
    {
        let mut idx = find_split(str, special, options)?;
        // Handle any trailing underscores in the function name
        while str.chars().nth(idx + 2) == Some('_') {
            idx += 1;
        }
        let (fn_name_out, mut rest) = str.split_at(idx);
        if special {
            if fn_name_out == "init" {
                // Special case for double __
                let rest_idx = rest[2..].find("__")?;
                fn_name = str[..rest_idx + 6].to_string();
                rest = &rest[rest_idx + 2..];
            } else {
                fn_name = fn_name_out.to_string();
            }
        } else {
            let (name, args) = demangle_template_args(fn_name_out, options)?;
            fn_name = format!("{name}{args}");
        }

        // Handle old static function variables (GC CW)
        if let Some(first_idx) = fn_name.find('$') {
            let second_idx = fn_name[first_idx + 1..].find('$')?;
            let (var, rest) = fn_name.split_at(first_idx);
            let (var_type, rest) = rest[1..].split_at(second_idx);
            if !var_type.starts_with("localstatic") {
                return None;
            }
            if var == "init" {
                // Sadly, $localstatic doesn't provide the variable name in guard/init
                static_var = format!("{var_type} guard");
            } else {
                static_var = var.to_string();
            }
            fn_name = rest[1..].to_string();
        }

        str = &rest[2..];
    }
    let mut class_name = String::new();
    if !str.starts_with('F') {
        let (name, qualified_name, rest) = demangle_qualified_name(str, options)?;
        class_name = name;
        qualified = qualified_name;
        str = rest;
    }
    if special {
        fn_name = demangle_special_function(fn_name.as_str(), class_name.as_str(), options)?;
    }
    if str.starts_with('C') {
        str = &str[1..];
        cnst = true;
    }
    let name = fn_name.clone();
    if str.starts_with('F') {
        str = &str[1..];
        let (list, rest) = demangle_function_params(str, options)?;
        let args = list.join(", ");
        params = Some(list);
        if options.omit_empty_parameters && args == "void" {
            fn_name = format!("{fn_name}()");
        } else {
            fn_name = format!("{fn_name}({args})");
        }
        str = rest;
    }
    if str.starts_with('_') {
        str = &str[1..];
        let (ret_pre, ret_post, rest) = demangle_arg(str, options)?;
        return_type_pre = ret_pre;
        return_type_post = ret_post;
        str = rest;
    }
    if !str.is_empty() {
        return None;
    }
    if cnst {
        fn_name = format!("{fn_name} const");
    }
    let class = (!qualified.is_empty()).then(|| qualified.clone());
    if !qualified.is_empty() {
        fn_name = format!("{qualified}::{fn_name}");
    }
    if !return_type_pre.is_empty() {
        fn_name = format!("{return_type_pre} {fn_name}{return_type_post}");
    }
    if !static_var.is_empty() {
        fn_name = format!("{fn_name}::{static_var}");
    }
    Some(Demangled {
        full: fn_name,
        class,
        name,
        params,
        is_const: cnst,
        is_special: special,
    })
}

/// Finds the first double underscore in the string, excluding any that are part of a
/// template argument list or operator name.
fn find_split(s: &str, special: bool, options: &DemangleOptions) -> Option<usize> {
    let mut start = 0;
    if special && s.starts_with("op") {
        let (_, _, rest) = demangle_arg(&s[2..], options)?;
        start = s.len() - rest.len();
    }
    let mut depth = 0;
    let bytes = s.as_bytes();
    for i in start..s.len() {
        match bytes[i] {
            b'<' => depth += 1,
            b'>' => depth -= 1,
            b'_' if bytes.get(i + 1).copied() == Some(b'_') && depth == 0 => return Some(i),
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests;
