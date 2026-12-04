//! Reading binaries: build-time metadata normalization, locating where two
//! images differ, and pulling one function out of an object file.

mod diff;
mod function;
mod normalize;
pub(crate) mod omf;

pub(crate) use diff::{Difference, differences};
pub(crate) use function::{
    Field, Function, Span, code_address, defined, function, functions, locate, placement, spans,
};
pub(crate) use normalize::{normalize, stamp};
