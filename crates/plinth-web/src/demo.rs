//! 浏览器演练场的双语工作区。两种语言共用插图，虚拟工作区只装入当前语言。
use std::borrow::Cow;

macro_rules! notebook {
    ($lang:literal, $($name:literal),+ $(,)?) => {
        &[$(($name, include_str!(concat!("../assets/", $lang, "/", $name)))),+]
    };
}

const EN: &[(&str, &str)] = notebook!(
    "en",
    "Sampling, Nyquist & Aliasing.md",
    "Harmonic Series & Temperament.md",
    "studio-rig-routing.json",
    "acoustic-room-sweep.csv",
    "Acoustics/房间三维驻波与小空间声学治理.md",
    "Acoustics/STFT & Window Functions.md",
    "Acoustics/Loudness Standards & LUFS.md",
    "Gear History/Century of Microphones & Transducers.md",
    "Gear History/Analog Tape Saturation & Transformers.md",
    "Gear History/Preamp Impedance & Nearfield Monitoring.md",
    "Gear History/historic-gear-catalog.csv",
    "Music Theory/为什么大七和弦听起来松弛.md",
    "Music Theory/Church Modes & Modal Interchange.md",
    "Music Theory/Microtiming, Swing & Groove.md",
    "Music Theory/instrument-frequency-atlas.csv",
    "Synthesis DSP/Zero-Allocation Biquad Filter in Rust.md",
    "Synthesis DSP/Subtractive, FM & Wavetable Synthesis.md",
    "Synthesis DSP/synth-patch-bank.json",
);
const ZH: &[(&str, &str)] = notebook!(
    "zh-CN",
    "采样定理、量化噪声与混叠.md",
    "泛音列、纯律与十二平均律.md",
    "studio-rig-routing.json",
    "acoustic-room-sweep.csv",
    "声学与波谱/房间三维驻波与小空间声学治理.md",
    "声学与波谱/STFT 与语谱图窗函数.md",
    "声学与波谱/响度标准与 LUFS 演进.md",
    "设备与录音史/百年话筒与换能器演进史.md",
    "设备与录音史/模拟磁带饱和与变压器染色.md",
    "设备与录音史/话放阻抗与近场监听校准.md",
    "设备与录音史/historic-gear-catalog.csv",
    "乐理与和声/为什么大七和弦听起来松弛.md",
    "乐理与和声/中古调式与模态互换.md",
    "乐理与和声/微时差、Swing 与律动物理.md",
    "乐理与和声/instrument-frequency-atlas.csv",
    "合成器与 DSP/用 Rust 实现零分配双二阶滤波器.md",
    "合成器与 DSP/减法、FM 与波表合成机制.md",
    "合成器与 DSP/synth-patch-bank.json",
);
const IMAGES: &[(&str, &[u8])] = &[
    (
        "harmonic-series-plate.webp",
        include_bytes!("../assets/shared/harmonic-series-plate.webp"),
    ),
    (
        "vintage-condenser-plate.webp",
        include_bytes!("../assets/shared/vintage-condenser-plate.webp"),
    ),
    (
        "overtone-spectrum.svg",
        include_bytes!("../assets/shared/overtone-spectrum.svg"),
    ),
    (
        "mic-polar-patterns.svg",
        include_bytes!("../assets/shared/mic-polar-patterns.svg"),
    ),
    (
        "room-response-curve.svg",
        include_bytes!("../assets/shared/room-response-curve.svg"),
    ),
];

// 仓库中两本笔记都引用同级的 shared/。浏览器里保留原来的 .assets/ 和相对路径。
fn workspace_text(source: &str) -> Cow<'_, str> {
    if source.contains("../shared/") {
        Cow::Owned(source.replace("../shared/", ".assets/"))
    } else {
        Cow::Borrowed(source)
    }
}

/// 返回工作区根目录与初始文件。空文件名表示从纸页卡片主页打开。
pub fn seed_demo_workspace(locale: &str) -> (&'static str, &'static str) {
    let (root, files) = if locale.starts_with("zh") {
        ("/声音与声学工作台", ZH)
    } else {
        ("/Sound & Acoustics Lab", EN)
    };
    plinth_backend::vfs::reset();
    for &(name, source) in files {
        plinth_backend::vfs::seed_file(format!("{root}/{name}"), workspace_text(source).as_bytes());
    }
    for &(name, bytes) in IMAGES {
        plinth_backend::vfs::seed_file(format!("{root}/.assets/{name}"), bytes);
    }
    (root, "")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn both_notebooks_resolve_the_same_images_inside_the_workspace() {
        let images: BTreeSet<_> = IMAGES.iter().map(|&(name, _)| name.to_owned()).collect();
        for files in [EN, ZH] {
            let mut used = BTreeSet::new();
            for &(name, source) in files {
                let text = workspace_text(source);
                let parent = "../".repeat(name.matches('/').count());
                for tail in text.split("](").skip(1) {
                    let Some((path, _)) = tail.split_once(')') else {
                        continue;
                    };
                    if path.ends_with(".svg") || path.ends_with(".webp") {
                        let file = path
                            .strip_prefix(&format!("{parent}.assets/"))
                            .unwrap_or_else(|| panic!("{name}: {path}"));
                        used.insert(file.to_owned());
                    }
                }
            }
            assert_eq!(used, images);
        }
    }
}
