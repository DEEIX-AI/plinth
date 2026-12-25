//! 常驻行带线程池：在主线程与少量按需创建的辅助线程间并行混合像素行带。
//!
//! 线程池同一时刻只运行一个并行任务；当池正在执行任务时嵌套提交的新任务在调用方线程顺序执行。
//! `wasm32` 目标退化为纯单线程顺序执行。

#[cfg(not(target_arch = "wasm32"))]
mod pool {
    #![allow(
        unsafe_code,
        reason = "lock-free tiled rasterization writes to disjoint slices"
    )]

    use std::ops::Range;
    use std::panic::AssertUnwindSafe;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Condvar, Mutex, MutexGuard, OnceLock, PoisonError};

    /// 最大并行线程数（含调用方线程）。
    const MAX_THREADS: usize = 4;

    /// 每个行带的最小重写像素工作量。
    const MIN_BAND_PIXELS: usize = 1 << 20;

    /// 启动多线程并行搬运所需的最小移动像素量。
    const MIN_MOVE_PIXELS: usize = 1 << 20;

    /// 相邻行带接缝临时缓冲允许占用的最大像素数。
    const MAX_SEAM_PIXELS: usize = 1 << 20;

    /// 辅助线程栈大小（字节）；仅运行像素混合循环，256 KiB 足够。
    const STACK_SIZE: usize = 256 << 10;

    /// 可供多线程各自写入互不重叠切片的像素缓冲基址包装。
    struct Base(*mut u32);

    // SAFETY: 调用方保证为每个线程分配互不重叠的 `start..end` 切片。
    unsafe impl Sync for Base {}

    impl Base {
        /// 返回偏移 `offset` 个 `u32` 处的指针，使闭包仅捕获 `Base` 而非裸指针。
        fn at(&self, offset: usize) -> *mut u32 {
            self.0.wrapping_add(offset)
        }
    }

    /// 对 `0..count` 的每个下标调用一次 `run`。
    #[derive(Clone, Copy)]
    struct Job {
        run: &'static (dyn Fn(usize) + Sync),
        count: usize,
    }

    #[derive(Default)]
    struct Slot {
        job: Option<Job>,
        serial: u64,
        active: usize,
        panic: Option<Box<dyn std::any::Any + Send>>,
    }

    struct Pool {
        slot: Mutex<Slot>,
        wake: Condvar,
        idle: Condvar,
        next: AtomicUsize,
        gate: Mutex<()>,
        helpers: usize,
    }

    fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
        mutex.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 单核或无法创建线程时返回 `None`。
    fn pool() -> Option<&'static Pool> {
        static POOL: OnceLock<Option<&'static Pool>> = OnceLock::new();
        *POOL.get_or_init(|| {
            let cores = std::thread::available_parallelism().map_or(1, usize::from);
            let wanted = cores.min(MAX_THREADS).saturating_sub(1);
            if wanted == 0 {
                return None;
            }
            let pool: &'static mut Pool = Box::leak(Box::new(Pool {
                slot: Mutex::default(),
                wake: Condvar::new(),
                idle: Condvar::new(),
                next: AtomicUsize::new(0),
                gate: Mutex::new(()),
                helpers: 0,
            }));
            let handles: Vec<_> = (0..wanted)
                .map(|_| std::sync::mpsc::sync_channel::<&'static Pool>(1))
                .filter_map(|(send, receive)| {
                    let builder = std::thread::Builder::new()
                        .name("plinth-paint".to_owned())
                        .stack_size(STACK_SIZE);
                    let spawned = builder.spawn(move || {
                        if let Ok(pool) = receive.recv() {
                            work(pool);
                        }
                    });
                    spawned.ok().map(|_| send)
                })
                .collect();
            pool.helpers = handles.len();
            let pool: &'static Pool = pool;
            for send in handles {
                let _ = send.send(pool);
            }
            (pool.helpers > 0).then_some(pool)
        })
    }

    /// 返回可用线程数（含调用方），首次调用时惰性创建辅助线程。
    pub(crate) fn threads() -> usize {
        pool().map_or(1, |pool| pool.helpers + 1)
    }

    fn claim(pool: &Pool, job: Job) {
        loop {
            let index = pool.next.fetch_add(1, Ordering::Relaxed);
            if index >= job.count {
                break;
            }
            (job.run)(index);
        }
    }

    fn work(pool: &'static Pool) {
        struct Leave(&'static Pool);
        impl Drop for Leave {
            fn drop(&mut self) {
                lock(&self.0.slot).active -= 1;
                self.0.idle.notify_all();
            }
        }

        let mut seen = 0;
        loop {
            let job = {
                let mut slot = lock(&pool.slot);
                loop {
                    match slot.job {
                        Some(job) if slot.serial != seen => {
                            seen = slot.serial;
                            slot.active += 1;
                            break job;
                        }
                        _ => slot = pool.wake.wait(slot).unwrap_or_else(PoisonError::into_inner),
                    }
                }
            };
            let _leave = Leave(pool);
            let claimed = std::panic::catch_unwind(AssertUnwindSafe(|| claim(pool, job)));
            if let Err(payload) = claimed {
                lock(&pool.slot).panic.get_or_insert(payload);
            }
        }
    }

    fn run(count: usize, f: &(dyn Fn(usize) + Sync)) {
        struct Finish<'p>(&'p Pool);
        impl Drop for Finish<'_> {
            fn drop(&mut self) {
                let mut slot = lock(&self.0.slot);
                slot.job = None;
                while slot.active > 0 {
                    slot = (self.0.idle.wait(slot)).unwrap_or_else(PoisonError::into_inner);
                }
            }
        }

        let serial = || (0..count).for_each(f);
        let Some(pool) = pool().filter(|_| count > 1) else {
            return serial();
        };
        let Ok(_gate) = pool.gate.try_lock() else {
            return serial();
        };
        // SAFETY: 仅延长引用生命周期；`Finish` 会在 `run` 返回前（含 panic 展开时）撤回任务并等待
        // 所有在 `slot` 锁下登记过的辅助线程离开，因此 `f` 在全部调用期间始终有效。
        let run = unsafe {
            std::mem::transmute::<&(dyn Fn(usize) + Sync), &'static (dyn Fn(usize) + Sync)>(f)
        };
        let job = Job { run, count };
        pool.next.store(0, Ordering::Relaxed);
        {
            let mut slot = lock(&pool.slot);
            slot.job = Some(job);
            slot.serial += 1;
            slot.panic = None;
        }
        pool.wake.notify_all();
        let finish = Finish(pool);
        claim(pool, job);
        drop(finish);
        if let Some(payload) = lock(&pool.slot).panic.take() {
            std::panic::resume_unwind(payload);
        }
    }

    /// 把每行 `stride` 个像素的 `px` 切分为至多 `threads` 个行带，对每个行带调用 `f(first_row, band)`。
    ///
    /// `work` 为按重写像素折算的工作量，用于限制最多拆分的行带数（`work / MIN_BAND_PIXELS`）。
    pub(crate) fn bands(
        px: &mut [u32],
        stride: usize,
        threads: usize,
        work: usize,
        f: impl Fn(usize, &mut [u32]) + Sync,
    ) {
        if stride == 0 {
            return;
        }
        let rows = px.len() / stride;
        let count = threads.min(work / MIN_BAND_PIXELS).min(rows);
        if count <= 1 {
            return f(0, px);
        }
        let per = rows.div_ceil(count);
        let (base, len) = (Base(px.as_mut_ptr()), px.len());
        run(count, &|index| {
            let start = index * per * stride;
            let end = if index + 1 == count {
                len
            } else {
                ((index + 1) * per * stride).min(len)
            };
            if start >= end {
                return;
            }
            // SAFETY: `px` 在 `run` 返回前被独占借用；每个 `index` 仅被认领一次，且各 `start..end`
            // 区间互不重叠，因此切片不会产生别名冲突。
            let band = unsafe { std::slice::from_raw_parts_mut(base.at(start), end - start) };
            f(index * per, band);
        });
    }

    /// 把 `rows` 范围内列 `x0..x0 + width` 的像素纵向移动 `dy` 行（正数向下，负数向上）。
    ///
    /// 各行带在自身内部并行拷贝；会读取相邻行带并被其覆盖的 `|dy|` 行接缝先保存到 `seam`。
    /// 当移动面积太小、行带高度不足或超出接缝/缓冲边界时返回 `false` 且不修改 `px`。
    pub(crate) fn move_rows(
        px: &mut [u32],
        stride: usize,
        threads: usize,
        (x0, width): (usize, usize),
        rows: Range<usize>,
        dy: i32,
        seam: &mut Vec<u32>,
    ) -> bool {
        let (shift, count) = (dy.unsigned_abs() as usize, rows.len());
        let tiles = threads
            .min(width.saturating_mul(count) / MIN_MOVE_PIXELS)
            .min(MAX_THREADS);
        if width == 0 || shift == 0 || tiles <= 1 {
            return false;
        }
        let band = count.div_ceil(tiles);
        // 每个行带至少自行复制一行，最后一行带不额外吃入下一接缝之后再写入。
        let last = count.checked_sub((tiles - 1) * band);
        if band <= shift || last.is_none_or(|last| last < shift) {
            return false;
        }
        let seam_len = (tiles - 1) * shift * width;
        let Some(from) = rows.start.checked_add_signed(-(dy as isize)) else {
            return false;
        };
        let end = rows.end.max(from + count);
        if seam_len > MAX_SEAM_PIXELS || (end - 1) * stride + x0 + width > px.len() {
            return false;
        }

        // 保存相邻行带交界处会被对方先行改写的 `shift` 行像素。
        seam.clear();
        for b in 0..tiles - 1 {
            let meet = rows.start + (b + 1) * band;
            let first = if dy < 0 { meet } else { meet - shift };
            for y in first..first + shift {
                seam.extend_from_slice(&px[y * stride + x0..][..width]);
            }
        }
        let (base, seam) = (Base(px.as_mut_ptr()), &seam[..]);
        let saved = |b: usize| &seam[b * shift * width..][..shift * width];
        run(tiles, &|t| {
            let y0 = rows.start + t * band;
            let y1 = (y0 + band).min(rows.end);
            // SAFETY: 行带 `t` 只写入 `y0..y1` 行，读取范围均在已校验的 `px` 与只读 `seam` 内，
            // 且各行带目标行范围互不重叠。
            unsafe {
                if dy < 0 {
                    let own = if t + 1 == tiles {
                        y1 - y0
                    } else {
                        y1 - y0 - shift
                    };
                    copy_rows(&base, stride, (x0, width), y0 + shift, y0, own);
                    if t + 1 < tiles {
                        write_rows(&base, stride, (x0, width), y0 + own, saved(t));
                    }
                } else {
                    let own = if t == 0 { y1 - y0 } else { y1 - y0 - shift };
                    copy_rows(&base, stride, (x0, width), y1 - own - shift, y1 - own, own);
                    if t > 0 {
                        write_rows(&base, stride, (x0, width), y0, saved(t - 1));
                    }
                }
            }
        });
        true
    }

    /// 把列 `x0..x0 + width` 从 `from` 起连续 `count` 行复制到 `to`。
    ///
    /// # Safety
    ///
    /// 源与目标行区间都必须在缓冲范围内，且调用期间无其他线程同时访问这些区间。
    unsafe fn copy_rows(
        base: &Base,
        stride: usize,
        (x0, width): (usize, usize),
        from: usize,
        to: usize,
        count: usize,
    ) {
        let row = |y: usize| y * stride + x0;
        // SAFETY: 由调用方保证不越界且无并发访问；`std::ptr::copy` 允许同缓冲重叠区域。
        unsafe {
            if x0 == 0 && width == stride {
                std::ptr::copy(base.at(row(from)), base.at(row(to)), count * stride);
            } else if to < from {
                for r in 0..count {
                    std::ptr::copy(base.at(row(from + r)), base.at(row(to + r)), width);
                }
            } else {
                for r in (0..count).rev() {
                    std::ptr::copy(base.at(row(from + r)), base.at(row(to + r)), width);
                }
            }
        }
    }

    /// 将 `rows`（每行 `width` 像素）从第 `to` 行、`x0` 列起写入画布。
    ///
    /// # Safety
    ///
    /// 目标行区间必须在缓冲内，且调用期间无其他线程同时访问。
    unsafe fn write_rows(
        base: &Base,
        stride: usize,
        (x0, width): (usize, usize),
        to: usize,
        rows: &[u32],
    ) {
        for (r, row) in rows.chunks_exact(width).enumerate() {
            // SAFETY: 由调用方保证目标切片独占且不与只读临时缓冲 `rows` 重叠。
            unsafe {
                std::ptr::copy_nonoverlapping(row.as_ptr(), base.at((to + r) * stride + x0), width)
            };
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod pool {
    use std::ops::Range;

    /// `wasm32` 目标始终使用单线程顺序执行。
    pub(crate) fn threads() -> usize {
        1
    }

    /// `wasm32` 目标直接顺序执行整个画布行带。
    pub(crate) fn bands(
        px: &mut [u32],
        _stride: usize,
        _threads: usize,
        _work: usize,
        f: impl Fn(usize, &mut [u32]) + Sync,
    ) {
        f(0, px);
    }

    /// `wasm32` 目标退回串行 `copy_within` 路径。
    pub(crate) fn move_rows(
        _px: &mut [u32],
        _stride: usize,
        _threads: usize,
        _columns: (usize, usize),
        _rows: Range<usize>,
        _dy: i32,
        _seam: &mut Vec<u32>,
    ) -> bool {
        false
    }
}

pub(crate) use pool::{bands, move_rows, threads};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bands_cover_every_pixel_once() {
        let (stride, rows) = (1600, 1000);
        let mut px = vec![0u32; stride * rows];
        bands(&mut px, stride, 4, 8 << 20, |first, band| {
            for (r, row) in band.chunks_exact_mut(stride).enumerate() {
                row.fill((first + r) as u32 + 1);
            }
        });
        for r in 0..rows {
            assert!(
                px[r * stride..(r + 1) * stride]
                    .iter()
                    .all(|&p| p == r as u32 + 1)
            );
        }
    }

    #[test]
    fn nested_bands_fall_back_to_serial_without_deadlock() {
        let (stride, rows) = (1600, 1000);
        let mut px = vec![0u32; stride * rows];
        bands(&mut px, stride, 4, 8 << 20, |first, band| {
            bands(band, stride, 4, 8 << 20, |inner, slice| {
                for (r, row) in slice.chunks_exact_mut(stride).enumerate() {
                    row.fill((first + inner + r) as u32 + 7);
                }
            });
        });
        for r in 0..rows {
            assert!(
                px[r * stride..(r + 1) * stride]
                    .iter()
                    .all(|&p| p == r as u32 + 7)
            );
        }
    }

    #[test]
    fn move_rows_up_and_down_matches_serial_copy_bit_for_bit() {
        let (stride, height) = (1600, 1500);
        let (x0, width) = (40, 1500);
        let src: Vec<u32> = (0..stride * height)
            .map(|i| (i as u32).wrapping_mul(2654435761))
            .collect();

        for (dy, rows) in [(-17, 30..1450), (23, 30..1450)] {
            let mut par = src.clone();
            let mut serial = src.clone();
            let mut seam = Vec::new();
            let moved = move_rows(
                &mut par,
                stride,
                4,
                (x0, width),
                rows.clone(),
                dy,
                &mut seam,
            );
            assert!(moved);

            let copy_row = |buf: &mut [u32], y: usize| {
                let from = (y as isize - dy as isize) as usize * stride + x0;
                buf.copy_within(from..from + width, y * stride + x0);
            };
            if dy > 0 {
                for y in rows.clone().rev() {
                    copy_row(&mut serial, y);
                }
            } else {
                for y in rows.clone() {
                    copy_row(&mut serial, y);
                }
            }
            assert_eq!(par, serial, "mismatch for dy={dy}");
        }
    }
}
