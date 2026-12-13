//! `frame_log` 的测试：分阶段耗时、指针等待间隔、慢帧环形缓冲上限与诊断报告。

use super::*;

fn make_log(enabled: bool) -> FrameLog {
    let mut log = FrameLog::from_env();
    log.enabled = enabled;
    log
}

#[test]
fn pointer_moves_are_timed_until_the_next_frame() {
    let ms = Duration::from_millis;
    let mut log = make_log(true);
    // 一帧之前的两次移动只记一次，从较早的一次算起；没有移动的帧不记间隔。
    log.pointer_moved();
    let first = log.moved;
    log.pointer_moved();
    assert_eq!(log.moved, first);
    assert_eq!(log.time_query(|| 7), 7);
    log.frame_skipped();
    log.record(FramePhases::total_only(ms(5)), ms(16), (100, 100), 2);
    log.record(FramePhases::total_only(ms(5)), ms(16), (100, 100), 0);
    assert_eq!((log.waits.len(), log.moved), (1, None));
    assert_eq!((log.queries.get().0, log.skipped, log.reclaimed), (1, 1, 2));

    // 未启用时都不记录，查询照常执行。
    let mut off = make_log(false);
    off.pointer_moved();
    off.frame_skipped();
    assert_eq!(off.time_query(|| 7), 7);
    assert_eq!((off.moved, off.skipped, off.queries.get().0), (None, 0, 0));
}
