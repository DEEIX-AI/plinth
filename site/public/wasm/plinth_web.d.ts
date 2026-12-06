/* tslint:disable */
/* eslint-disable */

/**
 * 面向浏览器的 Plinth 离屏应用句柄。
 */
export class PlinthWasm {
    free(): void;
    [Symbol.dispose](): void;
    /**
     * 关闭设置浮层。
     */
    close_settings(): void;
    /**
     * 返回当前光标对应的 CSS 名称。
     */
    cursor_css(): string;
    /**
     * 转发输入法提交文字。
     */
    ime_commit(text: string): void;
    /**
     * 转发输入法组字预览文字。
     */
    ime_preedit(text: string): void;
    /**
     * 转发键盘按下事件。
     */
    key_down(key: string, code: string, text: string, shift: boolean, ctrl: boolean, alt: boolean, meta: boolean, repeat: boolean): void;
    /**
     * 返回是否需要立刻重绘。
     */
    needs_redraw(): boolean;
    /**
     * 初始化内存示例工作区并创建指定尺寸、缩放倍率、明暗主题与语言版本的 Plinth 实例。
     *
     * # Errors
     *
     * 离屏渲染器初始化失败时返回错误消息。
     */
    constructor(width: number, height: number, scale: number, dark: boolean, locale: string);
    /**
     * 打开设置浮层并直接切换到「连接 Agent」页。
     */
    open_settings_agent(): void;
    /**
     * 渲染当前帧并返回 RGBA8 像素数组，供 HTML5 Canvas `ImageData` 直接呈现。
     */
    paint_rgba(): Uint8Array;
    /**
     * 注入剪贴板文本并执行粘贴。
     */
    paste_text(text: string): void;
    /**
     * 返回当前物理像素高度。
     */
    pixel_height(): number;
    /**
     * 返回当前物理像素宽度。
     */
    pixel_width(): number;
    /**
     * 转发鼠标按下。
     */
    pointer_down(button: number, x: number, y: number): void;
    /**
     * 通知画布指针离开。
     */
    pointer_leave(): void;
    /**
     * 转发鼠标或触摸指针移动（逻辑像素）。
     */
    pointer_move(x: number, y: number): void;
    /**
     * 转发鼠标松开。
     */
    pointer_up(button: number, x: number, y: number): void;
    /**
     * 仅当需要重绘时更新内部 RGBA8 像素缓冲，避免空闲帧和无效悬停拷贝整屏像素。
     */
    render_if_dirty(): boolean;
    /**
     * 调整画布逻辑尺寸与设备像素比。
     */
    resize(width: number, height: number, scale: number): void;
    /**
     * 返回内部 RGBA8 像素缓冲的字节长度。
     */
    rgba_len(): number;
    /**
     * 返回内部 RGBA8 像素缓冲在 Wasm 线性内存中的字节偏移，供 JS 零拷贝构造 `ImageData`。
     */
    rgba_ptr(): number;
    /**
     * 切换深色或浅色外观。
     */
    set_dark(dark: boolean): void;
    /**
     * 切换界面语言并更新内存工作区文本。
     */
    set_locale(locale: string): void;
    /**
     * 取出待同步至浏览器系统剪贴板的文本。
     */
    take_clipboard(): string | undefined;
    /**
     * 取出待在浏览器新标签页打开的外部 URL。
     */
    take_open_url(): string | undefined;
    /**
     * 推进应用定时状态与动画，返回建议下次唤醒毫秒数（`0` 表示立即重绘，`-1` 表示空闲）。
     */
    tick(): number;
    /**
     * 转发滚轮/触控板滚动增量（物理像素）。
     */
    wheel(dx: number, dy: number): void;
}

/**
 * 向底层 `plinth-render` 字体系统注册一枚由前端加载的 TTF/OTF 字体字节流。
 *
 * `role` 支持 `"ui"`、`"ui-bold"`、`"ui-italic"`、`"mono"`、`"mono-bold"`、`"mono-italic"`、
 * `"cjk"`、`"math"`。
 *
 * # Errors
 *
 * 当 `role` 未知或字体二进制为空时返回 `JsValue` 错误。
 */
export function register_font(role: string, bytes: Uint8Array | number[]): void;

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly __wbg_plinthwasm_free: (a: number, b: number) => void;
    readonly plinthwasm_close_settings: (a: number) => void;
    readonly plinthwasm_cursor_css: (a: number, b: number) => void;
    readonly plinthwasm_ime_commit: (a: number, b: number, c: number) => void;
    readonly plinthwasm_ime_preedit: (a: number, b: number, c: number) => void;
    readonly plinthwasm_key_down: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number, k: number, l: number) => void;
    readonly plinthwasm_needs_redraw: (a: number) => number;
    readonly plinthwasm_new: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => void;
    readonly plinthwasm_open_settings_agent: (a: number) => void;
    readonly plinthwasm_paint_rgba: (a: number, b: number) => void;
    readonly plinthwasm_paste_text: (a: number, b: number, c: number) => void;
    readonly plinthwasm_pixel_height: (a: number) => number;
    readonly plinthwasm_pixel_width: (a: number) => number;
    readonly plinthwasm_pointer_down: (a: number, b: number, c: number, d: number) => void;
    readonly plinthwasm_pointer_leave: (a: number) => void;
    readonly plinthwasm_pointer_move: (a: number, b: number, c: number) => void;
    readonly plinthwasm_pointer_up: (a: number, b: number, c: number, d: number) => void;
    readonly plinthwasm_render_if_dirty: (a: number) => number;
    readonly plinthwasm_resize: (a: number, b: number, c: number, d: number) => void;
    readonly plinthwasm_rgba_len: (a: number) => number;
    readonly plinthwasm_rgba_ptr: (a: number) => number;
    readonly plinthwasm_set_dark: (a: number, b: number) => void;
    readonly plinthwasm_set_locale: (a: number, b: number, c: number) => void;
    readonly plinthwasm_take_clipboard: (a: number, b: number) => void;
    readonly plinthwasm_take_open_url: (a: number, b: number) => void;
    readonly plinthwasm_tick: (a: number) => number;
    readonly plinthwasm_wheel: (a: number, b: number, c: number) => void;
    readonly register_font: (a: number, b: number, c: number, d: number, e: number) => void;
    readonly __wasm_bindgen_func_elem_16998: (a: number, b: number, c: number, d: any) => void;
    readonly __wbindgen_export: (a: number, b: number) => number;
    readonly __wbindgen_export2: (a: number, b: number, c: number, d: number) => number;
    readonly __wbindgen_export3: (a: number, b: number, c: number) => void;
    readonly __wbindgen_export4: (a: number) => void;
    readonly __wbindgen_export5: () => number;
    readonly __wbindgen_externrefs: WebAssembly.Table;
    readonly __wbindgen_export6: (a: number, b: number) => void;
    readonly __wbindgen_add_to_stack_pointer: (a: number) => number;
    readonly __wbindgen_export7: (a: number) => void;
    readonly __wbindgen_start: () => void;
}

export type SyncInitInput = BufferSource | WebAssembly.Module;

/**
 * Instantiates the given `module`, which can either be bytes or
 * a precompiled `WebAssembly.Module`.
 *
 * @param {{ module: SyncInitInput }} module - Passing `SyncInitInput` directly is deprecated.
 *
 * @returns {InitOutput}
 */
export function initSync(module: { module: SyncInitInput } | SyncInitInput): InitOutput;

/**
 * If `module_or_path` is {RequestInfo} or {URL}, makes a request and
 * for everything else, calls `WebAssembly.instantiate` directly.
 *
 * @param {{ module_or_path: InitInput | Promise<InitInput> }} module_or_path - Passing `InitInput` directly is deprecated.
 *
 * @returns {Promise<InitOutput>}
 */
export default function __wbg_init (module_or_path?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>): Promise<InitOutput>;
