//! Reading binaries: build-time metadata normalization, locating where two
//! images differ, and pulling one function out of an object file.

mod diff;
mod function;
mod normalize;

pub(crate) use diff::{Difference, differences};
pub(crate) use function::{Field, Function, defined, function, functions, locate, placement};
pub(crate) use normalize::{normalize, stamp};
