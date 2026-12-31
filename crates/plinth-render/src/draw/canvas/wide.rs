//! 画布上按整段像素混合的循环。
//!
//! 这些循环没有分支，可以被向量化。x86-64 的基线指令集没有 32 位向量乘法，向量化的收益有限，
//! 因此同一份循环再按 AVX2 编译一份，运行时检测到 CPU 支持时使用；AArch64 上较宽的不透明字形另用 NEON。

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

/// 不透明字色按蒙版覆盖率混合。NEON 一次处理 8 个像素，四个通道分别在 16 位内计算。
#[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
fn coverage_neon(
    dst: &mut [u32],
    mask: &[u8],
    (dst_stride, mask_stride): (usize, usize),
    (cols, rows): (usize, usize),
    color: u32,
) {
    use core::arch::aarch64::*;

    // SAFETY: 本函数仅在目标支持 NEON 时编译。按内存中的通道顺序广播字色。
    let ink = color.to_ne_bytes().map(|c| unsafe { vdup_n_u8(c) });
    let blend8 = |out: &[u32; 8], coverage: &[u8; 8]| {
        // SAFETY: 两个定长块分别提供 8 个 u32 和 8 个 u8 的只读访问。
        unsafe {
            let a = vld1_u8(coverage.as_ptr());
            let inv = vmvn_u8(a);
            let bg = vld4_u8(out.as_ptr().cast());
            let blend = |d, s| {
                let x = vmlal_u8(vmull_u8(d, inv), s, a);
                // x <= 255²。两次舍入等价于 div255 的 (x + 128 + ((x + 128) >> 8)) >> 8。
                vraddhn_u16(x, vrshrq_n_u16::<8>(x))
            };
            uint8x8x4_t(
                blend(bg.0, ink[0]),
                blend(bg.1, ink[1]),
                blend(bg.2, ink[2]),
                blend(bg.3, ink[3]),
            )
        }
    };
    let store = |out: &mut [u32; 8], result| {
        // SAFETY: 只写入当前块的 32 字节，不要求向量对齐。
        unsafe { vst4_u8(out.as_mut_ptr().cast(), result) };
    };
    for y in 0..rows {
        let dst_row = &mut dst[y * dst_stride..][..cols];
        let mask_row = &mask[y * mask_stride..][..cols];
        // 行尾不足 8 个像素时向前借位。必须先用原底色算好末块，再覆盖重叠位置，
        // 否则相交像素会混合两次。所有读取、写入仍限于裁剪后的可见行。
        let end = (!cols.is_multiple_of(8)).then(|| {
            blend8(
                dst_row.last_chunk().unwrap(),
                mask_row.last_chunk().unwrap(),
            )
        });
        let (pixels, _) = dst_row.as_chunks_mut::<8>();
        let (weights, _) = mask_row.as_chunks::<8>();
        for (out, coverage) in pixels.iter_mut().zip(weights) {
            let result = blend8(out, coverage);
            store(out, result);
        }
        if let Some(result) = end {
            store(dst_row.last_chunk_mut().unwrap(), result);
        }
    }
}

wide! {
    /// 把不透明颜色 `color` 按 8 位覆盖率蒙版 `mask` 叠到 `dst`（`dims = (cols, rows)`）。
    ///
    /// 内循环无分支、无查表，在 x86-64 上按 AVX2 向量化、在其他架构上自动向量化，
    /// 显著降低宽幅 CJK 字形等大面积覆盖率蒙版的逐像素混色开销。
    fn coverage_opaque(
        dst: &mut [u32],
        mask: &[u8],
        strides: (usize, usize),
        dims: (usize, usize),
        color: u32,
    ) {
        // 窄字形（如 1× 的正文）上，分离通道与处理行尾的开销会抵消并行收益。
        // 每行至少有三个完整的八像素块时才切换。
        #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
        if dims.0 >= 24 {
            return coverage_neon(dst, mask, strides, dims, color);
        }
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
