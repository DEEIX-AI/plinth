//! 打字音效引擎：基于 `kira` 播放内置超轻量 `Holy Panda` 录音或本地 / 市场下载的
//! Mechvibes V1 / V2 机械键盘音效包。

#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod marketplace;

#[cfg(target_arch = "wasm32")]
pub(crate) mod marketplace {
    use std::path::{Path, PathBuf};

    /// 内置默认音效包标识。
    pub(crate) const BUILTIN_PACK_ID: &str = "holy-panda";
    /// Mechvibes 社区音效库地址。
    pub(crate) const MECHVIBES_HUB_URL: &str = "https://mechvibes.com/sound-packs";

    /// 音效市场轴体分类。
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    pub(crate) enum SoundCategory {
        #[default]
        All,
        Installed,
        Linear,
        Tactile,
        Clicky,
        Topre,
    }

    impl SoundCategory {
        pub(crate) const ALL: [Self; 6] = [
            Self::All,
            Self::Installed,
            Self::Linear,
            Self::Tactile,
            Self::Clicky,
            Self::Topre,
        ];
    }

    /// 市场中的远程音效包描述。
    #[derive(Debug, Clone, Copy)]
    pub(crate) struct CatalogPack {
        pub id: &'static str,
        pub title: &'static str,
        pub size_bytes: u64,
        pub category: SoundCategory,
        pub license: &'static str,
    }

    /// 市场预设目录（Web 预览中仅用于只读展示）。
    pub(crate) const MARKETPLACE_PACKS: &[CatalogPack] = &[];

    /// 本地已安装的音效包信息。
    #[derive(Debug, Clone)]
    pub(crate) struct InstalledPack {
        pub id: String,
        pub name: String,
        pub author: Option<String>,
        pub size_bytes: u64,
    }

    pub(crate) fn preview_cache_dir(_id: &str) -> Option<PathBuf> {
        None
    }

    pub(crate) fn scan_installed_packs() -> Vec<InstalledPack> {
        Vec::new()
    }

    pub(crate) fn download_marketplace_pack(_id: &str) -> Result<PathBuf, String> {
        Err("typing sound downloads are unavailable in web preview".to_string())
    }

    pub(crate) fn fetch_preview_pack(_id: &str) -> Result<PathBuf, String> {
        Err("typing sound previews are unavailable in web preview".to_string())
    }

    pub(crate) fn remove_installed_pack(_id: &str) -> Result<(), String> {
        Err("removing sound packs is unavailable in web preview".to_string())
    }
}

use std::path::Path;

use winit::event::ElementState;
use winit::keyboard::{Key, KeyCode, PhysicalKey};

/// 触发单次打字音效时使用的参数。
#[derive(Debug, Clone, Copy)]
#[cfg_attr(any(test, target_arch = "wasm32"), allow(dead_code))]
pub(crate) struct TypingSoundOptions<'a> {
    /// 音量百分比（`10..=100`）。
    pub volume: u8,
    /// 当前选用的音效包标识或本地目录路径（`None` 或 `"holy-panda"` 使用内置预设）。
    pub pack_dir: Option<&'a str>,
}

/// 同步到后台音频引擎的运行时打字音效配置，供原生输入钩子（如 macOS `keyDown:`）无锁访问窗口状态。
#[derive(Debug, Clone, Default)]
#[cfg_attr(any(test, target_arch = "wasm32"), allow(dead_code))]
pub(crate) struct TypingSoundRuntimeConfig {
    /// 是否启用打字音效。
    pub enabled: bool,
    /// 当前是否正在录制快捷键（录制期间暂停发声）。
    pub recording: bool,
    /// 音量百分比（`10..=100`）。
    pub volume: u8,
    /// 当前选用的音效包标识或本地目录路径。
    pub pack_dir: Option<String>,
}

/// 同步当前窗口的打字音效开关、音量与音效包配置。
pub(crate) fn sync_config(config: TypingSoundRuntimeConfig) {
    #[cfg(all(not(target_arch = "wasm32"), not(test)))]
    desktop::sync_config(config);

    #[cfg(any(target_arch = "wasm32", test))]
    {
        let _ = config;
    }
}

/// 使用已同步的运行时配置，在原生按键事件到达时立即播放打字音效。
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn play_active_key(state: ElementState, physical: PhysicalKey, repeat: bool) {
    #[cfg(all(not(target_arch = "wasm32"), not(test)))]
    desktop::play_active_key(state, physical, repeat);

    #[cfg(any(target_arch = "wasm32", test))]
    {
        let _ = (state, physical, repeat);
    }
}

/// 在按键按下或松开时播放打字音效。
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) fn play_key(
    opts: TypingSoundOptions<'_>,
    state: ElementState,
    physical: PhysicalKey,
    logical: &Key,
    repeat: bool,
) {
    #[cfg(all(not(target_arch = "wasm32"), not(test)))]
    desktop::play_key(opts, state, physical, logical, repeat);

    #[cfg(any(target_arch = "wasm32", test))]
    {
        let _ = (opts, state, physical, logical, repeat);
    }
}

/// 在后台播放一段自然的 5 键连续打字节奏（字符 + 空格 + 回车）供试听音效包。
pub(crate) fn play_cadence_preview(pack_spec: Option<&str>, volume: u8) {
    #[cfg(all(not(target_arch = "wasm32"), not(test)))]
    desktop::play_cadence_preview(pack_spec, volume);

    #[cfg(any(target_arch = "wasm32", test))]
    {
        let _ = (pack_spec, volume);
    }
}

/// 校验本地 Mechvibes 音效包目录结构与 `config.json` 是否有效。
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn validate_pack_dir(dir: &Path) -> Result<(), String> {
    #[cfg(not(target_arch = "wasm32"))]
    return desktop::validate_pack_dir(dir);

    #[cfg(target_arch = "wasm32")]
    {
        let _ = dir;
        Ok(())
    }
}

/// 将输入法组字字符近似映射到物理键位，供非 macOS 平台的组字回调使用。
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) fn keycode_from_char(ch: char) -> PhysicalKey {
    let code = match ch.to_ascii_lowercase() {
        'a' => KeyCode::KeyA,
        'b' => KeyCode::KeyB,
        'c' => KeyCode::KeyC,
        'd' => KeyCode::KeyD,
        'e' => KeyCode::KeyE,
        'f' => KeyCode::KeyF,
        'g' => KeyCode::KeyG,
        'h' => KeyCode::KeyH,
        'i' => KeyCode::KeyI,
        'j' => KeyCode::KeyJ,
        'k' => KeyCode::KeyK,
        'l' => KeyCode::KeyL,
        'm' => KeyCode::KeyM,
        'n' => KeyCode::KeyN,
        'o' => KeyCode::KeyO,
        'p' => KeyCode::KeyP,
        'q' => KeyCode::KeyQ,
        'r' => KeyCode::KeyR,
        's' => KeyCode::KeyS,
        't' => KeyCode::KeyT,
        'u' => KeyCode::KeyU,
        'v' => KeyCode::KeyV,
        'w' => KeyCode::KeyW,
        'x' => KeyCode::KeyX,
        'y' => KeyCode::KeyY,
        'z' => KeyCode::KeyZ,
        '0' => KeyCode::Digit0,
        '1' => KeyCode::Digit1,
        '2' => KeyCode::Digit2,
        '3' => KeyCode::Digit3,
        '4' => KeyCode::Digit4,
        '5' => KeyCode::Digit5,
        '6' => KeyCode::Digit6,
        '7' => KeyCode::Digit7,
        '8' => KeyCode::Digit8,
        '9' => KeyCode::Digit9,
        ' ' => KeyCode::Space,
        _ => KeyCode::KeyA,
    };
    PhysicalKey::Code(code)
}

#[cfg(not(target_arch = "wasm32"))]
#[allow(
    clippy::disallowed_methods,
    reason = "打字音效与本地 Mechvibes 音效包仅访问本机文件与本机音频设备"
)]
#[cfg_attr(test, allow(dead_code))]
mod desktop {
    use std::collections::{BTreeMap, HashMap};
    use std::io::Cursor;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::{Mutex, OnceLock};
    use std::time::{Duration, Instant};

    use kira::sound::static_sound::StaticSoundData;
    use kira::{
        AudioManager, AudioManagerSettings, Decibels, DefaultBackend, Panning, PlaybackRate,
    };
    use serde_json::Value;
    use winit::event::ElementState;
    use winit::keyboard::{Key, KeyCode, PhysicalKey};

    use super::marketplace;
    use super::{TypingSoundOptions, TypingSoundRuntimeConfig};

    const REPEAT_INTERVAL: Duration = Duration::from_millis(45);

    const HOLY_PANDA_FILES: &[(&str, &[u8])] = &[
        (
            "GENERIC_R0.mp3",
            include_bytes!("../../assets/sounds/holy-pandas/GENERIC_R0.mp3"),
        ),
        (
            "GENERIC_R1.mp3",
            include_bytes!("../../assets/sounds/holy-pandas/GENERIC_R1.mp3"),
        ),
        (
            "GENERIC_R2.mp3",
            include_bytes!("../../assets/sounds/holy-pandas/GENERIC_R2.mp3"),
        ),
        (
            "GENERIC_R3.mp3",
            include_bytes!("../../assets/sounds/holy-pandas/GENERIC_R3.mp3"),
        ),
        (
            "GENERIC_R4.mp3",
            include_bytes!("../../assets/sounds/holy-pandas/GENERIC_R4.mp3"),
        ),
        (
            "BACKSPACE.mp3",
            include_bytes!("../../assets/sounds/holy-pandas/BACKSPACE.mp3"),
        ),
        (
            "ENTER.mp3",
            include_bytes!("../../assets/sounds/holy-pandas/ENTER.mp3"),
        ),
        (
            "SPACE.mp3",
            include_bytes!("../../assets/sounds/holy-pandas/SPACE.mp3"),
        ),
        (
            "release/GENERIC.mp3",
            include_bytes!("../../assets/sounds/holy-pandas/release/GENERIC.mp3"),
        ),
        (
            "release/BACKSPACE.mp3",
            include_bytes!("../../assets/sounds/holy-pandas/release/BACKSPACE.mp3"),
        ),
        (
            "release/ENTER.mp3",
            include_bytes!("../../assets/sounds/holy-pandas/release/ENTER.mp3"),
        ),
        (
            "release/SPACE.mp3",
            include_bytes!("../../assets/sounds/holy-pandas/release/SPACE.mp3"),
        ),
    ];

    static ENGINE: OnceLock<Mutex<TypingAudioEngine>> = OnceLock::new();
    static PREVIEW_GEN: AtomicU64 = AtomicU64::new(0);

    fn engine() -> &'static Mutex<TypingAudioEngine> {
        ENGINE.get_or_init(|| Mutex::new(TypingAudioEngine::new()))
    }

    pub(super) fn sync_config(config: TypingSoundRuntimeConfig) {
        let Ok(mut guard) = engine().lock() else {
            return;
        };
        guard.runtime = config;
    }

    pub(super) fn play_active_key(state: ElementState, physical: PhysicalKey, repeat: bool) {
        let Ok(mut guard) = engine().lock() else {
            return;
        };
        if !guard.runtime.enabled || guard.runtime.recording {
            return;
        }
        let runtime = guard.runtime.clone();
        let opts = TypingSoundOptions {
            volume: runtime.volume,
            pack_dir: runtime.pack_dir.as_deref(),
        };
        guard.play_key(opts, state, physical, &Key::Character("a".into()), repeat);
    }

    #[cfg_attr(target_os = "macos", allow(dead_code))]
    pub(super) fn play_key(
        opts: TypingSoundOptions<'_>,
        state: ElementState,
        physical: PhysicalKey,
        logical: &Key,
        repeat: bool,
    ) {
        let Ok(mut guard) = engine().lock() else {
            return;
        };
        guard.play_key(opts, state, physical, logical, repeat);
    }

    pub(super) fn play_cadence_preview(pack_spec: Option<&str>, volume: u8) {
        let seq = PREVIEW_GEN.fetch_add(1, Ordering::Relaxed) + 1;
        let pack_spec = pack_spec.map(str::to_owned);
        let volume = volume.clamp(10, 100);
        std::thread::spawn(move || {
            let strokes = [
                (KeyCode::KeyH, 42_u64, 92_u64),
                (KeyCode::KeyE, 38, 86),
                (KeyCode::KeyL, 40, 95),
                (KeyCode::Space, 46, 118),
                (KeyCode::Enter, 48, 0),
            ];
            for (code, hold_ms, gap_ms) in strokes {
                if PREVIEW_GEN.load(Ordering::Relaxed) != seq {
                    return;
                }
                if let Ok(mut guard) = engine().lock() {
                    let opts = TypingSoundOptions {
                        volume,
                        pack_dir: pack_spec.as_deref(),
                    };
                    guard.play_key(
                        opts,
                        ElementState::Pressed,
                        PhysicalKey::Code(code),
                        &Key::Character("a".into()),
                        false,
                    );
                }
                std::thread::sleep(Duration::from_millis(hold_ms));
                if PREVIEW_GEN.load(Ordering::Relaxed) != seq {
                    return;
                }
                if let Ok(mut guard) = engine().lock() {
                    let opts = TypingSoundOptions {
                        volume,
                        pack_dir: pack_spec.as_deref(),
                    };
                    guard.play_key(
                        opts,
                        ElementState::Released,
                        PhysicalKey::Code(code),
                        &Key::Character("a".into()),
                        false,
                    );
                }
                if gap_ms > 0 {
                    std::thread::sleep(Duration::from_millis(gap_ms));
                }
            }
        });
    }

    pub(super) fn validate_pack_dir(dir: &Path) -> Result<(), String> {
        parse_pack_manifest(dir).map(|_| ())
    }

    struct TypingAudioEngine {
        manager: Option<AudioManager<DefaultBackend>>,
        audio_unavailable: bool,
        builtin_pack: Option<MechvibesPack>,
        custom_pack: Option<(PathBuf, MechvibesPack)>,
        runtime: TypingSoundRuntimeConfig,
        rng: u64,
        last_repeat_at: Option<Instant>,
    }

    impl TypingAudioEngine {
        fn new() -> Self {
            Self {
                manager: None,
                audio_unavailable: false,
                builtin_pack: None,
                custom_pack: None,
                runtime: TypingSoundRuntimeConfig::default(),
                rng: 0x9E37_79B9_7F4A_7C15,
                last_repeat_at: None,
            }
        }

        fn ensure_manager(&mut self) -> bool {
            if self.manager.is_some() {
                return true;
            }
            if self.audio_unavailable {
                return false;
            }
            match AudioManager::<DefaultBackend>::new(AudioManagerSettings::default()) {
                Ok(manager) => {
                    self.manager = Some(manager);
                    true
                }
                Err(_) => {
                    self.audio_unavailable = true;
                    false
                }
            }
        }

        fn next_u64(&mut self) -> u64 {
            self.rng ^= self.rng << 13;
            self.rng ^= self.rng >> 7;
            self.rng ^= self.rng << 17;
            self.rng
        }

        fn next_unit(&mut self) -> f32 {
            let bits = (self.next_u64() >> 40) as u32;
            bits as f32 / ((1_u32 << 24) as f32)
        }

        fn next_signed(&mut self) -> f32 {
            self.next_unit() * 2.0 - 1.0
        }

        fn play_key(
            &mut self,
            opts: TypingSoundOptions<'_>,
            state: ElementState,
            physical: PhysicalKey,
            _logical: &Key,
            repeat: bool,
        ) {
            let pressed = state == ElementState::Pressed;
            if pressed && repeat {
                let now = Instant::now();
                if self
                    .last_repeat_at
                    .is_some_and(|prev| now.duration_since(prev) < REPEAT_INTERVAL)
                {
                    return;
                }
                self.last_repeat_at = Some(now);
            }

            if !self.ensure_manager() {
                return;
            }

            let rng_idx = self.next_u64() as usize;
            let Some(sample) = self.resolve_sample(opts, pressed, physical, rng_idx) else {
                return;
            };

            let pitch_jitter = f64::from(self.next_signed() * 0.015);
            let vol_jitter = self.next_signed() * 0.8;
            let pan = key_panning(physical);

            let vol_norm = f32::from(opts.volume.clamp(10, 100)) / 100.0;
            let mut db = 20.0 * vol_norm.log10() + vol_jitter;
            if repeat {
                db -= 5.0;
            }

            let configured = sample
                .volume(Decibels(db))
                .playback_rate(PlaybackRate(1.0 + pitch_jitter))
                .panning(Panning(pan));

            if let Some(manager) = &mut self.manager {
                let _ = manager.play(configured);
            }
        }

        fn resolve_sample(
            &mut self,
            opts: TypingSoundOptions<'_>,
            pressed: bool,
            physical: PhysicalKey,
            rng_idx: usize,
        ) -> Option<StaticSoundData> {
            if let Some(dir) = marketplace::resolve_pack_dir(opts.pack_dir) {
                let needs_reload = self
                    .custom_pack
                    .as_ref()
                    .is_none_or(|(cached_dir, _)| *cached_dir != dir);
                if needs_reload {
                    self.custom_pack = MechvibesPack::load(&dir).ok().map(|pack| (dir, pack));
                }
                if let Some((_, pack)) = &self.custom_pack {
                    return pack.pick(physical, pressed, rng_idx);
                }
            }

            if self.builtin_pack.is_none()
                && let Ok(pack) = MechvibesPack::from_embedded_holy_pandas()
            {
                self.builtin_pack = Some(pack);
            }
            self.builtin_pack
                .as_ref()
                .and_then(|pack| pack.pick(physical, pressed, rng_idx))
        }
    }

    fn key_code_hash(code: KeyCode) -> usize {
        format!("{code:?}").bytes().fold(17_usize, |acc, b| {
            acc.wrapping_mul(31).wrapping_add(b as usize)
        })
    }

    /// 将标准 QWERTY 物理键位映射到柔和的立体声声像（`-0.18..=0.18`）。
    pub(super) fn key_panning(physical: PhysicalKey) -> f32 {
        let PhysicalKey::Code(code) = physical else {
            return 0.0;
        };
        let pan: f32 = match code {
            KeyCode::Escape
            | KeyCode::Backquote
            | KeyCode::Tab
            | KeyCode::CapsLock
            | KeyCode::ShiftLeft
            | KeyCode::ControlLeft
            | KeyCode::SuperLeft
            | KeyCode::Digit1
            | KeyCode::KeyQ
            | KeyCode::KeyA
            | KeyCode::KeyZ => -0.18,
            KeyCode::Digit2 | KeyCode::KeyW | KeyCode::KeyS | KeyCode::KeyX | KeyCode::AltLeft => {
                -0.13
            }
            KeyCode::Digit3 | KeyCode::KeyE | KeyCode::KeyD | KeyCode::KeyC => -0.08,
            KeyCode::Digit4
            | KeyCode::Digit5
            | KeyCode::KeyR
            | KeyCode::KeyT
            | KeyCode::KeyF
            | KeyCode::KeyV => -0.04,
            KeyCode::Digit6
            | KeyCode::KeyY
            | KeyCode::KeyG
            | KeyCode::KeyH
            | KeyCode::KeyB
            | KeyCode::KeyN
            | KeyCode::Space => 0.0,
            KeyCode::Digit7
            | KeyCode::Digit8
            | KeyCode::KeyU
            | KeyCode::KeyJ
            | KeyCode::KeyM
            | KeyCode::Comma => 0.06,
            KeyCode::Digit9
            | KeyCode::KeyI
            | KeyCode::KeyO
            | KeyCode::KeyK
            | KeyCode::KeyL
            | KeyCode::Period
            | KeyCode::Slash
            | KeyCode::AltRight => 0.12,
            KeyCode::Digit0
            | KeyCode::Minus
            | KeyCode::Equal
            | KeyCode::Backspace
            | KeyCode::KeyP
            | KeyCode::BracketLeft
            | KeyCode::BracketRight
            | KeyCode::Backslash
            | KeyCode::Semicolon
            | KeyCode::Quote
            | KeyCode::Enter
            | KeyCode::ShiftRight
            | KeyCode::ControlRight
            | KeyCode::SuperRight
            | KeyCode::ArrowLeft
            | KeyCode::ArrowDown
            | KeyCode::ArrowUp
            | KeyCode::ArrowRight
            | KeyCode::Delete
            | KeyCode::Home
            | KeyCode::End
            | KeyCode::PageUp
            | KeyCode::PageDown => 0.18,
            _ => 0.0,
        };
        pan.clamp(-0.18, 0.18)
    }

    enum PackSpec {
        V1Single {
            audio: PathBuf,
            defines: BTreeMap<String, (f64, f64)>,
        },
        V1Multi {
            generic_down: Vec<PathBuf>,
            generic_up: Vec<PathBuf>,
            defines_down: BTreeMap<String, PathBuf>,
            defines_up: BTreeMap<String, PathBuf>,
        },
        V2Single {
            audio: PathBuf,
            defines: BTreeMap<String, Vec<(f64, f64)>>,
        },
        V2Multi {
            defines: BTreeMap<String, Vec<PathBuf>>,
        },
    }

    fn parse_pack_manifest(dir: &Path) -> Result<PackSpec, String> {
        if !dir.is_dir() {
            return Err("sound pack folder does not exist".to_string());
        }
        let config_path = dir.join("config.json");
        let text = std::fs::read_to_string(&config_path)
            .map_err(|e| format!("failed to read config.json: {e}"))?;
        let root: Value =
            serde_json::from_str(&text).map_err(|e| format!("invalid config.json: {e}"))?;

        if root.get("config_version").and_then(Value::as_str) == Some("2") {
            let method = root
                .get("definition_method")
                .and_then(Value::as_str)
                .ok_or_else(|| "missing definition_method in V2 config.json".to_string())?;
            let defs_obj = root
                .get("definitions")
                .and_then(Value::as_object)
                .ok_or_else(|| "missing definitions object in V2 config.json".to_string())?;

            return match method {
                "single" => {
                    let audio_rel = root
                        .get("audio_file")
                        .and_then(Value::as_str)
                        .ok_or_else(|| "missing audio_file in V2 single config.json".to_string())?;
                    let audio = dir.join(audio_rel);
                    if !audio.is_file() {
                        return Err(format!("missing audio file: {}", audio.display()));
                    }
                    let defines = parse_v2_single_timings(defs_obj)?;
                    Ok(PackSpec::V2Single { audio, defines })
                }
                "multi" => {
                    let mut defines = BTreeMap::new();
                    for (key, val) in defs_obj {
                        let files: Vec<PathBuf> = if let Some(arr) =
                            val.get("audio_files").and_then(Value::as_array)
                        {
                            arr.iter()
                                .filter_map(Value::as_str)
                                .map(|s| dir.join(s))
                                .filter(|p| p.is_file())
                                .collect()
                        } else if let Some(single) = val.get("audio_file").and_then(Value::as_str) {
                            let path = dir.join(single);
                            if path.is_file() {
                                vec![path]
                            } else {
                                Vec::new()
                            }
                        } else if let Some(single) = val.as_str() {
                            let path = dir.join(single);
                            if path.is_file() {
                                vec![path]
                            } else {
                                Vec::new()
                            }
                        } else {
                            Vec::new()
                        };
                        if !files.is_empty() {
                            defines.insert(key.clone(), files);
                        }
                    }
                    if defines.is_empty() {
                        return Err("no valid audio files in V2 multi config.json".to_string());
                    }
                    Ok(PackSpec::V2Multi { defines })
                }
                other => Err(format!("unsupported definition_method: {other}")),
            };
        }

        let kind = root
            .get("key_define_type")
            .and_then(Value::as_str)
            .unwrap_or("single");
        let defs_obj = root
            .get("defines")
            .and_then(Value::as_object)
            .ok_or_else(|| "missing defines object in config.json".to_string())?;

        match kind {
            "single" => {
                let sound_rel = root
                    .get("sound")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "missing sound file in V1 single config.json".to_string())?;
                let audio = dir.join(sound_rel);
                if !audio.is_file() {
                    return Err(format!("missing sound file: {}", audio.display()));
                }
                let mut defines = BTreeMap::new();
                for (key, val) in defs_obj {
                    if let Some((start, dur)) = parse_timing_pair(val) {
                        defines.insert(key.clone(), (start, dur));
                    }
                }
                if defines.is_empty() {
                    return Err("no valid key slices in V1 config.json".to_string());
                }
                Ok(PackSpec::V1Single { audio, defines })
            }
            "multi" => {
                let mut generic_down = Vec::new();
                if let Some(pattern) = root.get("sound").and_then(Value::as_str) {
                    for rel in expand_brace_pattern(pattern) {
                        let path = dir.join(rel);
                        if path.is_file() {
                            generic_down.push(path);
                        }
                    }
                }
                let mut generic_up = Vec::new();
                if let Some(pattern) = root.get("soundup").and_then(Value::as_str) {
                    for rel in expand_brace_pattern(pattern) {
                        let path = dir.join(rel);
                        if path.is_file() {
                            generic_up.push(path);
                        }
                    }
                }
                let mut defines_down = BTreeMap::new();
                let mut defines_up = BTreeMap::new();
                for (key, val) in defs_obj {
                    if let Some(rel) = val.as_str().filter(|s| !s.trim().is_empty()) {
                        let path = dir.join(rel);
                        if path.is_file() {
                            if let Some(base_key) = key.strip_suffix("-up") {
                                defines_up.insert(base_key.to_string(), path);
                            } else {
                                defines_down.insert(key.clone(), path);
                            }
                        }
                    }
                }
                if generic_down.is_empty() && defines_down.is_empty() {
                    return Err("no valid key audio files in V1 multi config.json".to_string());
                }
                Ok(PackSpec::V1Multi {
                    generic_down,
                    generic_up,
                    defines_down,
                    defines_up,
                })
            }
            other => Err(format!("unsupported key_define_type: {other}")),
        }
    }

    fn parse_v2_single_timings(
        defs_obj: &serde_json::Map<String, Value>,
    ) -> Result<BTreeMap<String, Vec<(f64, f64)>>, String> {
        let mut defines = BTreeMap::new();
        for (key, val) in defs_obj {
            if let Some(timings) = val.get("timing").and_then(Value::as_array) {
                let mut parsed = Vec::new();
                for item in timings {
                    if let Some((start, end)) = parse_timing_pair(item) {
                        parsed.push((start, end));
                    }
                }
                if !parsed.is_empty() {
                    defines.insert(key.clone(), parsed);
                }
            }
        }
        if defines.is_empty() {
            return Err("no valid key timings in V2 config.json".to_string());
        }
        Ok(defines)
    }

    fn expand_brace_pattern(pattern: &str) -> Vec<String> {
        let Some(open) = pattern.find('{') else {
            return vec![pattern.to_string()];
        };
        let Some(rel_close) = pattern[open + 1..].find('}') else {
            return vec![pattern.to_string()];
        };
        let close = open + 1 + rel_close;
        let inner = &pattern[open + 1..close];
        let Some((start_s, end_s)) = inner.split_once('-') else {
            return vec![pattern.to_string()];
        };
        let (Ok(start), Ok(end)) = (start_s.parse::<usize>(), end_s.parse::<usize>()) else {
            return vec![pattern.to_string()];
        };
        if end < start || end - start > 32 {
            return vec![pattern.to_string()];
        }
        let prefix = &pattern[..open];
        let suffix = &pattern[close + 1..];
        (start..=end)
            .map(|i| format!("{prefix}{i}{suffix}"))
            .collect()
    }

    fn parse_timing_pair(value: &Value) -> Option<(f64, f64)> {
        let arr = value.as_array()?;
        if arr.len() < 2 {
            return None;
        }
        let a = arr[0].as_f64()?;
        let b = arr[1].as_f64()?;
        (a.is_finite() && b.is_finite() && a >= 0.0 && b > 0.0).then_some((a, b))
    }

    #[derive(Default)]
    struct KeySamples {
        down: Vec<StaticSoundData>,
        up: Vec<StaticSoundData>,
    }

    pub(super) struct MechvibesPack {
        by_code: HashMap<String, KeySamples>,
        generic_down: Vec<StaticSoundData>,
        generic_up: Vec<StaticSoundData>,
    }

    impl MechvibesPack {
        pub(super) fn from_embedded_holy_pandas() -> Result<Self, String> {
            let mut decoded = HashMap::new();
            for &(name, bytes) in HOLY_PANDA_FILES {
                let data = StaticSoundData::from_cursor(Cursor::new(bytes))
                    .map_err(|e| format!("failed to decode {name}: {e}"))?;
                decoded.insert(name, data);
            }

            let generic_down = (0..=4)
                .filter_map(|i| {
                    let key = format!("GENERIC_R{i}.mp3");
                    decoded.get(key.as_str()).cloned()
                })
                .collect::<Vec<_>>();
            let generic_up = decoded
                .get("release/GENERIC.mp3")
                .cloned()
                .into_iter()
                .collect::<Vec<_>>();

            let mut by_code = HashMap::new();
            for (scancode, press_name, release_name) in [
                ("14", "BACKSPACE.mp3", "release/BACKSPACE.mp3"),
                ("28", "ENTER.mp3", "release/ENTER.mp3"),
                ("57", "SPACE.mp3", "release/SPACE.mp3"),
            ] {
                if let Some(down) = decoded.get(press_name).cloned() {
                    let up = decoded.get(release_name).cloned().into_iter().collect();
                    by_code.insert(
                        scancode.to_string(),
                        KeySamples {
                            down: vec![down],
                            up,
                        },
                    );
                }
            }

            if generic_down.is_empty() {
                return Err("holy-pandas pack missing generic samples".to_string());
            }
            Ok(Self {
                by_code,
                generic_down,
                generic_up,
            })
        }

        fn load(dir: &Path) -> Result<Self, String> {
            let spec = parse_pack_manifest(dir)?;
            let mut by_code: HashMap<String, KeySamples> = HashMap::new();
            let mut generic_down = Vec::new();
            let mut generic_up = Vec::new();

            match spec {
                PackSpec::V1Single { audio, defines } => {
                    let base = StaticSoundData::from_file(&audio)
                        .map_err(|e| format!("failed to decode {}: {e}", audio.display()))?;
                    for (code, (start_ms, dur_ms)) in defines {
                        if let Some(slice) = safe_slice_range(&base, start_ms, start_ms + dur_ms) {
                            generic_down.push(slice.clone());
                            by_code.insert(
                                code,
                                KeySamples {
                                    down: vec![slice],
                                    up: Vec::new(),
                                },
                            );
                        }
                    }
                }
                PackSpec::V1Multi {
                    generic_down: g_down,
                    generic_up: g_up,
                    defines_down,
                    defines_up,
                } => {
                    let mut cache: HashMap<PathBuf, StaticSoundData> = HashMap::new();
                    for path in g_down {
                        generic_down.push(load_cached(&mut cache, &path)?);
                    }
                    for path in g_up {
                        generic_up.push(load_cached(&mut cache, &path)?);
                    }
                    for (code, path) in defines_down {
                        let data = load_cached(&mut cache, &path)?;
                        if generic_down.is_empty() {
                            generic_down.push(data.clone());
                        }
                        by_code.entry(code).or_default().down.push(data);
                    }
                    for (code, path) in defines_up {
                        let data = load_cached(&mut cache, &path)?;
                        by_code.entry(code).or_default().up.push(data);
                    }
                }
                PackSpec::V2Single { audio, defines } => {
                    let base = StaticSoundData::from_file(&audio)
                        .map_err(|e| format!("failed to decode {}: {e}", audio.display()))?;
                    for (key_name, timings) in defines {
                        let Some(down) = safe_slice_range(&base, timings[0].0, timings[0].1) else {
                            continue;
                        };
                        let up = timings
                            .get(1)
                            .and_then(|(s, e)| safe_slice_range(&base, *s, *e));
                        generic_down.push(down.clone());
                        by_code.insert(
                            key_name,
                            KeySamples {
                                down: vec![down],
                                up: up.into_iter().collect(),
                            },
                        );
                    }
                }
                PackSpec::V2Multi { defines } => {
                    let mut cache: HashMap<PathBuf, StaticSoundData> = HashMap::new();
                    for (key_name, files) in defines {
                        let down = load_cached(&mut cache, &files[0])?;
                        let up = match files.get(1) {
                            Some(path) => Some(load_cached(&mut cache, path)?),
                            None => None,
                        };
                        generic_down.push(down.clone());
                        by_code.insert(
                            key_name,
                            KeySamples {
                                down: vec![down],
                                up: up.into_iter().collect(),
                            },
                        );
                    }
                }
            }

            if generic_down.is_empty() && by_code.values().all(|k| k.down.is_empty()) {
                return Err("sound pack produced zero playable samples".to_string());
            }

            Ok(Self {
                by_code,
                generic_down,
                generic_up,
            })
        }

        pub(super) fn pick(
            &self,
            physical: PhysicalKey,
            pressed: bool,
            rng_idx: usize,
        ) -> Option<StaticSoundData> {
            let pick_from = |list: &[StaticSoundData], offset: usize| -> Option<StaticSoundData> {
                (!list.is_empty()).then(|| list[(offset + rng_idx) % list.len()].clone())
            };

            let PhysicalKey::Code(code) = physical else {
                return if pressed {
                    pick_from(&self.generic_down, 0)
                } else {
                    pick_from(&self.generic_up, 0)
                };
            };

            let entry = v2_key_name(code)
                .and_then(|name| self.by_code.get(name))
                .or_else(|| v1_scancode(code).and_then(|sc| self.by_code.get(&sc.to_string())));

            if let Some(samples) = entry {
                let list = if pressed { &samples.down } else { &samples.up };
                if let Some(found) = pick_from(list, 0) {
                    return Some(found);
                }
            }

            let offset = key_code_hash(code);
            if pressed {
                pick_from(&self.generic_down, offset)
            } else {
                pick_from(&self.generic_up, offset)
            }
        }
    }

    fn load_cached(
        cache: &mut HashMap<PathBuf, StaticSoundData>,
        path: &Path,
    ) -> Result<StaticSoundData, String> {
        if let Some(existing) = cache.get(path) {
            return Ok(existing.clone());
        }
        let decoded = StaticSoundData::from_file(path)
            .map_err(|e| format!("failed to decode {}: {e}", path.display()))?;
        cache.insert(path.to_path_buf(), decoded.clone());
        Ok(decoded)
    }

    fn safe_slice_range(
        base: &StaticSoundData,
        start_ms: f64,
        end_ms: f64,
    ) -> Option<StaticSoundData> {
        if !start_ms.is_finite() || !end_ms.is_finite() || start_ms < 0.0 || end_ms <= start_ms {
            return None;
        }
        let len = base.frames.len();
        if len == 0 || base.sample_rate == 0 {
            return None;
        }
        let start_frame =
            ((start_ms * 0.001 * f64::from(base.sample_rate)).round() as usize).min(len);
        let end_frame = ((end_ms * 0.001 * f64::from(base.sample_rate)).round() as usize).min(len);
        if end_frame <= start_frame {
            return None;
        }
        let mut sliced = base.clone();
        sliced.slice = Some((start_frame, end_frame));
        Some(sliced)
    }

    fn v1_scancode(code: KeyCode) -> Option<u32> {
        Some(match code {
            KeyCode::Escape => 1,
            KeyCode::Digit1 => 2,
            KeyCode::Digit2 => 3,
            KeyCode::Digit3 => 4,
            KeyCode::Digit4 => 5,
            KeyCode::Digit5 => 6,
            KeyCode::Digit6 => 7,
            KeyCode::Digit7 => 8,
            KeyCode::Digit8 => 9,
            KeyCode::Digit9 => 10,
            KeyCode::Digit0 => 11,
            KeyCode::Minus => 12,
            KeyCode::Equal => 13,
            KeyCode::Backspace => 14,
            KeyCode::Tab => 15,
            KeyCode::KeyQ => 16,
            KeyCode::KeyW => 17,
            KeyCode::KeyE => 18,
            KeyCode::KeyR => 19,
            KeyCode::KeyT => 20,
            KeyCode::KeyY => 21,
            KeyCode::KeyU => 22,
            KeyCode::KeyI => 23,
            KeyCode::KeyO => 24,
            KeyCode::KeyP => 25,
            KeyCode::BracketLeft => 26,
            KeyCode::BracketRight => 27,
            KeyCode::Enter | KeyCode::NumpadEnter => 28,
            KeyCode::ControlLeft => 29,
            KeyCode::KeyA => 30,
            KeyCode::KeyS => 31,
            KeyCode::KeyD => 32,
            KeyCode::KeyF => 33,
            KeyCode::KeyG => 34,
            KeyCode::KeyH => 35,
            KeyCode::KeyJ => 36,
            KeyCode::KeyK => 37,
            KeyCode::KeyL => 38,
            KeyCode::Semicolon => 39,
            KeyCode::Quote => 40,
            KeyCode::Backquote => 41,
            KeyCode::ShiftLeft => 42,
            KeyCode::Backslash => 43,
            KeyCode::KeyZ => 44,
            KeyCode::KeyX => 45,
            KeyCode::KeyC => 46,
            KeyCode::KeyV => 47,
            KeyCode::KeyB => 48,
            KeyCode::KeyN => 49,
            KeyCode::KeyM => 50,
            KeyCode::Comma => 51,
            KeyCode::Period => 52,
            KeyCode::Slash => 53,
            KeyCode::ShiftRight => 54,
            KeyCode::AltLeft => 56,
            KeyCode::Space => 57,
            KeyCode::CapsLock => 58,
            KeyCode::F1 => 59,
            KeyCode::F2 => 60,
            KeyCode::F3 => 61,
            KeyCode::F4 => 62,
            KeyCode::F5 => 63,
            KeyCode::F6 => 64,
            KeyCode::F7 => 65,
            KeyCode::F8 => 66,
            KeyCode::F9 => 67,
            KeyCode::F10 => 68,
            KeyCode::F11 => 87,
            KeyCode::F12 => 88,
            KeyCode::ControlRight => 3613,
            KeyCode::AltRight => 3640,
            KeyCode::SuperLeft => 3675,
            KeyCode::SuperRight => 3676,
            KeyCode::ArrowUp => 57416,
            KeyCode::ArrowLeft => 57419,
            KeyCode::ArrowRight => 57421,
            KeyCode::ArrowDown => 57424,
            KeyCode::Delete => 57427,
            _ => return None,
        })
    }

    fn v2_key_name(code: KeyCode) -> Option<&'static str> {
        Some(match code {
            KeyCode::Escape => "Escape",
            KeyCode::Backquote => "Backquote",
            KeyCode::Tab => "Tab",
            KeyCode::CapsLock => "CapsLock",
            KeyCode::ShiftLeft => "ShiftLeft",
            KeyCode::ShiftRight => "ShiftRight",
            KeyCode::ControlLeft => "ControlLeft",
            KeyCode::ControlRight => "ControlRight",
            KeyCode::AltLeft => "AltLeft",
            KeyCode::AltRight => "AltRight",
            KeyCode::SuperLeft => "MetaLeft",
            KeyCode::SuperRight => "MetaRight",
            KeyCode::Space => "Space",
            KeyCode::Enter | KeyCode::NumpadEnter => "Enter",
            KeyCode::Backspace => "Backspace",
            KeyCode::Delete => "Delete",
            KeyCode::ArrowUp => "ArrowUp",
            KeyCode::ArrowDown => "ArrowDown",
            KeyCode::ArrowLeft => "ArrowLeft",
            KeyCode::ArrowRight => "ArrowRight",
            KeyCode::Digit0 => "Digit0",
            KeyCode::Digit1 => "Digit1",
            KeyCode::Digit2 => "Digit2",
            KeyCode::Digit3 => "Digit3",
            KeyCode::Digit4 => "Digit4",
            KeyCode::Digit5 => "Digit5",
            KeyCode::Digit6 => "Digit6",
            KeyCode::Digit7 => "Digit7",
            KeyCode::Digit8 => "Digit8",
            KeyCode::Digit9 => "Digit9",
            KeyCode::Minus => "Minus",
            KeyCode::Equal => "Equal",
            KeyCode::BracketLeft => "BracketLeft",
            KeyCode::BracketRight => "BracketRight",
            KeyCode::Backslash => "Backslash",
            KeyCode::Semicolon => "Semicolon",
            KeyCode::Quote => "Quote",
            KeyCode::Comma => "Comma",
            KeyCode::Period => "Period",
            KeyCode::Slash => "Slash",
            KeyCode::KeyA => "KeyA",
            KeyCode::KeyB => "KeyB",
            KeyCode::KeyC => "KeyC",
            KeyCode::KeyD => "KeyD",
            KeyCode::KeyE => "KeyE",
            KeyCode::KeyF => "KeyF",
            KeyCode::KeyG => "KeyG",
            KeyCode::KeyH => "KeyH",
            KeyCode::KeyI => "KeyI",
            KeyCode::KeyJ => "KeyJ",
            KeyCode::KeyK => "KeyK",
            KeyCode::KeyL => "KeyL",
            KeyCode::KeyM => "KeyM",
            KeyCode::KeyN => "KeyN",
            KeyCode::KeyO => "KeyO",
            KeyCode::KeyP => "KeyP",
            KeyCode::KeyQ => "KeyQ",
            KeyCode::KeyR => "KeyR",
            KeyCode::KeyS => "KeyS",
            KeyCode::KeyT => "KeyT",
            KeyCode::KeyU => "KeyU",
            KeyCode::KeyV => "KeyV",
            KeyCode::KeyW => "KeyW",
            KeyCode::KeyX => "KeyX",
            KeyCode::KeyY => "KeyY",
            KeyCode::KeyZ => "KeyZ",
            _ => return None,
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn builtin_holy_panda_pack_decodes_cleanly() {
            let pack = MechvibesPack::from_embedded_holy_pandas()
                .expect("embedded holy-pandas should decode");
            for code in [
                KeyCode::KeyA,
                KeyCode::Space,
                KeyCode::Enter,
                KeyCode::Backspace,
            ] {
                let down = pack
                    .pick(PhysicalKey::Code(code), true, 0)
                    .unwrap_or_else(|| panic!("missing press sample for {code:?}"));
                assert!(!down.frames.is_empty());
                let up = pack
                    .pick(PhysicalKey::Code(code), false, 0)
                    .unwrap_or_else(|| panic!("missing release sample for {code:?}"));
                assert!(!up.frames.is_empty());
            }
        }

        #[test]
        fn key_panning_orders_left_center_right() {
            let left = key_panning(PhysicalKey::Code(KeyCode::KeyQ));
            let center = key_panning(PhysicalKey::Code(KeyCode::Space));
            let right = key_panning(PhysicalKey::Code(KeyCode::KeyP));
            assert!(left < center && center < right);
        }

        #[test]
        fn mechvibes_v1_and_v2_manifests_parse_and_validate() {
            let base =
                std::env::temp_dir().join(format!("plinth-audio-test-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&base);

            let v1_single = base.join("v1-single");
            std::fs::create_dir_all(&v1_single).unwrap();
            std::fs::write(v1_single.join("sound.ogg"), b"stub").unwrap();
            std::fs::write(
                v1_single.join("config.json"),
                r#"{"key_define_type":"single","sound":"sound.ogg","defines":{"30":[0,120],"57":[200,150]}}"#,
            )
            .unwrap();
            assert!(validate_pack_dir(&v1_single).is_ok());

            let v1_multi = base.join("v1-multi");
            std::fs::create_dir_all(v1_multi.join("release")).unwrap();
            std::fs::write(v1_multi.join("GENERIC_R0.mp3"), b"stub").unwrap();
            std::fs::write(v1_multi.join("SPACE.mp3"), b"stub").unwrap();
            std::fs::write(v1_multi.join("release/GENERIC.mp3"), b"stub").unwrap();
            std::fs::write(
                v1_multi.join("config.json"),
                r#"{"key_define_type":"multi","sound":"GENERIC_R{0-0}.mp3","soundup":"release/GENERIC.mp3","defines":{"57":"SPACE.mp3"}}"#,
            )
            .unwrap();
            assert!(validate_pack_dir(&v1_multi).is_ok());

            let v2_single = base.join("v2-single");
            std::fs::create_dir_all(&v2_single).unwrap();
            std::fs::write(v2_single.join("pack.ogg"), b"stub").unwrap();
            std::fs::write(
                v2_single.join("config.json"),
                r#"{"config_version":"2","definition_method":"single","audio_file":"pack.ogg","definitions":{"KeyA":{"timing":[[0,80],[80,140]]}}}"#,
            )
            .unwrap();
            assert!(validate_pack_dir(&v2_single).is_ok());

            let missing_audio = base.join("missing-audio");
            std::fs::create_dir_all(&missing_audio).unwrap();
            std::fs::write(
                missing_audio.join("config.json"),
                r#"{"key_define_type":"single","sound":"absent.ogg","defines":{"30":[0,120]}}"#,
            )
            .unwrap();
            assert!(validate_pack_dir(&missing_audio).is_err());

            assert!(validate_pack_dir(&base.join("nonexistent")).is_err());

            let _ = std::fs::remove_dir_all(&base);
        }
    }
}
