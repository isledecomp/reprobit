//! The verdict hook: after the engine grades a function `exact` or `reloc`, each add-on
//! the project lists under `hooks.verdict` may demote it with a reason. A hook only
//! demotes, as it is called for a match only and its answer is read as a reason or `nil`,
//! and one that fails or stops fails the grade run rather than passing the function.

use anyhow::{Context, Result};

use super::Addon;
use super::lua::{self, VerdictInput};
use crate::binary;
use crate::catalog::Catalog;
use crate::project::Loaded;
use crate::score::{self, Grade, Scored, carve::SymbolMap};
use crate::script::Script;
use crate::script::api::Handle;

/// Where the reference bytes of a graded unit come from.
pub(crate) enum Reference<'a> {
    /// A reference object, which the hook gets as a handle.
    Object(&'a [u8]),
    /// A linked binary and the map that places each function in it; the hook gets the
    /// carved bytes and their address, as the binary holds no per-function symbols.
    Linked { image: &'a [u8], map: &'a SymbolMap },
}

/// A reference opened once for all the functions of a unit.
enum Source<'a> {
    Object(Handle, &'a [u8]),
    Linked(Box<object::File<'a>>, &'a SymbolMap),
}

/// The project's loaded verdict add-ons, which grading consults once per unit.
pub(crate) struct Judge {
    hooks: Vec<(String, Script)>,
}

impl Judge {
    /// Loads each add-on `hooks.verdict` lists; none when it lists none.
    ///
    /// # Errors
    ///
    /// When a listed add-on is not installed, is not of kind `addon`, differs from its pin,
    /// or its script fails to load.
    pub(crate) fn open(loaded: &Loaded) -> Result<Self> {
        let ids = &loaded.project.hooks.verdict;
        if ids.is_empty() {
            return Ok(Self { hooks: Vec::new() });
        }
        let catalog = Catalog::load()?;
        let hooks = ids
            .iter()
            .map(|id| {
                let script = Addon::open(&catalog, loaded, id)?.script();
                Ok((id.clone(), script.with_context(|| format!("add-on {id}"))?))
            })
            .collect::<Result<_>>()?;
        Ok(Self { hooks })
    }

    /// Demotes each function of `scored` that a hook rejects, where `built` is the object
    /// they were graded from.
    ///
    /// # Errors
    ///
    /// When a hook fails, stops at a limit or answers with something but `nil` or a
    /// string, naming the add-on; or the reference bytes of a function cannot be read.
    pub(crate) fn demote(
        &self,
        scored: &mut [Scored],
        built: &[u8],
        reference: &Reference<'_>,
    ) -> Result<()> {
        if self.hooks.is_empty() {
            return Ok(());
        }
        let built_handle = Handle::new(built.to_vec());
        let source = match reference {
            Reference::Object(bytes) => Source::Object(Handle::new(bytes.to_vec()), bytes),
            Reference::Linked { image, map } => Source::Linked(
                Box::new(object::File::parse(*image).context("in the reference binary")?),
                map,
            ),
        };
        for item in scored.iter_mut().filter(|item| item.matched()) {
            let (reference_handle, reference_bytes, address) = match &source {
                Source::Object(handle, bytes) => (
                    Some(handle.clone()),
                    binary::function(bytes, &item.name)?.bytes,
                    None,
                ),
                Source::Linked(image, map) => {
                    let place = map.get(&item.name).context("the map places no function")?;
                    let got = binary::function(built, &item.name)?;
                    let wanted = score::carved(image, place, &got).with_context(|| {
                        format!("carving {} from the reference binary", item.name)
                    })?;
                    (None, wanted.bytes, Some(place.address))
                }
            };
            for (id, script) in &self.hooks {
                let input = VerdictInput {
                    symbol: item.name.clone(),
                    grade: if item.grade == Grade::Exact {
                        "exact"
                    } else {
                        "reloc"
                    },
                    built: built_handle.clone(),
                    reference: reference_handle.clone(),
                    reference_bytes: reference_bytes.clone(),
                    address,
                };
                let reason = lua::verdict(script, input).with_context(|| format!("add-on {id}"))?;
                if let Some(reason) = reason {
                    item.demote(reason);
                    break;
                }
            }
        }
        Ok(())
    }
}
