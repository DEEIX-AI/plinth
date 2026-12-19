//! 浏览器 Wasm 演练场内置示例工作区：按界面语言加载中文（`docs/public/example-zh/`）
//! 或英文（`docs/public/example/`）同源音乐与声学工作区，并共享同一份 `.assets/` 图像与矢量素材。

/// 在内存虚拟文件系统中写入对应语言版本的同源示例工作区，
/// 返回 `(workspace_root, initial_file_path)`。`initial_file_path` 为空时直接进入纸页卡片主页。
pub fn seed_demo_workspace(locale: &str) -> (&'static str, &'static str) {
    let zh = locale.starts_with("zh");
    let root = if zh {
        "/声音与声学工作台"
    } else {
        "/Sound & Acoustics Lab"
    };
    plinth_backend::vfs::reset();

    let folders: &[&str] = if zh {
        &[
            "声学与波谱",
            "设备与录音史",
            "乐理与和声",
            "合成器与 DSP",
            ".assets",
        ]
    } else {
        &[
            "Acoustics",
            "Gear History",
            "Music Theory",
            "Synthesis DSP",
            ".assets",
        ]
    };

    plinth_backend::vfs::seed_dir(root);
    for folder in folders {
        plinth_backend::vfs::seed_dir(format!("{root}/{folder}"));
    }

    let files: &[(&str, &[u8])] = if zh {
        &[
            (
                "采样定理、量化噪声与混叠.md",
                include_bytes!("../../../docs/public/example-zh/采样定理、量化噪声与混叠.md"),
            ),
            (
                "泛音列、纯律与十二平均律.md",
                include_bytes!("../../../docs/public/example-zh/泛音列、纯律与十二平均律.md"),
            ),
            (
                "studio-rig-routing.json",
                include_bytes!("../../../docs/public/example-zh/studio-rig-routing.json"),
            ),
            (
                "acoustic-room-sweep.csv",
                include_bytes!("../../../docs/public/example-zh/acoustic-room-sweep.csv"),
            ),
            (
                "声学与波谱/房间三维驻波与小空间声学治理.md",
                include_bytes!(
                    "../../../docs/public/example-zh/声学与波谱/房间三维驻波与小空间声学治理.md"
                ),
            ),
            (
                "声学与波谱/STFT 与语谱图窗函数.md",
                include_bytes!("../../../docs/public/example-zh/声学与波谱/STFT 与语谱图窗函数.md"),
            ),
            (
                "声学与波谱/响度标准与 LUFS 演进.md",
                include_bytes!(
                    "../../../docs/public/example-zh/声学与波谱/响度标准与 LUFS 演进.md"
                ),
            ),
            (
                "设备与录音史/百年话筒与换能器演进史.md",
                include_bytes!(
                    "../../../docs/public/example-zh/设备与录音史/百年话筒与换能器演进史.md"
                ),
            ),
            (
                "设备与录音史/模拟磁带饱和与变压器染色.md",
                include_bytes!(
                    "../../../docs/public/example-zh/设备与录音史/模拟磁带饱和与变压器染色.md"
                ),
            ),
            (
                "设备与录音史/话放阻抗与近场监听校准.md",
                include_bytes!(
                    "../../../docs/public/example-zh/设备与录音史/话放阻抗与近场监听校准.md"
                ),
            ),
            (
                "设备与录音史/historic-gear-catalog.csv",
                include_bytes!(
                    "../../../docs/public/example-zh/设备与录音史/historic-gear-catalog.csv"
                ),
            ),
            (
                "乐理与和声/为什么大七和弦听起来松弛.md",
                include_bytes!(
                    "../../../docs/public/example-zh/乐理与和声/为什么大七和弦听起来松弛.md"
                ),
            ),
            (
                "乐理与和声/中古调式与模态互换.md",
                include_bytes!("../../../docs/public/example-zh/乐理与和声/中古调式与模态互换.md"),
            ),
            (
                "乐理与和声/微时差、Swing 与律动物理.md",
                include_bytes!(
                    "../../../docs/public/example-zh/乐理与和声/微时差、Swing 与律动物理.md"
                ),
            ),
            (
                "乐理与和声/instrument-frequency-atlas.csv",
                include_bytes!(
                    "../../../docs/public/example-zh/乐理与和声/instrument-frequency-atlas.csv"
                ),
            ),
            (
                "合成器与 DSP/用 Rust 实现零分配双二阶滤波器.md",
                include_bytes!(
                    "../../../docs/public/example-zh/合成器与 DSP/用 Rust 实现零分配双二阶滤波器.md"
                ),
            ),
            (
                "合成器与 DSP/减法、FM 与波表合成机制.md",
                include_bytes!(
                    "../../../docs/public/example-zh/合成器与 DSP/减法、FM 与波表合成机制.md"
                ),
            ),
            (
                "合成器与 DSP/synth-patch-bank.json",
                include_bytes!(
                    "../../../docs/public/example-zh/合成器与 DSP/synth-patch-bank.json"
                ),
            ),
        ]
    } else {
        &[
            (
                "Sampling, Nyquist & Aliasing.md",
                include_bytes!("../../../docs/public/example/Sampling, Nyquist & Aliasing.md"),
            ),
            (
                "Harmonic Series & Temperament.md",
                include_bytes!("../../../docs/public/example/Harmonic Series & Temperament.md"),
            ),
            (
                "studio-rig-routing.json",
                include_bytes!("../../../docs/public/example/studio-rig-routing.json"),
            ),
            (
                "acoustic-room-sweep.csv",
                include_bytes!("../../../docs/public/example/acoustic-room-sweep.csv"),
            ),
            (
                "Acoustics/房间三维驻波与小空间声学治理.md",
                include_bytes!(
                    "../../../docs/public/example/Acoustics/房间三维驻波与小空间声学治理.md"
                ),
            ),
            (
                "Acoustics/STFT & Window Functions.md",
                include_bytes!("../../../docs/public/example/Acoustics/STFT & Window Functions.md"),
            ),
            (
                "Acoustics/Loudness Standards & LUFS.md",
                include_bytes!(
                    "../../../docs/public/example/Acoustics/Loudness Standards & LUFS.md"
                ),
            ),
            (
                "Gear History/Century of Microphones & Transducers.md",
                include_bytes!(
                    "../../../docs/public/example/Gear History/Century of Microphones & Transducers.md"
                ),
            ),
            (
                "Gear History/Analog Tape Saturation & Transformers.md",
                include_bytes!(
                    "../../../docs/public/example/Gear History/Analog Tape Saturation & Transformers.md"
                ),
            ),
            (
                "Gear History/Preamp Impedance & Nearfield Monitoring.md",
                include_bytes!(
                    "../../../docs/public/example/Gear History/Preamp Impedance & Nearfield Monitoring.md"
                ),
            ),
            (
                "Gear History/historic-gear-catalog.csv",
                include_bytes!(
                    "../../../docs/public/example/Gear History/historic-gear-catalog.csv"
                ),
            ),
            (
                "Music Theory/为什么大七和弦听起来松弛.md",
                include_bytes!(
                    "../../../docs/public/example/Music Theory/为什么大七和弦听起来松弛.md"
                ),
            ),
            (
                "Music Theory/Church Modes & Modal Interchange.md",
                include_bytes!(
                    "../../../docs/public/example/Music Theory/Church Modes & Modal Interchange.md"
                ),
            ),
            (
                "Music Theory/Microtiming, Swing & Groove.md",
                include_bytes!(
                    "../../../docs/public/example/Music Theory/Microtiming, Swing & Groove.md"
                ),
            ),
            (
                "Music Theory/instrument-frequency-atlas.csv",
                include_bytes!(
                    "../../../docs/public/example/Music Theory/instrument-frequency-atlas.csv"
                ),
            ),
            (
                "Synthesis DSP/Zero-Allocation Biquad Filter in Rust.md",
                include_bytes!(
                    "../../../docs/public/example/Synthesis DSP/Zero-Allocation Biquad Filter in Rust.md"
                ),
            ),
            (
                "Synthesis DSP/Subtractive, FM & Wavetable Synthesis.md",
                include_bytes!(
                    "../../../docs/public/example/Synthesis DSP/Subtractive, FM & Wavetable Synthesis.md"
                ),
            ),
            (
                "Synthesis DSP/synth-patch-bank.json",
                include_bytes!("../../../docs/public/example/Synthesis DSP/synth-patch-bank.json"),
            ),
        ]
    };

    for (rel, bytes) in files {
        plinth_backend::vfs::seed_file(format!("{root}/{rel}"), bytes);
    }

    let shared_assets: &[(&str, &[u8])] = &[
        (
            "harmonic-series-plate.webp",
            include_bytes!("../../../docs/public/example/.assets/harmonic-series-plate.webp"),
        ),
        (
            "vintage-condenser-plate.webp",
            include_bytes!("../../../docs/public/example/.assets/vintage-condenser-plate.webp"),
        ),
        (
            "overtone-spectrum.svg",
            include_bytes!("../../../docs/public/example/.assets/overtone-spectrum.svg"),
        ),
        (
            "mic-polar-patterns.svg",
            include_bytes!("../../../docs/public/example/.assets/mic-polar-patterns.svg"),
        ),
        (
            "room-response-curve.svg",
            include_bytes!("../../../docs/public/example/.assets/room-response-curve.svg"),
        ),
    ];

    for (name, bytes) in shared_assets {
        plinth_backend::vfs::seed_file(format!("{root}/.assets/{name}"), bytes);
    }

    (root, "")
}
