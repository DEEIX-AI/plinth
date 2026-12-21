//! In-memory trigram prefilter. Each slot contains one bit per note.
//! Hash collisions produce extra candidates, never a match without verification.
const SLOTS: usize = 4096;

use std::sync::Arc;
pub(super) const BYTES: usize = SLOTS / 8;

pub(super) fn signature(text: &str) -> Vec<u8> {
    let mut bytes = vec![0; BYTES];
    for slot in slots(text) {
        bytes[slot / 8] |= 1 << (slot % 8);
    }
    bytes
}

#[derive(Clone, Default)]
pub(in crate::app::workspace) struct Postings {
    blocks: Vec<Arc<[u64]>>,
}

fn slots(text: &str) -> impl Iterator<Item = usize> + '_ {
    text.as_bytes().windows(3).map(|chunk| {
        let key = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], 0]);
        (key.wrapping_mul(0x9e37_79b1) >> (32 - SLOTS.ilog2())) as usize
    })
}

impl Postings {
    // The previous snapshot can still be serving a query. Copy just the block
    // containing the edited document, never the entire posting table.
    pub(super) fn set(&mut self, index: usize, signature: &[u8], replacing: bool) {
        if index / 64 == self.blocks.len() {
            self.blocks.push(vec![0; SLOTS].into());
        }
        let block = Arc::make_mut(&mut self.blocks[index / 64]);
        let bit = 1u64 << (index % 64);
        if replacing {
            for bits in block.iter_mut() {
                *bits &= !bit;
            }
        }
        for (i, &byte) in signature.iter().enumerate() {
            let mut mask = byte;
            while mask != 0 {
                block[i * 8 + mask.trailing_zeros() as usize] |= bit;
                mask &= mask - 1;
            }
        }
    }

    pub(super) fn swap_remove(&mut self, index: usize, last: usize) {
        let from = Arc::clone(&self.blocks[last / 64]);
        let block = Arc::make_mut(&mut self.blocks[index / 64]);
        let bit = 1u64 << (index % 64);
        for (dst, src) in block.iter_mut().zip(from.iter()) {
            *dst = (*dst & !bit) | (((src >> (last % 64)) & 1) << (index % 64));
        }
        if last.is_multiple_of(64) {
            self.blocks.pop();
        } else {
            let bit = 1u64 << (last % 64);
            for bits in Arc::make_mut(&mut self.blocks[last / 64]).iter_mut() {
                *bits &= !bit;
            }
        }
    }

    pub(in crate::app::workspace) fn candidates(&self, term: &str) -> Vec<u64> {
        // A bounded subset is sufficient for prefiltering a long pasted phrase.
        let mut mask = vec![u64::MAX; self.blocks.len()];
        for slot in slots(term).take(64) {
            for (bits, block) in mask.iter_mut().zip(&self.blocks) {
                *bits &= block[slot];
            }
        }
        mask
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidate_bits_cover_utf8_short_terms_and_block_boundaries() {
        let mut index = Postings::default();
        for n in 0..=128 {
            index.set(
                n,
                &signature(if n % 64 == 0 { "图标 icon" } else { "" }),
                false,
            );
        }
        for term in ["图", "图标", "icon"] {
            assert_eq!(index.candidates(term), [1, 1, 1]);
        }
        assert_eq!(index.candidates("ic"), [u64::MAX; 3]);
    }

    #[test]
    fn swap_removal_preserves_old_snapshots_and_clears_reused_bits() {
        let mut index = Postings::default();
        for i in 0..=64 {
            index.set(
                i,
                &signature(if i == 64 { "图标" } else { "garden" }),
                false,
            );
        }
        let old = index.clone();
        index.swap_remove(3, 64);
        assert_eq!(old.candidates("图标"), [0, 1]);
        assert_eq!(index.candidates("图标"), [1 << 3]);
        index.set(3, &signature("other"), true);
        assert_eq!(index.candidates("图标"), [0]);
    }
}
