//! In-memory trigram prefilter. Each slot contains one bit per note.
//! Hash collisions produce extra candidates, never a match without verification.
const SLOTS: usize = 4096;

#[derive(Default)]
pub(in crate::app::workspace) struct Postings {
    blocks: Vec<Box<[u64]>>,
}

fn slots(text: &str) -> impl Iterator<Item = usize> + '_ {
    text.as_bytes().windows(3).map(|chunk| {
        let key = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], 0]);
        (key.wrapping_mul(0x9e37_79b1) >> (32 - SLOTS.ilog2())) as usize
    })
}

impl Postings {
    pub(super) fn insert(&mut self, index: usize, text: &str) {
        if index.is_multiple_of(64) {
            self.blocks.push(vec![0; SLOTS].into_boxed_slice());
        }
        let block = &mut self.blocks[index / 64];
        let bit = 1u64 << (index % 64);
        for slot in slots(text) {
            block[slot] |= bit;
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
            index.insert(n, if n % 64 == 0 { "图标 icon" } else { "" });
        }
        for term in ["图", "图标", "icon"] {
            assert_eq!(index.candidates(term), [1, 1, 1]);
        }
        assert_eq!(index.candidates("ic"), [u64::MAX; 3]);
    }
}
