//! Parts `rbit` and its add-ons share, so each fact about an object file or
//! the add-on protocol lives in one place.

pub mod addon;
pub mod coff;
pub mod le;
pub mod pe;

#[cfg(test)]
mod tests;
