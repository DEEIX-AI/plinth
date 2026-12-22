//! Stream Chinese legacy encodings through a private on-disk UTF-8 backing file.

use std::io::{self, Read, Write};

use encoding_rs::{CoderResult, GB18030, GBK};
use plinth_backend::fs::Opened;

use super::{Encoding, FileRevision, LargeText, ReadProgress, UTF8_BOM};
use sha2::{Digest, Sha256};

type Codec = &'static encoding_rs::Encoding;

pub(super) fn supported(encoding: Encoding) -> Option<Codec> {
    match encoding {
        Encoding::Legacy(codec) if codec == GB18030 || codec == GBK => Some(codec),
        _ => None,
    }
}

pub(super) fn decode(
    mut opened: Opened,
    codec: Codec,
    progress: Option<&ReadProgress>,
) -> io::Result<(LargeText, bool, FileRevision)> {
    let mut backing = plinth_backend::local::scratch_file()?;
    // LargeText hides the BOM. This keeps a leading U+FEFF from the decoded text intact.
    backing.write_all(&UTF8_BOM)?;
    let mut decoder = codec.new_decoder_without_bom_handling();
    let mut source = opened.reader()?;
    let mut input = vec![0; 64 << 10];
    let mut output = vec![0; 256 << 10];
    let mut damaged = false;
    let mut original = Sha256::new();
    loop {
        let n = source.read(&mut input)?;
        original.update(&input[..n]);
        if let Some(progress) = progress {
            progress.add(n as u64);
        }
        let mut tail = &input[..n];
        loop {
            let (status, consumed, written, errors) =
                decoder.decode_to_utf8(tail, &mut output, n == 0);
            damaged |= errors;
            backing.write_all(&output[..written])?;
            if status == CoderResult::InputEmpty {
                break;
            }
            tail = &tail[consumed..];
        }
        if n == 0 {
            break;
        }
    }
    drop(source);
    let initial = (opened.metadata.len, opened.metadata.modified);
    let found = opened.into_handle().metadata()?;
    if initial != (found.len, found.modified) {
        return Err(io::Error::other(plinth_i18n::t!("editor-original-changed")));
    }
    Ok((
        LargeText::open(backing)?,
        damaged,
        FileRevision::from_digest(original),
    ))
}

pub(super) fn encode(sink: &mut dyn Write, codec: Codec, chunk: &[u8]) -> io::Result<()> {
    let text = std::str::from_utf8(chunk).map_err(io::Error::other)?;
    let (bytes, _, damaged) = codec.encode(text);
    if damaged {
        let encoding = Encoding::Legacy(codec).label();
        let char = text
            .chars()
            .find(|&c| codec.encode(&c.to_string()).2)
            .unwrap_or('�')
            .to_string();
        return Err(io::Error::other(plinth_i18n::t!(
            "editor-encoding-unencodable",
            char = char,
            encoding = encoding
        )));
    }
    sink.write_all(&bytes)
}
