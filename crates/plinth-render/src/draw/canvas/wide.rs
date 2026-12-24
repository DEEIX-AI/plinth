//! 画布上按整段像素混合的循环。
//!
//! 这些循环没有分支，可以被向量化。x86-64 的基线指令集没有 32 位向量乘法，向量化的收益有限，
//! 因此同一份循环再按 AVX2 编译一份，运行时检测到 CPU 支持时使用；其他架构只有一份。

#![allow(
    unsafe_code,
    reason = "SIMD pixel compositing requires unsafe intrinsics"
)]

use super::{div255, lerp, mix, mix_pre};

/// 定义一个按整段像素处理的函数，见模块说明。
macro_rules! wide {
    ($(#[$doc:meta])* fn $name:ident($($arg:ident: $ty:ty),* $(,)?) $body:block) => {
        $(#[$doc])*
        pub(super) fn $name($($arg: $ty),*) {
            #[inline(always)]
            fn body($($arg: $ty),*) $body

            #[cfg(target_arch = "x86_64")]
            {
                #[target_feature(enable = "avx2")]
                fn avx2($($arg: $ty),*) {
                    body($($arg),*)
                }

                if std::is_x86_feature_detected!("avx2") {
                    // SAFETY: 上一行已确认 CPU 支持 AVX2。
                    return unsafe { avx2($($arg),*) };
                }
            }
            body($($arg),*)
        }
    };
}

wide! {
    /// 按透明度 `sa` 把 `color` 的颜色叠到 `row` 的每个像素上，见 [`mix`]。
    fn mix_span(row: &mut [u32], color: u32, sa: u32) {
        for p in row {
            *p = mix(*p, color, sa);
        }
    }
}

wide! {
    /// 按透明度 `sa` 把 `color` 的颜色叠到 `src` 的每个像素上并写入 `out`，见 [`mix`]。
    fn mix_from(out: &mut [u32], src: &[u32], color: u32, sa: u32) {
        for (p, &s) in out.iter_mut().zip(src) {
            *p = mix(s, color, sa);
        }
    }
}

wide! {
    /// 让 `out` 的每个像素等于 `first` 的对应像素按权重 `a` 向 `second` 过渡的结果。
    fn lerp_rows(out: &mut [u32], first: &[u32], second: &[u32], a: u32) {
        for ((p, &f), &s) in out.iter_mut().zip(first).zip(second) {
            *p = lerp(f, s, a);
        }
    }
}

wide! {
    /// 把 `top` 的每个像素按权重 `a` 叠到 `row` 的对应像素上。
    fn lerp_onto(row: &mut [u32], top: &[u32], a: u32) {
        for (p, &t) in row.iter_mut().zip(top) {
            *p = lerp(*p, t, a);
        }
    }
}

wide! {
    /// 按各自的权重 `weights` 混合 `first` 和 `second` 的对应像素并直接写入 `row`（不透明快路径）。
    fn lerp_pairs(row: &mut [u32], first: &[u32], second: &[u32], weights: &[u32]) {
        for (((p, &f), &s), &w) in row.iter_mut().zip(first).zip(second).zip(weights) {
            *p = lerp(f, s, w);
        }
    }
}

wide! {
    /// 按各自的权重 `weights` 混合 `first` 和 `second` 的对应像素，再按权重 `a` 叠到 `row` 上。
    fn lerp_pairs_onto(
        row: &mut [u32],
        first: &[u32],
        second: &[u32],
        weights: &[u32],
        a: u32,
    ) {
        for (((p, &f), &s), &w) in row.iter_mut().zip(first).zip(second).zip(weights) {
            *p = lerp(*p, lerp(f, s, w), a);
        }
    }
}

wide! {
    /// 把不透明颜色 `color` 按 8 位覆盖率蒙版 `mask` 叠到 `dst`（`dims = (cols, rows)`）。
    ///
    /// 内循环无分支、无查表，在 x86-64 上按 AVX2 向量化、在 ARM64 上按 NEON 自动向量化，
    /// 显著降低宽幅 CJK 字形等大面积覆盖率蒙版的逐像素混色开销。
    fn coverage_opaque(
        dst: &mut [u32],
        mask: &[u8],
        strides: (usize, usize),
        dims: (usize, usize),
        color: u32,
    ) {
        let (dst_stride, mask_stride) = strides;
        let (cols, rows) = dims;
        let src_rb = color & 0x00ff_00ff;
        let src_g = (color >> 8) & 0xff;
        let mut dst_off = 0;
        let mut src_off = 0;

        for _ in 0..rows {
            let dst_row = &mut dst[dst_off..dst_off + cols];
            let mask_row = &mask[src_off..src_off + cols];
            for (p, &m) in dst_row.iter_mut().zip(mask_row) {
                *p = mix_pre(*p, src_rb, src_g, u32::from(m));
            }
            dst_off += dst_stride;
            src_off += mask_stride;
        }
    }
}

wide! {
    /// 把半透明颜色 `color`（不透明度 `alpha`）按 8 位覆盖率蒙版 `mask` 叠到 `dst`。
    fn coverage_alpha(
        dst: &mut [u32],
        mask: &[u8],
        strides: (usize, usize),
        dims: (usize, usize),
        color: u32,
        alpha: u32,
    ) {
        let (dst_stride, mask_stride) = strides;
        let (cols, rows) = dims;
        let src_rb = color & 0x00ff_00ff;
        let src_g = (color >> 8) & 0xff;
        let mut dst_off = 0;
        let mut src_off = 0;

        for _ in 0..rows {
            let dst_row = &mut dst[dst_off..dst_off + cols];
            let mask_row = &mask[src_off..src_off + cols];
            for (p, &m) in dst_row.iter_mut().zip(mask_row) {
                let sa = div255(alpha * u32::from(m));
                *p = mix_pre(*p, src_rb, src_g, sa);
            }
            dst_off += dst_stride;
            src_off += mask_stride;
        }
    }
}
