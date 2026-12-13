//! 字符的 Unicode 属性：用于判定复杂脚本、组合附加符号、对称镜像与字形整形路由。

use harfrust::Script;
use unicode_properties::{GeneralCategory, UnicodeGeneralCategory};

/// 返回字符 `c` 所属的 Unicode 脚本；多脚本共用或继承时为 Common / Inherited。
pub(crate) fn script(c: char) -> Script {
    harfrust::unicode::script(c as u32)
}

/// 返回脚本 `script` 是否需要经由字形整形引擎处理（连写、重排、叠合等）。
pub(crate) fn is_complex(script: Script) -> bool {
    matches!(
        script,
        Script::ADLAM
            | Script::AHOM
            | Script::ARABIC
            | Script::BALINESE
            | Script::BATAK
            | Script::BENGALI
            | Script::BERIA_ERFE
            | Script::BHAIKSUKI
            | Script::BRAHMI
            | Script::BUGINESE
            | Script::BUHID
            | Script::CHAKMA
            | Script::CHAM
            | Script::CHORASMIAN
            | Script::CYPRO_MINOAN
            | Script::DEVANAGARI
            | Script::DIVES_AKURU
            | Script::DOGRA
            | Script::DUPLOYAN
            | Script::EGYPTIAN_HIEROGLYPHS
            | Script::ELYMAIC
            | Script::GARAY
            | Script::GRANTHA
            | Script::GUJARATI
            | Script::GUNJALA_GONDI
            | Script::GURMUKHI
            | Script::GURUNG_KHEMA
            | Script::HANIFI_ROHINGYA
            | Script::HANGUL
            | Script::HANUNOO
            | Script::HEBREW
            | Script::JAVANESE
            | Script::JURCHEN
            | Script::KAITHI
            | Script::KANNADA
            | Script::KAWI
            | Script::KAYAH_LI
            | Script::KHAROSHTHI
            | Script::KHITAN_SMALL_SCRIPT
            | Script::KHMER
            | Script::KHOJKI
            | Script::KHUDAWADI
            | Script::KIRAT_RAI
            | Script::LAO
            | Script::LEPCHA
            | Script::LIMBU
            | Script::MAHAJANI
            | Script::MAKASAR
            | Script::MALAYALAM
            | Script::MANDAIC
            | Script::MANICHAEAN
            | Script::MARCHEN
            | Script::MASARAM_GONDI
            | Script::MEDEFAIDRIN
            | Script::MEETEI_MAYEK
            | Script::MIAO
            | Script::MODI
            | Script::MONGOLIAN
            | Script::MULTANI
            | Script::MYANMAR
            | Script::NAG_MUNDARI
            | Script::NANDINAGARI
            | Script::NEWA
            | Script::NKO
            | Script::NYIAKENG_PUACHUE_HMONG
            | Script::OLD_SOGDIAN
            | Script::OLD_UYGHUR
            | Script::OL_ONAL
            | Script::ORIYA
            | Script::PAHAWH_HMONG
            | Script::PHAGS_PA
            | Script::PROTO_CUNEIFORM
            | Script::PSALTER_PAHLAVI
            | Script::REJANG
            | Script::SAURASHTRA
            | Script::SEAL
            | Script::SHARADA
            | Script::SIDDHAM
            | Script::SIDETIC
            | Script::SINHALA
            | Script::SOGDIAN
            | Script::SOYOMBO
            | Script::SUNDANESE
            | Script::SUNUWAR
            | Script::SYLOTI_NAGRI
            | Script::SYRIAC
            | Script::TAGALOG
            | Script::TAGBANWA
            | Script::TAI_LE
            | Script::TAI_THAM
            | Script::TAI_VIET
            | Script::TAI_YO
            | Script::TAKRI
            | Script::TAMIL
            | Script::TANGSA
            | Script::TELUGU
            | Script::THAI
            | Script::TIBETAN
            | Script::TIFINAGH
            | Script::TIRHUTA
            | Script::TODHRI
            | Script::TOLONG_SIKI
            | Script::TOTO
            | Script::TULU_TIGALARI
            | Script::VITHKUQI
            | Script::WANCHO
            | Script::YEZIDI
            | Script::ZANABAZAR_SQUARE
    )
}

/// 字符 `c` 是否为组合附加符号（不占位记号、占位组合记号或包围记号）。
pub(crate) fn is_mark(c: char) -> bool {
    matches!(
        c.general_category(),
        GeneralCategory::NonspacingMark
            | GeneralCategory::SpacingMark
            | GeneralCategory::EnclosingMark
    )
}

/// 字符 `c` 是否为字母（含表意文字）或十进制数字。
pub(crate) fn is_letter_or_digit(c: char) -> bool {
    matches!(
        c.general_category(),
        GeneralCategory::LowercaseLetter
            | GeneralCategory::ModifierLetter
            | GeneralCategory::OtherLetter
            | GeneralCategory::TitlecaseLetter
            | GeneralCategory::UppercaseLetter
            | GeneralCategory::DecimalNumber
    )
}

/// 字符 `c` 是否属于中日韩符号、偏旁部首、假名或兼容形式区段。
pub(crate) fn in_cjk_block(c: char) -> bool {
    matches!(
        c as u32,
        0x2E80..=0x2EFF
            | 0x2F00..=0x2FDF
            | 0x2FF0..=0x2FFF
            | 0x3000..=0x30FF
            | 0x3190..=0x319F
            | 0x31C0..=0x31EF
            | 0x3200..=0x33FF
            | 0xFE10..=0xFE1F
            | 0xFE30..=0xFE6F
            | 0x1F200..=0x1F2FF
    )
}

/// 返回双向文本中括号、尖括号等镜像字符的配对字符；没有镜像时返回 `None`。
pub(crate) fn mirror(c: char) -> Option<char> {
    unicode_bidi_mirroring::get_mirrored(c)
}
