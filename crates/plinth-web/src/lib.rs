//! Plinth 网页端 WebAssembly 入口：管理字体注册、内存示例工作区与 `PlinthWasm` 画布实例。

pub mod demo;

#[cfg(target_arch = "wasm32")]
use plinth_app::{WebApp, WebKeyDown};
#[cfg(target_arch = "wasm32")]
use plinth_render::WebFontRole;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = console, js_name = error)]
    fn console_error(s: &str);
}

#[cfg(target_arch = "wasm32")]
fn install_panic_hook() {
    static HOOK: std::sync::Once = std::sync::Once::new();
    HOOK.call_once(|| {
        std::panic::set_hook(Box::new(|info| {
            console_error(&format!("plinth-web panic: {info}"));
        }));
    });
}

/// 向底层 `plinth-render` 字体系统注册一枚由前端加载的 TTF/OTF 字体字节流。
///
/// `role` 支持 `"ui"`、`"ui-bold"`、`"ui-italic"`、`"mono"`、`"mono-bold"`、`"mono-italic"`、
/// `"cjk"`、`"math"`。
///
/// # Errors
///
/// 当 `role` 未知或字体二进制为空时返回 `JsValue` 错误。
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn register_font(role: &str, bytes: &[u8]) -> Result<(), JsValue> {
    if bytes.is_empty() {
        return Err(JsValue::from_str("empty font buffer"));
    }
    let parsed = match role {
        "ui" => WebFontRole::Ui,
        "ui-bold" => WebFontRole::UiBold,
        "ui-italic" => WebFontRole::UiItalic,
        "mono" => WebFontRole::Mono,
        "mono-bold" => WebFontRole::MonoBold,
        "mono-italic" => WebFontRole::MonoItalic,
        "cjk" => WebFontRole::FallbackCjk,
        "math" => WebFontRole::Math,
        _ => return Err(JsValue::from_str("unknown web font role")),
    };
    plinth_render::register_web_font(parsed, bytes.to_vec());
    Ok(())
}

/// 向底层 `plinth-render` 动态注册一份按字族名引用的 TTF/OTF 字体。
///
/// # Errors
///
/// 当字族名为空、字体数据为空或无法解析时返回 `JsValue` 错误。
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn register_font_family(
    family: &str,
    bytes: &[u8],
    monospace: bool,
    serif: bool,
    cjk: bool,
) -> Result<(), JsValue> {
    plinth_render::register_web_family(
        family,
        bytes.to_vec(),
        plinth_render::WebFamilyFlags {
            monospace,
            serif,
            cjk,
        },
    )
    .map_err(|err| JsValue::from_str(&err))
}

/// 返回全部内置主题元信息的 JSON 数组。
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn builtin_themes_json() -> String {
    WebApp::builtin_themes_json()
}

/// 返回当前引擎支持的主题颜色控件目录。
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn theme_color_fields_json() -> String {
    WebApp::theme_color_fields_json()
}

/// 面向浏览器的 Plinth 离屏应用句柄。
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub struct PlinthWasm {
    inner: WebApp,
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
impl PlinthWasm {
    /// 初始化内存示例工作区并创建指定尺寸、缩放倍率、明暗主题与语言版本的 Plinth 实例。
    ///
    /// # Errors
    ///
    /// 离屏渲染器初始化失败时返回错误消息。
    #[wasm_bindgen(constructor)]
    pub fn new(
        width: u32,
        height: u32,
        scale: f64,
        dark: bool,
        locale: &str,
    ) -> Result<PlinthWasm, JsValue> {
        install_panic_hook();
        let (root, initial) = demo::seed_demo_workspace(locale);
        let inner = WebApp::new(width, height, scale, dark, locale, root, initial)
            .map_err(|err| JsValue::from_str(&err))?;
        Ok(Self { inner })
    }

    /// 调整画布逻辑尺寸与设备像素比。
    pub fn resize(&mut self, width: u32, height: u32, scale: f64) {
        self.inner.resize(width, height, scale);
    }

    /// 渲染当前帧并返回 RGBA8 像素数组，供 HTML5 Canvas `ImageData` 直接呈现。
    pub fn paint_rgba(&mut self) -> Vec<u8> {
        self.inner.paint_rgba().to_vec()
    }

    /// 仅当需要重绘时更新内部 RGBA8 像素缓冲，避免空闲帧和无效悬停拷贝整屏像素。
    pub fn render_if_dirty(&mut self) -> bool {
        self.inner.render_if_dirty()
    }

    /// 返回内部 RGBA8 像素缓冲在 Wasm 线性内存中的字节偏移，供 JS 零拷贝构造 `ImageData`。
    pub fn rgba_ptr(&self) -> *const u8 {
        self.inner.rgba_ptr()
    }

    /// 返回内部 RGBA8 像素缓冲的字节长度。
    pub fn rgba_len(&self) -> usize {
        self.inner.rgba_len()
    }

    /// 返回当前物理像素宽度。
    pub fn pixel_width(&self) -> u32 {
        self.inner.pixel_width()
    }

    /// 返回当前物理像素高度。
    pub fn pixel_height(&self) -> u32 {
        self.inner.pixel_height()
    }

    /// 转发鼠标或触摸指针移动（逻辑像素）。
    pub fn pointer_move(&mut self, x: f64, y: f64) {
        self.inner.pointer_move(x, y);
    }

    /// 通知画布指针离开。
    pub fn pointer_leave(&mut self) {
        self.inner.pointer_leave();
    }

    /// 转发鼠标按下。
    pub fn pointer_down(&mut self, button: u8, x: f64, y: f64) {
        self.inner.pointer_down(button, x, y);
    }

    /// 转发鼠标松开。
    pub fn pointer_up(&mut self, button: u8, x: f64, y: f64) {
        self.inner.pointer_up(button, x, y);
    }

    /// 转发滚轮/触控板滚动增量（物理像素），返回内部是否实际滚动。
    pub fn wheel(&mut self, dx: f64, dy: f64) -> bool {
        self.inner.wheel(dx, dy)
    }

    /// 转发键盘按下事件。
    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    #[expect(
        clippy::fn_params_excessive_bools,
        reason = "legacy multi-bool signature; replace when refactoring this module"
    )]
    pub fn key_down(
        &mut self,
        key: &str,
        code: &str,
        text: &str,
        shift: bool,
        ctrl: bool,
        alt: bool,
        meta: bool,
        repeat: bool,
    ) {
        self.inner.key_down(WebKeyDown {
            key,
            code,
            text,
            shift,
            ctrl,
            alt,
            meta,
            repeat,
        });
    }

    /// 转发输入法提交文字。
    pub fn ime_commit(&mut self, text: &str) {
        self.inner.ime_commit(text);
    }

    /// 转发输入法组字预览文字。
    pub fn ime_preedit(&mut self, text: &str) {
        self.inner.ime_preedit(text);
    }

    /// 注入剪贴板文本并执行粘贴。
    pub fn paste_text(&mut self, text: &str) {
        self.inner.paste_text(text);
    }

    /// 推进应用定时状态与动画，返回建议下次唤醒毫秒数（`0` 表示立即重绘，`-1` 表示空闲）。
    pub fn tick(&mut self) -> i32 {
        self.inner.tick()
    }

    /// 返回是否需要立刻重绘。
    pub fn needs_redraw(&self) -> bool {
        self.inner.needs_redraw()
    }

    /// 关闭设置浮层。
    pub fn close_settings(&mut self) {
        self.inner.close_settings();
    }

    /// 切换深色或浅色外观。
    pub fn set_dark(&mut self, dark: bool) {
        self.inner.set_dark(dark);
    }

    /// 切换界面语言并更新内存工作区文本。
    pub fn set_locale(&mut self, locale: &str) {
        self.inner.set_locale(locale);
    }

    /// 取出待同步至浏览器系统剪贴板的文本。
    pub fn take_clipboard(&mut self) -> Option<String> {
        self.inner.take_clipboard()
    }

    /// 取出待在浏览器新标签页打开的外部 URL。
    pub fn take_open_url(&mut self) -> Option<String> {
        self.inner.take_open_url()
    }

    /// 返回当前光标对应的 CSS 名称。
    pub fn cursor_css(&self) -> String {
        self.inner.cursor_css().to_owned()
    }

    /// 载入指定内置主题及明暗变体并立即预览，返回完整状态 JSON。
    ///
    /// # Errors
    ///
    /// 当内置主题解析或校验失败时返回错误消息。
    pub fn load_builtin_theme(&mut self, id: &str, dark: bool) -> Result<String, JsValue> {
        self.inner
            .load_builtin_theme(id, dark)
            .map_err(|err| JsValue::from_str(&err))
    }

    /// 解析完整 `theme.toml` 并立即应用预览，返回完整状态 JSON。
    ///
    /// # Errors
    ///
    /// 当 TOML 不符合 `theme-v2` 规范时返回错误消息。
    pub fn apply_theme_toml(&mut self, toml: &str, dark: bool) -> Result<String, JsValue> {
        self.inner
            .apply_theme_toml(toml, dark)
            .map_err(|err| JsValue::from_str(&err))
    }

    /// 在 `base_toml` 上应用增量 JSON 补丁并立即预览，返回完整状态 JSON。
    ///
    /// # Errors
    ///
    /// 当补丁或结果主题非法时返回错误消息。
    pub fn apply_theme_patch(
        &mut self,
        base_toml: &str,
        dark: bool,
        patch_json: &str,
    ) -> Result<String, JsValue> {
        self.inner
            .apply_theme_patch(base_toml, dark, patch_json)
            .map_err(|err| JsValue::from_str(&err))
    }

    /// 基于 OKLCH 多维生成器随机或按锁部分重摇主题并立即预览，返回完整状态 JSON。
    ///
    /// # Errors
    ///
    /// 当锁参数非法或结果主题校验失败时返回错误消息。
    pub fn shuffle_theme(
        &mut self,
        base_toml: &str,
        dark: bool,
        seed: u64,
        locks_json: &str,
    ) -> Result<String, JsValue> {
        self.inner
            .shuffle_theme(base_toml, dark, seed, locks_json)
            .map_err(|err| JsValue::from_str(&err))
    }

    /// 切换预览区展示的文档场景。
    ///
    /// # Errors
    ///
    /// 未知场景时返回错误消息。
    pub fn open_preview_scene(&mut self, scene: &str, locale: &str) -> Result<(), JsValue> {
        self.inner
            .open_preview_scene(scene, locale)
            .map_err(|err| JsValue::from_str(&err))
    }

    /// 强制重新向渲染器应用当前主题字体链并触发重排重绘。
    pub fn reload_fonts(&mut self) {
        self.inner.reload_fonts();
    }

    /// 返回给定逻辑坐标处的界面元素区域矩形与关联主题 Token 列表 JSON。
    pub fn inspect_tokens_at(&self, x: f32, y: f32) -> String {
        self.inner.inspect_tokens_at(x, y)
    }

    /// 切换界面语言与示例工作区语言，同时保留当前预览主题。
    ///
    /// # Errors
    ///
    /// 未知场景时返回错误消息。
    pub fn switch_workspace_locale(&mut self, locale: &str, scene: &str) -> Result<(), JsValue> {
        let (root, _) = demo::seed_demo_workspace(locale);
        self.inner
            .set_workspace_locale(locale, root, scene)
            .map_err(|err| JsValue::from_str(&err))
    }

    /// 打开内存工作区中的指定文件并可选设置 Markdown 视图模式。
    ///
    /// # Errors
    ///
    /// 当视图模式未知时返回错误消息。
    pub fn open_workspace_file(&mut self, path: &str, mode: &str) -> Result<(), JsValue> {
        self.inner
            .open_workspace_file(path, mode)
            .map_err(|err| JsValue::from_str(&err))
    }

    /// 使用前端传入的文件列表重置内存工作区并打开指定初始文件，同时保留当前预览主题。
    ///
    /// # Errors
    ///
    /// 当 `files_json` 结构非法或视图模式未知时返回错误消息。
    pub fn load_custom_workspace(
        &mut self,
        locale: &str,
        root: &str,
        files_json: &str,
        initial_path: &str,
        initial_mode: &str,
    ) -> Result<(), JsValue> {
        self.inner
            .load_custom_workspace(locale, root, files_json, initial_path, initial_mode)
            .map_err(|err| JsValue::from_str(&err))
    }
}
