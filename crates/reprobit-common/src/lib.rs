//! Parts `rbit` and its checker share, so each fact about an object file lives in
//! one place.

pub mod coff;
pub mod le;
pub mod pe;

#[cfg(test)]
mod tests;
