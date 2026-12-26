//! 按优先级列出推荐的本机和在线字族。每项包含匹配用的字族名或别名，以及建议场景与风格。
use std::collections::HashMap;
use std::sync::OnceLock;

use FontTag::*;
use serde::{Deserialize, Serialize};

/// 可人工校正的用途与风格。字符覆盖、字宽等事实不属于此集合。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FontTag {
    /// 界面。
    Interface,
    /// 正文阅读。
    Reading,
    /// 标题。
    Heading,
    /// 代码。
    Code,
    /// 终端。
    Terminal,
    /// 像素。
    Pixel,
    /// 手写。
    Hand,
    /// 圆体。
    Round,
    /// 书刊。
    Book,
    /// 几何。
    Geometric,
    /// 易辨。
    Legible,
}

/// 设置、私有字库及主题生成统一使用的字族索引键。
pub fn key(name: &str) -> String {
    name.to_ascii_lowercase().replace([' ', '-', '_'], "")
}

/// 推荐序号和对应字族的全部建议。
pub type Pick = (usize, &'static [FontTag]);

/// 按规范化后的字族名、译名与别名查找，优先使用首个精确命中。
pub fn find(names: &[String]) -> Option<Pick> {
    static INDEX: OnceLock<HashMap<String, Pick>> = OnceLock::new();
    let index = INDEX.get_or_init(|| {
        let mut index = HashMap::new();
        for (rank, &(names, tags)) in PICKS.iter().enumerate() {
            for name in names {
                index.entry(key(name)).or_insert((rank, tags));
            }
        }
        index
    });
    names.iter().find_map(|name| index.get(name).copied())
}

const PICKS: &[(&[&str], &[FontTag])] = &[
    (&["SF Pro"], &[Interface, Heading]),
    (&["Inter"], &[Interface, Reading]),
    (&["Geist", "Geist Sans"], &[Interface, Heading, Geometric]),
    (&["SN Pro"], &[Interface, Reading, Round]),
    (
        &["iA Writer Quattro V", "iA Writer Quattro"],
        &[Reading, Interface],
    ),
    (&["Avenir Next"], &[Heading, Interface, Geometric]),
    (&["Red Hat Text"], &[Reading, Interface]),
    (&["Nunito Sans"], &[Interface, Heading]),
    (&["IBM Plex Sans"], &[Interface, Reading]),
    (
        &["Atkinson Hyperlegible Next"],
        &[Reading, Interface, Legible],
    ),
    (&["New York"], &[Reading, Heading, Book]),
    (&["Georgia"], &[Reading, Heading, Book]),
    (&["Charter"], &[Reading, Book]),
    (&["Merriweather"], &[Reading, Heading, Book]),
    (&["Halant"], &[Reading, Heading, Book]),
    (&["Instrument Serif"], &[Heading]),
    (&["Fraunces"], &[Heading, Reading, Book]),
    (&["PT Serif"], &[Reading, Book]),
    (&["Roboto Serif"], &[Reading, Heading]),
    (&["Lora"], &[Reading, Heading, Book]),
    (&["Spectral"], &[Reading, Heading, Book]),
    (&["Bitter"], &[Heading, Reading]),
    (&["SF Mono"], &[Code, Terminal]),
    (&["Menlo"], &[Code, Terminal]),
    (&["Ioskeley Mono"], &[Code, Terminal]),
    (&["Monaco"], &[Code, Terminal]),
    (&["Paper Mono"], &[Interface, Code]),
    (&["Geist Mono"], &[Code, Interface]),
    (&["IBM Plex Mono"], &[Code, Terminal]),
    (&["Source Code Pro"], &[Code, Terminal]),
    (&["JetBrains Mono"], &[Code, Terminal]),
    (&["CommitMono", "Commit Mono"], &[Code, Terminal]),
    (&["Monaspace Neon Var", "Monaspace Neon"], &[Code, Terminal]),
    (&["Fira Code"], &[Code]),
    (&["Cascadia Code"], &[Code, Terminal]),
    (&["Atkinson Hyperlegible Mono"], &[Code, Legible]),
    (&["蘋方-港", "PingFang HK"], &[Interface, Reading]),
    (&["更紗黑體 HC", "Sarasa Gothic HC"], &[Interface, Reading]),
    (&["蘋方-繁", "PingFang TC"], &[Interface, Reading]),
    (&["宋體-繁", "Songti TC"], &[Reading, Heading, Book]),
    (
        &["思源黑體 TC", "Source Han Sans TC"],
        &[Interface, Reading],
    ),
    (&["更紗黑體 TC", "Sarasa Gothic TC"], &[Interface, Reading]),
    (
        &["思源宋體 TC", "Source Han Serif TC"],
        &[Reading, Heading, Book],
    ),
    (
        &["霞鶩文楷 TC", "LXGW WenKai TC"],
        &[Reading, Heading, Hand],
    ),
    (&["苹方-简", "PingFang SC"], &[Interface, Reading]),
    (&["宋体-简", "Songti SC"], &[Reading, Heading, Book]),
    (&["思源黑体", "Source Han Sans SC"], &[Interface, Reading]),
    (&["更纱黑体 SC", "Sarasa Gothic SC"], &[Interface, Reading]),
    (
        &["思源宋体", "Source Han Serif SC"],
        &[Reading, Heading, Book],
    ),
    (
        &["霞鹜文楷 GB", "LXGW WenKai GB"],
        &[Reading, Heading, Hand],
    ),
    (
        &["ヒラギノ角ゴシック", "Hiragino Sans"],
        &[Interface, Reading],
    ),
    (
        &["ヒラギノ明朝", "Hiragino Mincho ProN"],
        &[Reading, Heading, Book],
    ),
    (
        &["ヒラギノ丸ゴ", "Hiragino Maru Gothic ProN"],
        &[Interface, Heading, Round],
    ),
    (
        &["源ノ角ゴシック", "Source Han Sans JP", "Source Han Sans"],
        &[Interface, Reading],
    ),
    (
        &["更紗ゴシック J", "Sarasa Gothic J"],
        &[Interface, Reading],
    ),
    (
        &["BIZ UDゴシック", "BIZ UDGothic"],
        &[Reading, Interface, Legible],
    ),
    (
        &["BIZ UDPゴシック", "BIZ UDPGothic"],
        &[Reading, Interface, Legible],
    ),
    (&["M PLUS 1"], &[Interface, Reading]),
    (&["IBM Plex Sans JP"], &[Interface, Reading]),
    (&["LINE Seed JP"], &[Interface, Reading, Geometric]),
    (
        &["源ノ明朝", "Source Han Serif JP", "Source Han Serif"],
        &[Reading, Heading, Book],
    ),
    (
        &["BIZ UD明朝", "BIZ UDMincho"],
        &[Reading, Heading, Legible],
    ),
    (
        &["BIZ UDP明朝", "BIZ UDPMincho"],
        &[Reading, Heading, Legible],
    ),
    (
        &["애플 SD 산돌고딕 Neo", "Apple SD Gothic Neo"],
        &[Interface, Reading],
    ),
    (&["애플명조", "AppleMyungjo"], &[Reading, Heading, Book]),
    (&["애플고딕", "AppleGothic"], &[Interface, Reading]),
    (
        &["프리텐다드", "Pretendard", "Pretendard Variable"],
        &[Interface, Reading],
    ),
    (
        &["Wanted Sans", "Wanted Sans Variable"],
        &[Interface, Reading],
    ),
    (
        &["본고딕", "Source Han Sans KR", "Source Han Sans K"],
        &[Interface, Reading],
    ),
    (&["사라사 고딕 K", "Sarasa Gothic K"], &[Interface, Reading]),
    (&["나눔고딕", "Nanum Gothic"], &[Reading, Interface]),
    (
        &["본명조", "Source Han Serif KR", "Source Han Serif K"],
        &[Reading, Heading, Book],
    ),
    (&["나눔명조", "Nanum Myeongjo"], &[Reading, Heading, Book]),
    (&["更紗黑體等寬 HC", "Sarasa Mono HC"], &[Code, Terminal]),
    (&["更紗黑體等寬 TC", "Sarasa Mono TC"], &[Code, Terminal]),
    (&["霞鶩文楷等寬 TC", "LXGW WenKai Mono TC"], &[Code, Hand]),
    (&["更纱黑体等宽 SC", "Sarasa Mono SC"], &[Code, Terminal]),
    (&["霞鹜文楷等宽 GB", "LXGW WenKai Mono GB"], &[Code, Hand]),
    (&["更紗ゴシック等幅 J", "Sarasa Mono J"], &[Code, Terminal]),
    (&["M PLUS 1 Code"], &[Code]),
    (&["HackGen"], &[Code, Terminal]),
    (&["Monoplex KR"], &[Code, Terminal]),
    (&["UDEV ゴシック", "UDEV Gothic"], &[Code, Terminal]),
    (&["PlemolJP"], &[Code, Terminal]),
    (&["D2Coding"], &[Code, Terminal, Legible]),
    (&["사라사 고딕 등폭 K", "Sarasa Mono K"], &[Code, Terminal]),
    (
        &[
            "缝合像素 12px · 比例",
            "Fusion Pixel 12px Proportional",
            "Fusion Pixel 12px Prop zh-Hans",
        ],
        &[Heading, Pixel],
    ),
    (
        &[
            "缝合像素 12px · 等宽",
            "Fusion Pixel 12px Monospaced",
            "Fusion Pixel 12px Mono zh-Hans",
        ],
        &[Heading, Code, Pixel],
    ),
    (&["Open Sans"], &[Interface, Reading]),
    (&["Source Sans 3"], &[Interface, Reading]),
    (&["Noto Sans"], &[Interface, Reading]),
    (&["Lato"], &[Interface, Reading]),
    (&["Work Sans"], &[Interface, Reading]),
    (&["Manrope"], &[Interface, Reading]),
    (&["Figtree"], &[Interface, Reading]),
    (&["Libre Franklin"], &[Interface, Reading]),
    (&["Rubik"], &[Interface, Reading]),
    (&["Outfit"], &[Heading, Interface, Geometric]),
    (&["DM Sans"], &[Interface, Reading]),
    (&["Public Sans"], &[Interface, Reading]),
    (&["Plus Jakarta Sans"], &[Heading, Interface, Geometric]),
    (&["Space Grotesk"], &[Heading, Interface, Geometric]),
    (&["PT Sans"], &[Interface, Reading]),
    (&["Comfortaa"], &[Reading, Heading, Round]),
    (&["Urbanist"], &[Heading, Interface, Geometric]),
    (&["Exo 2"], &[Heading, Interface, Geometric]),
    (&["Commissioner"], &[Interface, Reading]),
    (&["Golos Text"], &[Interface, Reading]),
    (&["Mulish"], &[Interface, Reading]),
    (&["Recursive"], &[Interface, Reading]),
    (&["Instrument Sans"], &[Interface, Reading]),
    (&["Onest"], &[Interface, Reading]),
    (&["Source Serif 4"], &[Reading, Heading, Book]),
    (&["Noto Serif"], &[Reading, Heading, Book]),
    (&["EB Garamond"], &[Reading, Heading, Book]),
    (&["Crimson Pro"], &[Reading, Heading, Book]),
    (&["Literata"], &[Reading, Heading, Book]),
    (&["Libre Baskerville"], &[Reading, Heading, Book]),
    (&["Vollkorn"], &[Reading, Heading, Book]),
    (&["Alegreya"], &[Reading, Heading, Book]),
    (&["Crimson Text"], &[Reading, Heading, Book]),
    (&["Bodoni Moda"], &[Heading]),
    (&["Cormorant Garamond"], &[Reading, Heading, Book]),
    (&["Spectral SC"], &[Heading]),
    (&["Gentium Plus"], &[Reading, Heading, Book]),
    (&["Charis SIL"], &[Reading, Heading, Book]),
    (&["Brygada 1918"], &[Reading, Heading, Book]),
    (&["Newsreader"], &[Reading, Heading, Book]),
    (&["Old Standard TT"], &[Reading, Heading, Book]),
    (&["Zilla Slab"], &[Reading, Heading, Book]),
    (&["STIX Two Text"], &[Reading, Heading, Book]),
    (&["Roboto Mono"], &[Code, Terminal]),
    (&["Noto Sans Mono"], &[Code, Terminal]),
    (&["Inconsolata"], &[Code, Terminal, Legible]),
    (&["Anonymous Pro"], &[Code, Terminal]),
    (&["Space Mono"], &[Code, Terminal]),
    (&["Overpass Mono"], &[Code, Terminal]),
    (&["Martian Mono"], &[Code, Terminal]),
    (&["Victor Mono"], &[Code, Terminal]),
    (&["DM Mono"], &[Code, Terminal]),
    (&["Red Hat Mono"], &[Code, Terminal]),
    (&["Cutive Mono"], &[Reading, Heading, Book]),
    (&["Cousine"], &[Code, Terminal]),
    (&["Intel One Mono"], &[Code, Terminal, Legible]),
    (&["ZCOOL QingKe HuangYou", "站酷庆科黄油体"], &[Heading]),
    (&["ZCOOL KuaiLe", "站酷快乐体"], &[Heading]),
    (&["Ma Shan Zheng", "马善政楷体"], &[Heading, Hand]),
    (&["ZCOOL XiaoWei", "站酷小薇体"], &[Heading]),
    (&["Smiley Sans", "得意黑"], &[Heading]),
    (&["Zhi Mang Xing", "志莽行书"], &[Heading, Hand]),
    (&["Noto Sans TC"], &[Interface, Reading]),
    (&["Zen Maru Gothic"], &[Reading, Heading, Round]),
    (&["Noto Serif TC"], &[Reading, Heading, Book]),
    (&["Iansui", "芫荽"], &[Heading, Hand]),
    (&["Noto Sans HK"], &[Interface, Reading]),
    (&["Noto Serif HK"], &[Reading, Heading, Book]),
    (&["Zen Kaku Gothic New"], &[Interface, Reading]),
    (&["M PLUS 1p"], &[Interface, Reading]),
    (&["Shippori Mincho"], &[Reading, Heading, Book]),
    (&["Zen Old Mincho"], &[Reading, Heading, Book]),
    (&["Kaisei Decol"], &[Heading]),
    (&["Klee One"], &[Heading, Hand]),
    (&["Gowun Dodum"], &[Interface, Reading]),
    (&["Black Han Sans"], &[Heading]),
    (&["Nanum Pen", "Nanum Pen Script"], &[Heading, Hand]),
    (&["Gowun Batang"], &[Reading, Heading, Book]),
    (
        &["NanumGothicCoding", "나눔고딕코딩", "Nanum Gothic Coding"],
        &[Code, Terminal],
    ),
    (
        &[
            "Helvetica Neue",
            "Segoe UI",
            "Microsoft YaHei",
            "Hiragino Sans GB",
            "Source Han Sans CN",
            "Noto Sans CJK SC",
            "Noto Sans SC",
            "Noto Sans CJK TC",
            "Noto Sans CJK JP",
            "Noto Sans CJK KR",
            "Roboto",
            "DejaVu Sans",
            "Liberation Sans",
        ],
        &[Interface, Reading],
    ),
    (
        &[
            "Source Han Serif CN",
            "Noto Serif CJK SC",
            "Noto Serif SC",
            "Noto Serif CJK TC",
            "Noto Serif CJK JP",
            "Noto Serif CJK KR",
            "Baskerville",
            "Iowan Old Style",
            "Palatino",
            "Playfair Display",
            "DejaVu Serif",
            "Liberation Serif",
        ],
        &[Reading, Heading, Book],
    ),
    (&["LXGW WenKai", "霞鹜文楷"], &[Reading, Heading, Hand]),
    (
        &[
            "Consolas",
            "Cascadia Mono",
            "Maple Mono",
            "MonoLisa",
            "Hack",
            "Sarasa Term SC",
            "Iosevka",
            "DejaVu Sans Mono",
            "Liberation Mono",
        ],
        &[Code, Terminal],
    ),
    (
        &["Departure Mono", "DepartureMono-Regular"],
        &[Code, Pixel, Heading, Terminal],
    ),
    (
        &[
            "Press Start 2P",
            "Silkscreen",
            "Tiny5",
            "Jersey 10",
            "VT323",
            "DotGothic16",
        ],
        &[Heading, Pixel],
    ),
    (
        &["Galmuri11", "Galmuri9", "Galmuri14", "Fusion Pixel"],
        &[Heading, Pixel],
    ),
    (&["Silver", "Zpix", "Ark Pixel"], &[Heading, Pixel]),
    (
        &[
            "SF Pro Rounded",
            "Yuanti SC",
            "Yuanti TC",
            "圆体-简",
            "圓體-繁",
        ],
        &[Interface, Heading, Round],
    ),
    (
        &[
            "Futura",
            "Century Gothic",
            "Avenir",
            "Montserrat",
            "Poppins",
        ],
        &[Heading, Geometric],
    ),
];
