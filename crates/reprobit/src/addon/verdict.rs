//! The grading hooks. After the engine grades a function `exact` or `reloc`, each add-on
//! the project lists under `hooks.verdict` may demote it with a reason. A hook only
//! demotes, as it is called for a match only and its answer is read as a reason or `nil`,
//! and one that fails or stops fails the grade run rather than passing the function.
//! The add-on under `hooks.score` gives each function graded `different` a distance that
//! ranks it, and never changes a grade.

use std::collections::BTreeMap;
use std::sync::Arc;

use anyhow::{Context, Result};

use super::Addon;
use super::lua::{self, HookInput};
use crate::binary;
use crate::catalog::Catalog;
use crate::decode::Isa;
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
    Linked(
        Box<object::File<'a>>,
        &'a SymbolMap,
        Arc<BTreeMap<String, u64>>,
    ),
}

/// The built object and the reference a unit's functions are asked about.
struct Unit<'a> {
    built: &'a [u8],
    built_handle: Handle,
    source: Source<'a>,
}

impl<'a> Unit<'a> {
    fn open(built: &'a [u8], reference: &Reference<'a>) -> Result<Self> {
        let source = match reference {
            Reference::Object(bytes) => Source::Object(Handle::new(bytes.to_vec()), bytes),
            Reference::Linked { image, map } => Source::Linked(
                Box::new(object::File::parse(*image).context("in the reference binary")?),
                map,
                Arc::new(
                    map.iter()
                        .map(|(name, place)| (name.clone(), place.address))
                        .collect(),
                ),
            ),
        };
        Ok(Self {
            built,
            built_handle: Handle::new(built.to_vec()),
            source,
        })
    }

    /// What a hook is asked about `item`.
    fn input(&self, item: &Scored) -> Result<HookInput> {
        let (reference, reference_bytes, address, addresses) = match &self.source {
            Source::Object(handle, bytes) => (
                Some(handle.clone()),
                binary::function(bytes, &item.name)?.bytes,
                None,
                None,
            ),
            Source::Linked(image, map, addresses) => {
                let place = map.get(&item.name).context("the map places no function")?;
                let got = binary::function(self.built, &item.name)?;
                let wanted = score::carved(image, place, &got)
                    .with_context(|| format!("carving {} from the reference binary", item.name))?;
                (
                    None,
                    wanted.bytes,
                    Some(place.address),
                    Some(Arc::clone(addresses)),
                )
            }
        };
        Ok(HookInput {
            symbol: item.name.clone(),
            grade: match item.grade {
                Grade::Exact => "exact",
                Grade::Reloc => "reloc",
                Grade::Different => "different",
                Grade::Missing => "missing",
            },
            distance: item.distance,
            built: self.built_handle.clone(),
            reference,
            reference_bytes,
            address,
            addresses,
        })
    }
}

/// The project's loaded grading add-ons, which grading consults once per unit.
pub(crate) struct Judge {
    hooks: Vec<(String, Script)>,
    scorer: Option<(String, Script)>,
}

impl Judge {
    /// Loads each add-on `hooks.verdict` lists and the one `hooks.score` names; none when
    /// the project lists none.
    ///
    /// # Errors
    ///
    /// When a listed add-on is not installed, is not of kind `addon`, differs from its pin,
    /// or its script fails to load.
    pub(crate) fn open(loaded: &Loaded) -> Result<Self> {
        let hooks = &loaded.project.hooks;
        if hooks.verdict.is_empty() && hooks.score.is_none() {
            return Ok(Self {
                hooks: Vec::new(),
                scorer: None,
            });
        }
        let catalog = Catalog::load()?;
        let load = |id: &String| {
            let script = Addon::open(&catalog, loaded, id)?.script();
            Ok((id.clone(), script.with_context(|| format!("add-on {id}"))?))
        };
        Ok(Self {
            hooks: hooks.verdict.iter().map(load).collect::<Result<_>>()?,
            scorer: hooks.score.iter().map(load).next().transpose()?,
        })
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
        let unit = Unit::open(built, reference)?;
        for item in scored.iter_mut().filter(|item| item.matched()) {
            for (id, script) in &self.hooks {
                let reason = lua::verdict(script, unit.input(item)?)
                    .with_context(|| format!("add-on {id}"))?;
                if let Some(reason) = reason {
                    item.demote(reason);
                    break;
                }
            }
        }
        Ok(())
    }

    /// Gives each function of `scored` graded `different` the score hook's distance.
    ///
    /// # Errors
    ///
    /// When the hook fails, stops at a limit or answers with anything but a non-negative
    /// integer, naming the add-on; or the reference bytes of a function cannot be read.
    pub(crate) fn rank(
        &self,
        scored: &mut [Scored],
        built: &[u8],
        reference: &Reference<'_>,
    ) -> Result<()> {
        let Some((id, script)) = &self.scorer else {
            return Ok(());
        };
        let unit = Unit::open(built, reference)?;
        for item in scored
            .iter_mut()
            .filter(|item| item.grade == Grade::Different)
        {
            let distance =
                lua::score(script, unit.input(item)?).with_context(|| format!("add-on {id}"))?;
            item.score = Some(distance);
        }
        Ok(())
    }

    /// Demotes and ranks `scored`, the whole of what the hooks do to a graded unit.
    ///
    /// # Errors
    ///
    /// As [`Judge::demote`] and [`Judge::rank`].
    pub(crate) fn apply(
        &self,
        scored: &mut [Scored],
        built: &[u8],
        reference: &Reference<'_>,
    ) -> Result<()> {
        self.demote(scored, built, reference)?;
        self.rank(scored, built, reference)
    }

    /// `symbol` of `built` graded against the reference object and put through the hooks,
    /// or `None` when the engine cannot grade it, such as a build that lacks it.
    ///
    /// # Errors
    ///
    /// As [`Judge::apply`].
    pub(crate) fn grade(
        &self,
        reference: &[u8],
        built: &[u8],
        symbol: &str,
        isa: Option<Isa>,
    ) -> Result<Option<Scored>> {
        let Ok(summary) = score::score(reference, built, &[symbol.to_owned()], isa) else {
            return Ok(None);
        };
        let mut graded = summary.symbols;
        self.apply(&mut graded, built, &Reference::Object(reference))?;
        Ok(graded.into_iter().next())
    }

    /// How far `symbol` of `built` is from the reference object, for a limit to watch: the
    /// score hook's, else the engine's, with the engine's hooks applied first. `None` when the
    /// engine cannot grade the symbol.
    ///
    /// # Errors
    ///
    /// As [`Judge::apply`].
    pub(crate) fn distance(
        &self,
        reference: &[u8],
        built: &[u8],
        symbol: &str,
        isa: Option<Isa>,
    ) -> Result<Option<u64>> {
        let graded = self.grade(reference, built, symbol, isa)?;
        Ok(graded.as_ref().map(Scored::ranking))
    }
}
