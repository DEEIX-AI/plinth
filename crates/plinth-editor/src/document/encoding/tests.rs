//! 编码识别与解码的测试：BOM、不带 BOM 的 UTF-16、合法与损坏的 UTF-8、按地区猜测旧编码、无法
//! 表示的字符。

use super::*;

#[test]
fn legacy_encoding_survives_a_character_cut_by_the_sample_limit() {
    let phrase = "中华人民共和国科技发展与你我有关这是一段普通的中文笔记";
    let input = format!("a{}", phrase.repeat(1500));
    let bytes = encode(&input, Encoding::Legacy(encoding_rs::GBK)).unwrap();

    let decoded = decode_in(&bytes, None);
    assert_eq!(decoded.encoding, Encoding::Legacy(encoding_rs::GB18030));
    assert_eq!(decoded.text, input);
}

#[test]
fn utf8_and_boms_are_recognized() {
    assert_eq!(decode(b"abc").encoding, Encoding::Utf8);
    assert!(matches!(decode(b"abc").text, Cow::Borrowed(_)));
    let bom = decode(b"\xEF\xBB\xBFabc");
    assert_eq!(
        (bom.encoding, bom.text.as_ref()),
        (Encoding::Utf8Bom, "abc")
    );

    let text = "中文 ok\n";
    for encoding in [Encoding::Utf16Le, Encoding::Utf16Be] {
        let bytes = encode(text, encoding).unwrap();
        assert!(plinth_search::text::utf16_bom(&bytes));
        let decoded = decode(&bytes);
        assert_eq!((decoded.encoding, decoded.text.as_ref()), (encoding, text));
    }
    // 不完整的 UTF-16：无法无损解码。
    assert!(decode(b"\xFF\xFEa").lossy());
}

#[test]
fn legacy_encodings_are_guessed_and_written_back() {
    let samples = [
        (
            "你好，世界。这是一段用来猜编码的中文，里面有足够多的汉字。\n",
            encoding_rs::GBK,
        ),
        (
            "這是一段繁體中文的文字，用來測試編碼的猜測是否正確。\n",
            encoding_rs::BIG5,
        ),
        (
            "これは日本語の文章です。エンコーディングを推測します。\n",
            encoding_rs::SHIFT_JIS,
        ),
        (
            "Ceci est un texte français avec des accents : é, è, à, ç.\n",
            encoding_rs::WINDOWS_1252,
        ),
    ];
    for (text, codec) in samples {
        let (bytes, _, errors) = codec.encode(text);
        assert!(!errors);
        let decoded = decode(&bytes);
        let Encoding::Legacy(guess) = decoded.encoding else {
            panic!("{text} 没认出来：{:?}", decoded.encoding);
        };
        assert_eq!(decoded.text, text, "{}", guess.name());
        // 写回后与原字节完全一致。
        assert_eq!(
            encode(&decoded.text, decoded.encoding).unwrap(),
            bytes.as_ref()
        );
    }
    assert_eq!(Encoding::Legacy(encoding_rs::GBK).label(), "GBK");
    assert_eq!(Encoding::Legacy(encoding_rs::BIG5).label(), "Big5");
    assert_eq!(
        Encoding::Legacy(encoding_rs::WINDOWS_1252).label(),
        "Windows 1252"
    );
}

#[test]
fn damaged_utf8_stays_utf8() {
    // 中文 UTF-8 文本中间有一个损坏的字节：仍按 UTF-8 处理，损坏的字节显示为 U+FFFD，
    // 不猜成其他编码。
    let mut bytes = "这是一段中文，中间坏了一个字节，其余都是正常的 UTF-8。"
        .as_bytes()
        .to_vec();
    bytes.insert(12, 0xFF);
    let decoded = decode(&bytes);
    assert!(decoded.lossy());
    assert!(decoded.text.starts_with("这是一段\u{fffd}中文"));
    // 只有一个非 ASCII 字节、没有合法的多字节字符：判为单字节编码。
    assert!(!decode(b"caf\xe9\n").lossy());
}
