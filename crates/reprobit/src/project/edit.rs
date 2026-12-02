//! Editing a loaded project's `reprobit.toml` in place, keeping the rest of the file as it was.

use std::fs;

use anyhow::{Context, Result};

use super::prelude::Wrapper;
use super::{FILE, Loaded, Prelude, Rewrite};
use crate::rewrite::Registers;

impl Loaded {
    /// Rewrites one step's prelude in `reprobit.toml`, or removes it when
    /// `None`, keeping the rest of the file, comments included, as it was.
    pub(crate) fn set_prelude(&self, id: &str, prelude: Option<&Prelude>) -> Result<()> {
        self.edit_step(id, |step| {
            match prelude {
                None => {
                    step.remove("prelude");
                }
                Some(prelude) => {
                    let value: toml_edit::DocumentMut = toml::to_string(&Wrapper {
                        prelude: prelude.clone(),
                    })?
                    .parse()?;
                    let mut inline = value["prelude"]
                        .as_table()
                        .context("prelude table")?
                        .clone()
                        .into_inline_table();
                    inline.fmt();
                    step["prelude"] = toml_edit::value(inline);
                }
            }
            Ok(())
        })
    }

    /// Sets the registers renamed in one function of a step, or removes the
    /// rename when `registers` is empty.
    pub(crate) fn set_registers(
        &self,
        id: &str,
        symbol: &str,
        registers: &Registers,
    ) -> Result<()> {
        self.edit_step(id, |step| {
            let table = step
                .entry("registers")
                .or_insert_with(|| toml_edit::value(toml_edit::InlineTable::new()))
                .as_inline_table_mut()
                .context("registers must be an inline table")?;
            if registers.is_empty() {
                table.remove(symbol);
            } else {
                let mut map: toml_edit::InlineTable = registers
                    .iter()
                    .map(|(from, to)| (from.as_str(), toml_edit::Value::from(to.as_str())))
                    .collect();
                map.fmt();
                table.insert(symbol, map.into());
            }
            table.fmt();
            if table.is_empty() {
                step.remove("registers");
            }
            Ok(())
        })
    }

    /// Replaces a step's `args`.
    pub(crate) fn set_args(&self, id: &str, args: &[String]) -> Result<()> {
        self.edit_step(id, |step| {
            step["args"] = toml_edit::value(
                args.iter()
                    .map(String::as_str)
                    .collect::<toml_edit::Array>(),
            );
            Ok(())
        })
    }

    /// Appends add-on rewrites to a step.
    pub(crate) fn add_rewrites(&self, id: &str, rewrites: &[Rewrite]) -> Result<()> {
        self.edit_step(id, |step| {
            let list = step
                .entry("rewrite")
                .or_insert_with(|| toml_edit::value(toml_edit::Array::new()))
                .as_array_mut()
                .context("rewrite must be an array")?;
            for rewrite in rewrites {
                let mut table = toml_edit::InlineTable::new();
                table.insert("addon", rewrite.addon.as_str().into());
                table.insert(
                    "args",
                    rewrite
                        .args
                        .iter()
                        .map(String::as_str)
                        .collect::<toml_edit::Array>()
                        .into(),
                );
                list.push(table);
            }
            list.fmt();
            Ok(())
        })
    }

    fn edit_step(
        &self,
        id: &str,
        edit: impl FnOnce(&mut toml_edit::Table) -> Result<()>,
    ) -> Result<()> {
        let path = self.root.join(FILE);
        let mut document: toml_edit::DocumentMut = fs::read_to_string(&path)?.parse()?;
        let steps = document["step"]
            .as_array_of_tables_mut()
            .context("the project has no steps")?;
        let step = steps
            .iter_mut()
            .find(|step| step["id"].as_str() == Some(id))
            .with_context(|| format!("no step {id}"))?;
        edit(step)?;
        fs::write(path, document.to_string())?;
        Ok(())
    }
}
