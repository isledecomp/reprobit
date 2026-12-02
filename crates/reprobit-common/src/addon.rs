//! The add-on protocol: the commands `rbit` runs an add-on with. See
//! `docs/addons.md`.

/// `<addon> rewrite <object> <args>…` edits the object in place and exits 0,
/// or exits non-zero with the reason on stderr.
pub const REWRITE: &str = "rewrite";

/// `<addon> propose <built> <reference> <symbol>` prints a JSON array of
/// argument lists for `rewrite`, `[]` for none.
pub const PROPOSE: &str = "propose";

/// `<addon> equivalent <built> <reference> <symbol>` prints
/// `{"equivalent":true}` when it proves the built function computes what the
/// reference's does, or `{"equivalent":false,"reason":…}`, and exits 0 either
/// way.
pub const EQUIVALENT: &str = "equivalent";
