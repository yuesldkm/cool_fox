//! Inputs of the one-shot decoration bake. The bake holds its texture
//! indices in constants and 304-byte records instead of texture tables.

use std::sync::OnceLock;

use victory_shader::{ResourceType, RootType, UsedResource};

use super::{Root, State};
use crate::descriptor::{Heap, View};

const RECORD_BYTES: u64 = 304;
const CONSTANT_INDICES: [usize; 5] = [0x20, 0x30, 0x40, 0x50, 0x60];
const RECORD_INDICES: [usize; 5] = [0, 0x10, 0x20, 0x30, 0x40];
const MAX_RECORDS: u32 = 256;

/// The bake's one descriptor table has one SRV of decoration records and
/// one CBV. Their offsets vary across the pixel shader permutations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Tables {
    slot: u8,
    records: u32,
    constants: u32,
}

impl Tables {
    pub(crate) fn from_resources(used: &[UsedResource]) -> Option<Self> {
        let mut table = used.iter().filter(|u| u.root == RootType::Table);
        let (a, b) = (table.next()?, table.next()?);
        let (records, constants) = if a.kind == ResourceType::Srv {
            (a, b)
        } else {
            (b, a)
        };
        (table.next().is_none()
            && records.kind == ResourceType::Srv
            && u64::from(records.stride) == RECORD_BYTES
            && constants.kind == ResourceType::Cbv
            && records.slot == constants.slot
            && records.table_offset_dwords != constants.table_offset_dwords)
            .then_some(Self {
                slot: records.slot,
                records: records.table_offset_dwords,
                constants: constants.table_offset_dwords,
            })
    }

    pub(super) fn sources(self, state: &State, heap: &Heap, host_count: u32) -> Option<Vec<u32>> {
        let &Root::Table(table) = state.roots_ref(false).get(usize::from(self.slot))? else {
            return None;
        };
        let handle = |offset| {
            let address = table.checked_add(u64::from(offset) * 4)?;
            heap.index(address)
                .filter(|&index| heap.handle(index) == Some(address))?;
            Some(address)
        };
        let View::Constant(address, size) = crate::descriptor::view(handle(self.constants)?)?
        else {
            return None;
        };
        let mut constants = [0; 0x80];
        if (size as usize) < constants.len()
            || !crate::host::read_into(address as *const u8, &mut constants)
        {
            return None;
        }
        let records = crate::descriptor::view(handle(self.records)?)?;
        let (address, bytes) =
            crate::descriptor::host::structured_buffer_range(&records, RECORD_BYTES as u32)?;
        let held = u32::try_from(bytes / RECORD_BYTES).unwrap_or(u32::MAX);
        let mut indices = named(&constants, held, |index| {
            let mut record = [0; 0x44];
            let at = address.checked_add(u64::from(index) * RECORD_BYTES)?;
            crate::host::read_into(at as *const u8, &mut record).then_some(record)
        });
        indices.retain(|&index| {
            index < host_count
                && heap
                    .handle(index)
                    .and_then(crate::descriptor::view)
                    .is_some_and(|view| texture_bytes(&view).is_some())
        });
        Some(indices)
    }
}

/// Called for inputs already identified by the bake layout. Only textures
/// filled by the title compete for this upload allowance.
pub(super) fn texture_bytes(view: &View) -> Option<u64> {
    match view {
        View::Placed(false, resource, _) if resource[0] != 1 => {
            crate::resource::placed_bytes(resource)
        }
        View::Shader(resource, _) if crate::resource::title_fills(*resource as _) => {
            crate::resource::title_texture_bytes(*resource as _)
        }
        _ => None,
    }
}

fn named(
    constants: &[u8; 0x80],
    held: u32,
    mut record: impl FnMut(u32) -> Option<[u8; 0x44]>,
) -> Vec<u32> {
    let word = |data: &[u8], at: usize| u32::from_le_bytes(data[at..at + 4].try_into().unwrap());
    let mut indices: Vec<u32> = CONSTANT_INDICES
        .iter()
        .map(|&at| word(constants, at))
        .collect();
    let (first, end) = (word(constants, 0x78), word(constants, 0x7c));
    // The shader can look ahead one record. Stay within the bound view.
    if end > first {
        for index in first
            ..end
                .saturating_add(1)
                .min(held)
                .min(first.saturating_add(MAX_RECORDS))
        {
            let Some(row) = record(index) else { break };
            indices.extend(RECORD_INDICES.iter().map(|&at| word(&row, at)));
        }
    }
    indices.sort_unstable();
    indices.dedup();
    indices
}

/// A conservative per-draw allowance. Zero selects the original queue.
pub(super) fn allowance() -> u64 {
    static BYTES: OnceLock<u64> = OnceLock::new();
    *BYTES.get_or_init(|| {
        if std::env::var_os("VICTORY_BAKE_SOURCES").is_some_and(|v| v == "0") {
            return 0;
        }
        std::env::var("VICTORY_BAKE_SOURCES_MB")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .unwrap_or(128)
            .min(1024)
            << 20
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bake_sources_follow_the_bound_record_range() {
        let mut constants = [0; 0x80];
        for (offset, value) in [(0x20, 17u32), (0x40, 19), (0x78, 2), (0x7c, 4)] {
            constants[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        }
        let mut read = Vec::new();
        let indices = named(&constants, 5, |index| {
            read.push(index);
            let mut data = [0; 0x44];
            data[..4].copy_from_slice(&(index + 15).to_le_bytes());
            Some(data)
        });
        assert_eq!(read, [2, 3, 4]);
        assert_eq!(indices, [0, 17, 18, 19]);
        assert_eq!(
            named(&constants, 2, |_| panic!("outside view")),
            [0, 17, 19]
        );
    }

    #[test]
    fn bake_layout_requires_exactly_the_record_and_constant_views() {
        let mut records = UsedResource {
            kind: ResourceType::Srv,
            root: RootType::Table,
            table_offset_dwords: 8,
            lower_bound: 0,
            stride: RECORD_BYTES as u32,
            dwords: 4,
            user_data: 0,
            slot: 3,
        };
        let mut constants = UsedResource {
            kind: ResourceType::Cbv,
            table_offset_dwords: 0,
            ..records
        };
        let expected = Some(Tables {
            slot: 3,
            records: 8,
            constants: 0,
        });
        assert_eq!(Tables::from_resources(&[constants, records]), expected);
        assert_eq!(Tables::from_resources(&[constants, records, records]), None);
        constants.slot = 4;
        assert_eq!(Tables::from_resources(&[constants, records]), None);
        constants.slot = 3;
        records.stride = 32;
        assert_eq!(Tables::from_resources(&[constants, records]), None);
    }
}
