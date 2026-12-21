//! Transposed byte signatures. Hash collisions only add candidates, which
//! always need verification against the actual text.
use std::sync::Arc;

const TRIGRAMS: usize = 4096;
const PAIRS: usize = 1024;
const SLOTS: usize = TRIGRAMS + PAIRS + 128;
pub(super) const BYTES: usize = SLOTS / 8;

fn pair(a: u8, b: u8) -> usize {
    let key = u32::from_le_bytes([a, b, 0, 0]);
    TRIGRAMS + (key.wrapping_mul(0x9e37_79b1) >> (32 - PAIRS.ilog2())) as usize
}

pub(super) fn signature(text: &str) -> Vec<u8> {
    let mut bytes = vec![0; BYTES];
    add(&mut bytes, text);
    // Keep the unmodified signature for literal notebook searches, too.
    if let std::borrow::Cow::Owned(folded) = plinth_editor::QuickQuery::fold_variants(text) {
        add(&mut bytes, &folded);
    }
    bytes
}

fn add(bytes: &mut [u8], text: &str) {
    let mut mark = |slot: usize| bytes[slot / 8] |= 1 << (slot % 8);
    for slot in trigrams(text) {
        mark(slot);
    }
    // Only complete UTF-8 queries can reach candidates(). Avoid polluting
    // the short ASCII masks with fragments of three- and four-byte characters.
    let raw = text.as_bytes();
    for (i, &a) in raw.iter().enumerate() {
        if a.is_ascii() {
            mark(TRIGRAMS + PAIRS + a as usize);
            if let Some(&b) = raw.get(i + 1)
                && b.is_ascii()
            {
                mark(pair(a, b));
            }
        } else if (0xc2..=0xdf).contains(&a) {
            mark(pair(a, raw[i + 1]));
        }
    }
}

#[derive(Clone, Default)]
pub(in crate::app::workspace) struct Postings {
    blocks: Vec<Arc<[u64]>>,
}

fn trigrams(text: &str) -> impl Iterator<Item = usize> + '_ {
    text.as_bytes().windows(3).map(|chunk| {
        let key = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], 0]);
        (key.wrapping_mul(0x9e37_79b1) >> (32 - TRIGRAMS.ilog2())) as usize
    })
}

impl Postings {
    #[cfg(test)]
    pub(super) fn memory_bytes(&self) -> usize {
        self.blocks.capacity() * size_of::<Arc<[u64]>>()
            + self.blocks.len() * (SLOTS * size_of::<u64>() + 2 * size_of::<usize>())
    }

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
        let short = match term.as_bytes() {
            [a] => Some(TRIGRAMS + PAIRS + *a as usize),
            [a, b] => Some(pair(*a, *b)),
            _ => None,
        };
        if let Some(slot) = short {
            return self.blocks.iter().map(|block| block[slot]).collect();
        }
        // A bounded subset is sufficient for prefiltering a long pasted phrase.
        let mut mask = vec![u64::MAX; self.blocks.len()];
        // A diverse long document can saturate the trigram signature. The
        // independent pair mask still cheaply rejects unrelated Latin words.
        let pairs = term
            .as_bytes()
            .windows(2)
            .take(16)
            .filter(|p| p.is_ascii())
            .map(|p| pair(p[0], p[1]));
        for slot in pairs.chain(trigrams(term).take(64)) {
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
                &signature(if n % 64 == 0 { "图标 iconé" } else { "" }),
                false,
            );
        }
        for term in ["图", "图标", "icon", "i", "ic", "é"] {
            assert_eq!(index.candidates(term), [1, 1, 1]);
        }
        assert_eq!(index.candidates("zz"), [0; 3]);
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
