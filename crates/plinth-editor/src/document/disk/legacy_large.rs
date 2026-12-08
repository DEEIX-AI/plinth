//! Stream Chinese legacy encodings through a private on-disk UTF-8 backing file.

use std::io::{self, Read, Write};

use encoding_rs::{CoderResult, GB18030, GBK};
use plinth_backend::fs::Opened;

use super::{Encoding, LargeText, ReadProgress, UTF8_BOM};

type Codec = &'static encoding_rs::Encoding;

pub(super) fn supported(encoding: Encoding) -> Option<Codec> {
    match encoding {
        Encoding::Legacy(codec) if codec == GB18030 || codec == GBK => Some(codec),
        _ => None,
    }
}

pub(super) fn detect(opened: &mut Opened) -> io::Result<Option<Codec>> {
    const SAMPLE: usize = 64 << 10;
    let mut read = opened.reader()?;
    let mut chunk = vec![0; SAMPLE];
    let mut sample = Vec::with_capacity(SAMPLE);
    let mut eof = false;
    while sample.len() < SAMPLE {
        let n = read.read(&mut chunk)?;
        if n == 0 {
            eof = true;
            break;
        }
        let mut text = &chunk[..n];
        if sample.is_empty() {
            let Some(at) = text.iter().position(|b| !b.is_ascii()) else {
                continue;
            };
            text = &text[at..];
        }
        sample.extend_from_slice(&text[..(SAMPLE - sample.len()).min(text.len())]);
    }
    if sample.starts_with(&UTF8_BOM) || super::super::encoding::mostly_utf8(&sample) {
        return Ok(None);
    }
    let mut detector = chardetng::EncodingDetector::new();
    detector.feed(&sample, eof);
    let codec = detector.guess(None, false);
    Ok((codec == GBK || codec == GB18030).then_some(GB18030))
}

pub(super) fn decode(
    mut opened: Opened,
    codec: Codec,
    progress: Option<&ReadProgress>,
) -> io::Result<(LargeText, bool)> {
    let mut backing = plinth_backend::local::scratch_file()?;
    // LargeText hides the BOM. This keeps a leading U+FEFF from the decoded text intact.
    backing.write_all(&UTF8_BOM)?;
    let mut decoder = codec.new_decoder_without_bom_handling();
    let mut source = opened.reader()?;
    let mut input = vec![0; 64 << 10];
    let mut output = vec![0; 256 << 10];
    let mut damaged = false;
    loop {
        let n = source.read(&mut input)?;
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
    Ok((LargeText::open(backing)?, damaged))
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
