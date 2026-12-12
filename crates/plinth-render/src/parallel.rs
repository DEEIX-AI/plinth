//! 常驻行带线程池：在主线程与少量按需创建的辅助线程间并行混合像素行带。
//!
//! 线程池同一时刻只运行一个并行任务；当池正在执行任务时嵌套提交的新任务在调用方线程顺序执行。
//! `wasm32` 目标退化为纯单线程顺序执行。

#[cfg(not(target_arch = "wasm32"))]
mod pool {
    #![allow(unsafe_code)]

    use std::panic::AssertUnwindSafe;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Condvar, Mutex, MutexGuard, OnceLock, PoisonError};

    /// 最大并行线程数（含调用方线程）。
    const MAX_THREADS: usize = 4;

    /// 每个行带的最小重写像素工作量。
    const MIN_BAND_PIXELS: usize = 1 << 20;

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
}

#[cfg(target_arch = "wasm32")]
mod pool {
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
}

pub(crate) use pool::{bands, threads};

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
}
