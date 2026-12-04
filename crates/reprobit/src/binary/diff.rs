//! Locating where two images differ.

use serde::Serialize;

use super::normalize::pe_sections;

/// One run of differing bytes.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct Difference {
    /// File offset of the first differing byte.
    pub(crate) offset: usize,
    /// Length of the run.
    pub(crate) length: usize,
    /// The PE section holding it, when known.
    pub(crate) section: Option<String>,
    /// Its relative virtual address, when known.
    pub(crate) rva: Option<usize>,
}

/// Up to `limit` runs where `built` and `reference` differ.
pub(crate) fn differences(built: &[u8], reference: &[u8], limit: usize) -> Vec<Difference> {
    let sections = pe_sections(reference).map_or_default(|(_, sections)| sections);
    let mut runs: Vec<Difference> = Vec::new();
    let length = built.len().max(reference.len());
    let mut offset = 0;
    while offset < length && runs.len() < limit {
        if built.get(offset) == reference.get(offset) {
            offset += 1;
            continue;
        }
        let start = offset;
        while offset < length && built.get(offset) != reference.get(offset) {
            offset += 1;
        }
        let place = sections
            .iter()
            .find(|(_, _, _, raw, size)| start >= *raw && start < raw + size);
        runs.push(Difference {
            offset: start,
            length: offset - start,
            section: place.map(|(name, ..)| name.clone()),
            rva: place.map(|(_, rva, _, raw, _)| start - raw + rva),
        });
    }
    runs
}
