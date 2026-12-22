//! 高于 120 Hz 的窗口共享一个运行循环。创建和释放都在主线程，
//! 线程本身既不引用窗口，也不等待主线程。

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyObject, Bool, NSObject};
use objc2::{ClassType, class, define_class, msg_send, sel};

pub(super) struct RefreshThread {
    thread: Retained<AnyObject>,
}

impl RefreshThread {
    pub(super) fn shared() -> Option<Rc<Self>> {
        thread_local! {
            static SHARED: RefCell<Weak<RefreshThread>> = const { RefCell::new(Weak::new()) };
        }
        SHARED.with_borrow_mut(|shared| {
            if let Some(clock) = shared.upgrade() {
                return Some(clock);
            }
            let run = block2::RcBlock::new(run_loop);
            // SAFETY: NSThread 复制无捕获的 void block，start 只调用一次。
            let thread = unsafe {
                let thread: Option<Retained<AnyObject>> =
                    msg_send![msg_send![class!(NSThread), alloc], initWithBlock: &*run];
                let thread = thread?;
                let _: () = msg_send![&*thread, start];
                thread
            };
            let clock = Rc::new(Self { thread });
            *shared = Rc::downgrade(&clock);
            Some(clock)
        })
    }

    pub(super) fn bind(&self, link: &AnyObject) {
        // SAFETY: 初次绑定在所属线程完成后才允许启动或销毁链接。此时不持有任何回调锁。
        unsafe {
            let _: () = msg_send![PlinthRefreshLoop::class(), performSelector: sel!(plinthBind:),
                onThread: &*self.thread, withObject: link, waitUntilDone: Bool::YES];
        }
    }
}

impl Drop for RefreshThread {
    fn drop(&mut self) {
        // SAFETY: 最后一个链接已经失效。异步投递到旧线程本身，唤醒阻塞的运行循环，
        // 不等待线程退出，也不会误停紧接着创建的新线程。
        unsafe {
            let _: () = msg_send![PlinthRefreshLoop::class(), performSelector: sel!(plinthStop:),
                onThread: &*self.thread, withObject: std::ptr::null_mut::<AnyObject>(), waitUntilDone: Bool::NO];
        }
    }
}

define_class!(
    // SAFETY: NSObject 无额外子类要求。两个类方法只在刷新线程调用，签名均为 void(id)。
    #[unsafe(super = NSObject)]
    struct PlinthRefreshLoop;

    impl PlinthRefreshLoop {
        #[unsafe(method(plinthBind:))]
        fn bind(link: &AnyObject) {
            super::schedule(link);
        }

        #[unsafe(method(plinthStop:))]
        fn stop(_unused: Option<&AnyObject>) {
            // SAFETY: 仅在目标线程上设置退出标记，runMode 返回后读取。
            unsafe {
                let thread: *mut AnyObject = msg_send![class!(NSThread), currentThread];
                let _: () = msg_send![thread, cancel];
            }
        }
    }
);

fn run_loop() {
    // SAFETY: 端口和运行循环只在本线程使用。端口使所有窗口暂停时仍能阻塞等待，
    // 每次处理完输入就排空本轮的临时对象，退出时移除端口。
    autoreleasepool(|_| unsafe {
        let thread: *mut AnyObject = msg_send![class!(NSThread), currentThread];
        let run_loop: *mut AnyObject = msg_send![class!(NSRunLoop), currentRunLoop];
        let port: Retained<AnyObject> = msg_send![class!(NSMachPort), new];
        let _: () = msg_send![run_loop, addPort: &*port, forMode: NSDefaultRunLoopMode];
        let until: *mut AnyObject = msg_send![class!(NSDate), distantFuture];
        loop {
            let cancelled: bool = msg_send![thread, isCancelled];
            if cancelled {
                break;
            }
            autoreleasepool(|_| {
                let _: Bool = msg_send![run_loop, runMode: NSDefaultRunLoopMode, beforeDate: until];
            });
        }
        let _: () = msg_send![&*port, invalidate];
    });
}

// SAFETY: Foundation 导出的默认运行模式常量，进程存活期间有效。
unsafe extern "C" {
    static NSDefaultRunLoopMode: &'static AnyObject;
}

#[cfg(test)]
#[test]
fn scroll_pacing_releases_last_worker() {
    use std::time::{Duration, Instant};

    autoreleasepool(|_| {
        let first = RefreshThread::shared().unwrap();
        let second = RefreshThread::shared().unwrap();
        assert!(Rc::ptr_eq(&first, &second));
        let thread = first.thread.clone();
        // SAFETY: 对保留的 NSThread 读取线程安全的完成状态。
        let finished = || -> bool { unsafe { msg_send![&*thread, isFinished] } };
        drop(first);
        assert!(!finished());
        drop(second);
        let replacement = RefreshThread::shared().unwrap();
        assert!(!std::ptr::eq(&*thread, &*replacement.thread));
        let deadline = Instant::now() + Duration::from_secs(3);
        while !finished() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(finished(), "refresh thread still alive");
    });
}
