//! The declaration-only prelude a step can prepend: its rendering and its
//! `reprobit.toml` wrapper.

use serde::Serialize;

use super::Prelude;

#[derive(Serialize)]
pub(super) struct Wrapper {
    pub(super) prelude: Prelude,
}

impl Prelude {
    /// The declarations this prelude stands for.
    pub(crate) fn render(&self) -> String {
        match *self {
            Self::Shape { classes, functions } => shape(classes, functions),
            Self::Pad { classes, functions } => (0..classes)
                .map(|class| {
                    let members = (0..functions)
                        .map(|function| {
                            format!("\tinline void FunctionPad{class:02}x{function:02}() {{}}\n")
                        })
                        .collect::<Vec<_>>();
                    format!("class ClassPad{class:02} {{\n{}}};\n", members.concat())
                })
                .collect::<Vec<_>>()
                .join("\n"),
            Self::Forward { count } => (0..count)
                .map(|index| format!("class Fwd{index:03};\n"))
                .collect::<Vec<_>>()
                .concat(),
            Self::Extern { count } => (0..count)
                .map(|index| format!("extern int g_p{index:03};\n"))
                .collect::<Vec<_>>()
                .concat(),
        }
    }
}

/// Declares `functions` member functions spread over `classes` classes, in
/// the naming the original MSVC campaigns used so earlier findings carry over.
fn shape(classes: u32, functions: u32) -> String {
    let classes = classes.max(1);
    let mut counts = vec![1u32; classes as usize];
    for index in 0..functions.saturating_sub(classes) {
        counts[(index % classes) as usize] += 1;
    }
    let mut out = vec![format!(
        "// Generated declaration-only entropy shape. Emits no code or data.\n// Shape: classes={classes} functions={functions}\n\n"
    )];
    let mut number = 0u32;
    for (class, count) in counts.iter().enumerate() {
        let letter = char::from(b'A' + u8::try_from(class % 26).unwrap_or(0));
        out.push(format!("class Class{letter}aaaaa {{\npublic:\n"));
        for _ in 0..*count {
            let initial = char::from(b'A' + u8::try_from(number % 26).unwrap_or(0));
            out.push(format!(
                "\tinline void Function{initial}{}() {{}}\n",
                suffix(number / 26, 7)
            ));
            number += 1;
        }
        out.push("};\n\n".to_owned());
    }
    out.concat()
}

/// A fixed-width base-26 lowercase suffix.
fn suffix(mut value: u32, width: usize) -> String {
    let mut letters = vec![b'a'; width];
    for slot in letters.iter_mut().rev() {
        *slot = b'a' + u8::try_from(value % 26).unwrap_or(0);
        value /= 26;
    }
    String::from_utf8(letters).unwrap_or_default()
}
