//! macOS 系统拼写检查桥接（`NSSpellChecker`）。
//!
//! 仅在 macOS 非测试环境下调用系统拼写服务完成英文词汇校验与纠错候选列表查询；
//! 技术白名单与自定义词典由上层拼写门面提前过滤，中文文本不送入本模块。

use objc2::encode::{Encode, Encoding};
use objc2::runtime::Bool;

use super::files::{ns_string, rust_string};
use super::*;

#[repr(C)]
#[derive(Clone, Copy)]
struct NSRange {
    location: usize,
    length: usize,
}

// SAFETY: `NSRange` 在 Darwin `<Foundation/NSRange.h>` 中为 `{_NSRange=QQ}`（两枚 `NSUInteger`）；
// 本结构体为 `#[repr(C)]` 且字段顺序与大小完全一致。
unsafe impl Encode for NSRange {
    const ENCODING: Encoding = Encoding::Struct("_NSRange", &[usize::ENCODING, usize::ENCODING]);
}

/// 通过 macOS `NSSpellChecker` 检查单个英文单词是否拼写正确。
pub(crate) fn is_word_correct(word: &str) -> bool {
    let Some(ns_word) = ns_string(word) else {
        return true;
    };
    let Some(ns_lang) = ns_string("en") else {
        return true;
    };
    let utf16_len = word.encode_utf16().count();
    // SAFETY: `NSSpellChecker.sharedSpellChecker` 必须在 AppKit 可用环境下调用，返回的共享单例
    // 为有效对象或 nil；传入的 `ns_word` 与 `ns_lang` 均为有效 `Retained<AnyObject>`，
    // `wordCount` 传入可空指针且类型与 `NSInteger *` 一致。
    unsafe {
        let checker: *mut AnyObject = msg_send![class!(NSSpellChecker), sharedSpellChecker];
        let Some(checker) = checker.as_ref() else {
            return true;
        };
        let mut word_count: isize = 0;
        let range: NSRange = msg_send![
            checker,
            checkSpellingOfString: &*ns_word,
            startingAt: 0isize,
            language: &*ns_lang,
            wrap: Bool::NO,
            inSpellDocumentWithTag: 0isize,
            wordCount: &mut word_count
        ];
        range.length == 0 || range.location >= utf16_len
    }
}

/// 查询 macOS `NSSpellChecker` 对拼写错误单词给出的至多 `limit` 条建议。
pub(crate) fn guesses_for_word(word: &str, limit: usize) -> Vec<String> {
    if limit == 0 {
        return Vec::new();
    }
    let Some(ns_word) = ns_string(word) else {
        return Vec::new();
    };
    let Some(ns_lang) = ns_string("en") else {
        return Vec::new();
    };
    let utf16_len = word.encode_utf16().count();
    let range = NSRange {
        location: 0,
        length: utf16_len,
    };
    // SAFETY: `sharedSpellChecker` 返回 AppKit 共享单例；`ns_word`、`ns_lang` 存活至本块结束；
    // `guessesForWordRange:inString:language:inSpellDocumentWithTag:` 返回自动释放的
    // `NSArray<NSString *> *` 或 `nil`，在主线程立即遍历并拷贝为 Rust 字符串。
    unsafe {
        let checker: *mut AnyObject = msg_send![class!(NSSpellChecker), sharedSpellChecker];
        let Some(checker) = checker.as_ref() else {
            return Vec::new();
        };
        let array: *mut AnyObject = msg_send![
            checker,
            guessesForWordRange: range,
            inString: &*ns_word,
            language: &*ns_lang,
            inSpellDocumentWithTag: 0isize
        ];
        let Some(array) = array.as_ref() else {
            return Vec::new();
        };
        let count: usize = msg_send![array, count];
        let take = count.min(limit);
        let mut out = Vec::with_capacity(take);
        for i in 0..take {
            let item: *mut AnyObject = msg_send![array, objectAtIndex: i];
            if let Some(item) = item.as_ref()
                && let Some(text) = rust_string(item)
            {
                out.push(text);
            }
        }
        out
    }
}
