//! The add-on protocol: the commands `rbit` runs an add-on with. See
//! `docs/addons.md`.

/// `<addon> rewrite <object> <args>…` edits the object in place and exits 0,
/// or exits non-zero with the reason on stderr.
pub const REWRITE: &str = "rewrite";

/// `<addon> propose <built> <reference> <symbol>` prints a JSON array of
/// argument lists for `rewrite`, `[]` for none.
pub const PROPOSE: &str = "propose";
