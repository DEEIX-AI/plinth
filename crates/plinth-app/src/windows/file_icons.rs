//! 由 Windows Shell 查询文件类型的图标。在独立线程上调用，不访问实际路径。

#![allow(unsafe_code)]

use std::ptr::null_mut;

use plinth_preview::image::Pixels;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, GdiFlush, SelectObject,
};
use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL};
use windows_sys::Win32::UI::Shell::{
    SHFILEINFOW, SHGFI_ICON, SHGFI_USEFILEATTRIBUTES, SHGetFileInfoW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{DI_NORMAL, DestroyIcon, DrawIconEx, HICON};

pub(crate) fn file_icon(extension: Option<&str>) -> Option<Pixels> {
    let (name, attrs) = match extension {
        None => ("folder".to_owned(), FILE_ATTRIBUTE_DIRECTORY),
        Some("") => ("file".to_owned(), FILE_ATTRIBUTE_NORMAL),
        Some(ext) => (format!("file.{ext}"), FILE_ATTRIBUTE_NORMAL),
    };
    let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
    // SAFETY: 在同一工作线程配对初始化和释放 COM。Shell 只读取以 NUL 结尾的模拟文件名和属性，
    // 写入指定大小的结构。成功取得的 HICON 在绘制后释放一次。
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok()?;
        let mut info: SHFILEINFOW = std::mem::zeroed();
        let found = SHGetFileInfoW(
            name.as_ptr(),
            attrs,
            &mut info,
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_USEFILEATTRIBUTES,
        );
        let icon = info.hIcon;
        let pixels = if found == 0 || icon.is_null() {
            None
        } else {
            let pixels = rasterize(icon);
            DestroyIcon(icon);
            pixels
        };
        CoUninitialize();
        pixels
    }
}

fn rasterize(icon: HICON) -> Option<Pixels> {
    const SIDE: i32 = 32;
    const LEN: usize = (SIDE * SIDE * 4) as usize;
    // SAFETY: 32 位顶向下 DIB，每行恰好 4 × SIDE 字节。读出前刷新 GDI，
    // 先恢复选入的旧位图，再依次释放临时位图和内存设备上下文。
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return None;
        }
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: SIDE,
            biHeight: -SIDE,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..info.bmiHeader
        };
        let mut ptr = null_mut();
        let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut ptr, null_mut(), 0);
        if bmp.is_null() {
            DeleteDC(dc);
            return None;
        }
        let previous = SelectObject(dc, bmp);
        let mut rgba = Vec::new();
        if !previous.is_null() && !ptr.is_null() {
            let bytes = ptr.cast::<u8>();
            bytes.write_bytes(0, LEN);
            if DrawIconEx(dc, 0, 0, icon, SIDE, SIDE, 0, null_mut(), DI_NORMAL) != 0 {
                GdiFlush();
                rgba = std::slice::from_raw_parts(bytes, LEN).to_vec();
            }
        }
        if !previous.is_null() {
            SelectObject(dc, previous);
        }
        DeleteObject(bmp);
        DeleteDC(dc);
        if !rgba.as_chunks::<4>().0.iter().any(|p| p[3] > 0) {
            return None;
        }
        for pixel in rgba.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        crate::app::file_icons::unpremultiply(&mut rgba);
        Some(Pixels {
            width: SIDE as u32,
            height: SIDE as u32,
            rgba,
        })
    }
}
