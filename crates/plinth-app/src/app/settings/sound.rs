//! 设置「打字音效」页的状态管理、远端市场下载试听、`.zip` 导入与本地音效包生命周期。

use std::collections::HashSet;
use std::path::Path;

use plinth_i18n::t;
use web_time::{Duration, Instant};

use super::*;
use crate::audio::marketplace::{self, BUILTIN_PACK_ID, MARKETPLACE_PACKS, SoundCategory};
use crate::layout::settings::sound::{SoundLayout, compute};

/// 「打字音效」设置页的运行时状态。
#[derive(Debug, Default)]
pub struct SoundSettingsState {
    /// 最近一次绘制时的内容总高度（逻辑像素），用于滚动条和最大滚动范围。
    pub content_h: f32,
    /// 当前选中的轴体分类筛选。
    pub category: SoundCategory,
    /// 本地 `<config_dir>/sounds/` 中扫描到的已安装音效包。
    pub(crate) installed: Vec<marketplace::InstalledPack>,
    /// 正在后台下载的音效包 ID。
    pub downloading: HashSet<String>,
    /// 正在后台拉取试听音频的市场包 ID。
    pub previewing: HashSet<String>,
    /// 正在试听播放连击效果的包 ID 与高亮截止时刻。
    pub playing_preview: Option<(String, Instant)>,
    /// 最近一次操作错误（包 ID，原因）。
    pub error: Option<(String, String)>,
}

/// 界面上展示的单个音效包卡片数据。
#[derive(Debug, Clone)]
pub(crate) struct SoundCard {
    /// 包唯一标识（`"holy-panda"`、市场 ID 或本地导入目录名）。
    pub id: String,
    /// 卡片标题。
    pub title: String,
    /// 分类标签文字（如「段落轴」「自导入」）。
    pub category_label: &'static str,
    /// 体积或来源徽章（如 `"60 KB"` / `"325 KB"` / `"内置"`）。
    pub size_label: String,
    /// 简短说明。
    pub description: String,
    /// 协议与来源说明（或错误提示）。
    pub license: String,
    /// 底部协议栏是否显示为错误色。
    pub has_error: bool,
    /// 是否已在本地可用（内置或已下载/导入）。
    pub installed: bool,
    /// 是否为当前选中使用的音效包。
    pub active: bool,
    /// 是否正在下载安装中。
    pub downloading: bool,
    /// 是否正在拉取试听资源中。
    pub previewing: bool,
    /// 是否正在播放试听连击动画中。
    pub playing: bool,
    /// 是否允许移除（仅本地下载或导入的包可移除）。
    pub can_remove: bool,
}

impl App {
    /// 返回当前生效的音效包 ID（未配置或为空时回退到内置 `holy-panda`）。
    pub(crate) fn active_sound_pack_id(&self) -> &str {
        self.config
            .typing_sound_pack
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(BUILTIN_PACK_ID)
    }

    /// 返回顶部概览卡片中展示的当前音效包可读名称。
    pub(crate) fn active_sound_pack_title(&self) -> String {
        let id = self.active_sound_pack_id();
        if id == BUILTIN_PACK_ID {
            return "Holy Panda".to_string();
        }
        if let Some(pack) = self.settings.sound.installed.iter().find(|p| p.id == id) {
            return pack.name.clone();
        }
        if let Some(pack) = MARKETPLACE_PACKS.iter().find(|p| p.id == id) {
            return pack.title.to_string();
        }
        Path::new(id)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(id)
            .to_string()
    }

    /// 重新扫描本地 `<config_dir>/sounds/` 中的已安装音效包。
    pub(crate) fn refresh_sound_packs(&mut self) {
        self.settings.sound.installed = marketplace::scan_installed_packs();
    }

    /// 按当前筛选分类构建「打字音效」页展示的卡片列表（已安装在前、在线市场在后）。
    pub(crate) fn sound_cards(&self) -> Vec<SoundCard> {
        let active_id = self.active_sound_pack_id();
        let cat = self.settings.sound.category;
        let playing_id = self
            .settings
            .sound
            .playing_preview
            .as_ref()
            .and_then(|(id, until)| (Instant::now() < *until).then_some(id.as_str()));
        let mut installed_cards = Vec::new();
        let mut market_cards = Vec::new();

        // 1. 内置超轻量预设 Holy Panda（离线开箱即响）
        if matches!(
            cat,
            SoundCategory::All | SoundCategory::Installed | SoundCategory::Tactile
        ) {
            installed_cards.push(self.make_builtin_sound_card(active_id, playing_id));
        }

        // 2. 用户自行导入或放置到本地目录的非市场自定义包
        if matches!(cat, SoundCategory::All | SoundCategory::Installed) {
            for local in &self.settings.sound.installed {
                if MARKETPLACE_PACKS.iter().any(|p| p.id == local.id) || local.id == BUILTIN_PACK_ID
                {
                    continue;
                }
                let err = self
                    .settings
                    .sound
                    .error
                    .as_ref()
                    .filter(|(id, _)| id == &local.id)
                    .map(|(_, msg)| msg.clone());
                let author = local
                    .author
                    .as_deref()
                    .map(|a| format!("{} · {a}", t!("settings-sound-local-source")))
                    .unwrap_or_else(|| t!("settings-sound-local-source").to_string());
                installed_cards.push(SoundCard {
                    id: local.id.clone(),
                    title: local.name.clone(),
                    category_label: t!("settings-sound-cat-custom"),
                    size_label: format_bytes(local.size_bytes),
                    description: t!("settings-sound-local-desc").to_string(),
                    license: err.clone().unwrap_or(author),
                    has_error: err.is_some(),
                    installed: true,
                    active: active_id == local.id,
                    downloading: false,
                    previewing: false,
                    playing: playing_id == Some(local.id.as_str()),
                    can_remove: true,
                });
            }
        }

        // 3. 官方精选 Mechvibes 市场包（已安装的排入已安装分组，未安装的排入市场分组）
        for pack in MARKETPLACE_PACKS {
            let installed = self
                .settings
                .sound
                .installed
                .iter()
                .any(|p| p.id == pack.id);
            if cat == SoundCategory::Installed {
                if !installed {
                    continue;
                }
            } else if cat != SoundCategory::All && pack.category != cat {
                continue;
            }
            let err = self
                .settings
                .sound
                .error
                .as_ref()
                .filter(|(id, _)| id == pack.id)
                .map(|(_, msg)| msg.clone());
            let card = SoundCard {
                id: pack.id.to_string(),
                title: pack.title.to_string(),
                category_label: sound_category_label(pack.category),
                size_label: format_bytes(pack.size_bytes),
                description: marketplace_pack_desc(pack.id).to_string(),
                license: err.clone().unwrap_or_else(|| pack.license.to_string()),
                has_error: err.is_some(),
                installed,
                active: active_id == pack.id,
                downloading: self.settings.sound.downloading.contains(pack.id),
                previewing: self.settings.sound.previewing.contains(pack.id),
                playing: playing_id == Some(pack.id),
                can_remove: installed,
            };
            if installed {
                installed_cards.push(card);
            } else {
                market_cards.push(card);
            }
        }

        installed_cards.extend(market_cards);
        installed_cards
    }

    fn make_builtin_sound_card(&self, active_id: &str, playing_id: Option<&str>) -> SoundCard {
        SoundCard {
            id: BUILTIN_PACK_ID.to_string(),
            title: "Holy Panda".to_string(),
            category_label: sound_category_label(SoundCategory::Tactile),
            size_label: format!("{} · 60 KB", t!("settings-sound-builtin")),
            description: t!("settings-sound-pack-holy-panda-desc").to_string(),
            license: "MIT · kbsim / Mechvibes".to_string(),
            has_error: false,
            installed: true,
            active: active_id == BUILTIN_PACK_ID,
            downloading: false,
            previewing: false,
            playing: playing_id == Some(BUILTIN_PACK_ID),
            can_remove: false,
        }
    }

    /// 返回「打字音效」卡片页的几何布局，供命中检测、绘制与滚动计算共用。
    pub(crate) fn sound_layout(&self, body: Rect) -> SoundLayout {
        let renderer = self.frame.renderer.as_ref();
        compute(self, body, &mut |font, size, text| {
            renderer.map_or(0.0, |r| r.measure(font, size, text))
        })
    }

    /// 定位「打字音效」页中指定设置项的布局矩形与最大滚动范围。
    pub(in crate::app) fn sound_scroll_target(
        &self,
        body: Rect,
        setting: Setting,
    ) -> Option<(Rect, f32)> {
        let sound = self.sound_layout(body);
        let &(rect, _) = sound.parts.iter().find(|(_, part)| {
            matches!(
                *part,
                SettingsPart::Switch(s)
                    | SettingsPart::Decrease(s)
                    | SettingsPart::Increase(s)
                    | SettingsPart::Action(s)
                    | SettingsPart::Link(s)
                    if s == setting
            )
        })?;
        Some((rect, sound.max_scroll()))
    }

    /// 开关「启用打字音效」，并在开启时立即播放一次试听反馈。
    pub(in crate::app) fn set_typing_sound_enabled(&mut self, on: bool) {
        self.config.typing_sound = Some(on);
        self.sync_typing_sound_config();
        if on {
            self.preview_typing_sound();
        }
    }

    /// 直接将打字音效音量设为 `vol`（`10..=100`），并触发当前音效预览。
    pub(in crate::app) fn set_typing_sound_volume(&mut self, vol: u8) {
        let clamped = vol.clamp(10, 100);
        if self.config.typing_sound_volume == Some(clamped) {
            return;
        }
        self.config.typing_sound_volume = Some(clamped);
        self.sync_typing_sound_config();
        self.save_config();
        if self.config.typing_sound == Some(true) {
            let active = self.active_sound_pack_id().to_string();
            self.mark_playing_preview(&active);
            crate::audio::play_cadence_preview(Some(&active), clamped);
        }
        self.request_redraw();
    }

    fn mark_playing_preview(&mut self, id: &str) {
        self.settings.sound.playing_preview =
            Some((id.to_string(), Instant::now() + Duration::from_millis(650)));
    }

    /// 切换音效市场筛选分类。
    pub(in crate::app) fn sound_set_category(&mut self, index: usize) {
        let Some(&category) = SoundCategory::ALL.get(index) else {
            return;
        };
        if self.settings.sound.category != category {
            self.settings.sound.category = category;
            self.settings.scroll = 0.0;
            self.request_redraw();
        }
    }

    /// 试听第 `index` 张音效卡片：本地已安装的立即播放 5 键连击节奏，未下载的先拉取试听缓存。
    pub(in crate::app) fn sound_preview_card(&mut self, index: usize) {
        let cards = self.sound_cards();
        let Some(card) = cards.get(index) else {
            return;
        };
        let vol = self
            .config
            .typing_sound_volume
            .unwrap_or(Config::TYPING_SOUND_VOLUME_DEFAULT);
        if card.installed {
            self.mark_playing_preview(&card.id);
            crate::audio::play_cadence_preview(Some(&card.id), vol);
            self.request_redraw();
            return;
        }
        if let Some(cache) = marketplace::preview_cache_dir(&card.id)
            && crate::audio::validate_pack_dir(&cache).is_ok()
        {
            let path = cache.to_string_lossy().into_owned();
            self.mark_playing_preview(&card.id);
            crate::audio::play_cadence_preview(Some(&path), vol);
            self.request_redraw();
            return;
        }
        if self.settings.sound.previewing.contains(&card.id) {
            return;
        }
        let id = card.id.clone();
        self.settings.sound.previewing.insert(id.clone());
        if let Some((err_id, _)) = &self.settings.sound.error
            && err_id == &id
        {
            self.settings.sound.error = None;
        }
        self.request_redraw();

        let id_job = id.clone();
        match self.link.proxy.clone() {
            Some(proxy) => plinth_editor::background::spawn(move || {
                let result = marketplace::fetch_preview_pack(&id_job);
                let _ = proxy.send_event(UserEvent::SoundPreviewReady { id: id_job, result });
            }),
            None => {
                let result = marketplace::fetch_preview_pack(&id_job);
                self.finish_sound_preview(id_job, result);
            }
        }
    }

    /// 点击第 `index` 张音效卡片的主按钮：已安装时设为当前使用，未安装时从市场下载安装并启用。
    pub(in crate::app) fn sound_primary_card(&mut self, index: usize) {
        let cards = self.sound_cards();
        let Some(card) = cards.get(index) else {
            return;
        };
        if card.installed {
            self.activate_sound_pack(&card.id);
            return;
        }
        if self.settings.sound.downloading.contains(&card.id) {
            return;
        }
        let id = card.id.clone();
        self.settings.sound.downloading.insert(id.clone());
        if let Some((err_id, _)) = &self.settings.sound.error
            && err_id == &id
        {
            self.settings.sound.error = None;
        }
        self.request_redraw();

        let id_job = id.clone();
        match self.link.proxy.clone() {
            Some(proxy) => plinth_editor::background::spawn(move || {
                let result =
                    marketplace::download_marketplace_pack(&id_job).map(|_| id_job.clone());
                let _ = proxy.send_event(UserEvent::SoundPackDownloaded { id: id_job, result });
            }),
            None => {
                let result =
                    marketplace::download_marketplace_pack(&id_job).map(|_| id_job.clone());
                self.finish_sound_download(id_job, result);
            }
        }
    }

    /// 移除第 `index` 张卡片对应的本地已安装音效包。
    pub(in crate::app) fn sound_remove_card(&mut self, index: usize) {
        let cards = self.sound_cards();
        let Some(card) = cards.get(index).filter(|c| c.can_remove) else {
            return;
        };
        let id = card.id.clone();
        let title = card.title.clone();
        match marketplace::remove_installed_pack(&id) {
            Ok(()) => {
                if self.active_sound_pack_id() == id {
                    self.config.typing_sound_pack = Some(BUILTIN_PACK_ID.to_string());
                    self.sync_typing_sound_config();
                    self.save_config();
                }
                self.refresh_sound_packs();
                self.flash_done(t!("settings-sound-removed", name = title));
                self.request_redraw();
            }
            Err(err) => {
                self.settings.sound.error = Some((id, err));
                self.request_redraw();
            }
        }
    }

    fn activate_sound_pack(&mut self, id: &str) {
        self.config.typing_sound_pack = Some(id.to_string());
        if self.config.typing_sound != Some(true) {
            self.config.typing_sound = Some(true);
        }
        self.sync_typing_sound_config();
        self.save_config();
        let vol = self
            .config
            .typing_sound_volume
            .unwrap_or(Config::TYPING_SOUND_VOLUME_DEFAULT);
        self.mark_playing_preview(id);
        crate::audio::play_cadence_preview(Some(id), vol);
        self.request_redraw();
    }

    /// 从用户选中的本地 `.zip` 文件或文件夹导入 Mechvibes 音效包。
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn import_sound_pack_file(&mut self, path: &Path) {
        match marketplace::import_sound_pack(path) {
            Ok(id) => {
                self.refresh_sound_packs();
                self.activate_sound_pack(&id);
                self.flash_done(t!("settings-sound-imported", name = id));
            }
            Err(err) => {
                self.notify(
                    NoticeKind::Error,
                    t!("settings-sound-import-failed", error = err),
                );
            }
        }
    }

    /// 在系统文件管理器中打开 `<config_dir>/sounds/` 目录（不存在时先创建）。
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn open_sounds_dir(&mut self) {
        let Some(dir) = marketplace::sounds_dir() else {
            self.flash(t!(
                "settings-link-open-failed",
                error = "missing config directory"
            ));
            return;
        };
        #[allow(
            clippy::disallowed_methods,
            reason = "打字音效目录始终位于本机应用配置目录"
        )]
        let result =
            std::fs::create_dir_all(&dir).and_then(|()| crate::system::open_with_default_app(&dir));
        if let Err(error) = result {
            self.flash(t!("settings-link-open-failed", error = error.to_string()));
        }
    }

    pub(in crate::app) fn finish_sound_preview(
        &mut self,
        id: String,
        result: Result<std::path::PathBuf, String>,
    ) {
        self.settings.sound.previewing.remove(&id);
        match result {
            Ok(path) => {
                let vol = self
                    .config
                    .typing_sound_volume
                    .unwrap_or(Config::TYPING_SOUND_VOLUME_DEFAULT);
                let spec = path.to_string_lossy().into_owned();
                self.mark_playing_preview(&id);
                crate::audio::play_cadence_preview(Some(&spec), vol);
            }
            Err(err) => {
                self.settings.sound.error = Some((id, err));
            }
        }
        self.request_redraw();
    }

    pub(in crate::app) fn finish_sound_download(
        &mut self,
        id: String,
        result: Result<String, String>,
    ) {
        self.settings.sound.downloading.remove(&id);
        match result {
            Ok(installed_id) => {
                self.refresh_sound_packs();
                self.activate_sound_pack(&installed_id);
                self.flash_done(t!("settings-sound-downloaded", name = installed_id));
            }
            Err(err) => {
                self.settings.sound.error = Some((id, err));
            }
        }
        self.request_redraw();
    }
}

/// 返回轴体分类的多语言短标签。
pub(crate) fn sound_category_label(category: SoundCategory) -> &'static str {
    match category {
        SoundCategory::All => t!("settings-sound-cat-all"),
        SoundCategory::Installed => t!("settings-sound-cat-installed"),
        SoundCategory::Linear => t!("settings-sound-cat-linear"),
        SoundCategory::Tactile => t!("settings-sound-cat-tactile"),
        SoundCategory::Clicky => t!("settings-sound-cat-clicky"),
        SoundCategory::Topre => t!("settings-sound-cat-topre"),
    }
}

fn marketplace_pack_desc(id: &str) -> &'static str {
    match id {
        "eg-oreo" => t!("settings-sound-pack-eg-oreo-desc"),
        "eg-crystal-purple" => t!("settings-sound-pack-eg-crystal-purple-desc"),
        "topre-purple-hybrid-pbt" => t!("settings-sound-pack-topre-desc"),
        "cherrymx-blue-pbt" => t!("settings-sound-pack-mx-blue-pbt-desc"),
        "cherrymx-blue-abs" => t!("settings-sound-pack-mx-blue-abs-desc"),
        "cherrymx-brown-pbt" => t!("settings-sound-pack-mx-brown-pbt-desc"),
        "cherrymx-red-abs" => t!("settings-sound-pack-mx-red-abs-desc"),
        "cherrymx-black-pbt" => t!("settings-sound-pack-mx-black-pbt-desc"),
        _ => "",
    }
}

fn format_bytes(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{} KB", (bytes / 1024).max(1))
    }
}
