//! 原文和排版的坐标单位。

mod private {
    pub trait Sealed {}
}

/// 可用于位置映射的封闭坐标单位。
pub trait CoordUnit: private::Sealed + Copy + Default + Eq + Ord + std::fmt::Debug {
    /// 以明确指定的单位包装偏移。
    fn from_offset(offset: usize) -> Self;
    /// 取出同单位的裸偏移，用于对接底层数据结构。
    fn offset(self) -> usize;
}

/// 原文 UTF-8 字节偏移。
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct ByteOffset(pub usize);

/// 原文 Unicode 标量偏移。
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct CharOffset(pub usize);

/// 排版后可见字符的偏移。
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct VisualOffset(pub usize);

/// 原文 UTF-8 字节范围。
pub type ByteRange = std::ops::Range<ByteOffset>;

/// 原文 Unicode 标量范围。
pub type CharRange = std::ops::Range<CharOffset>;

macro_rules! impl_unit {
    ($($unit:ty),+) => { $(
        impl private::Sealed for $unit {}

        impl $unit {
            /// 用指定单位标注外部范围，不转换坐标。
            pub fn range(range: std::ops::Range<usize>) -> std::ops::Range<Self> {
                Self(range.start)..Self(range.end)
            }

            /// 将同单位范围交给使用裸偏移的底层接口。
            pub fn raw_range(range: &std::ops::Range<Self>) -> std::ops::Range<usize> {
                range.start.0..range.end.0
            }
        }

        impl CoordUnit for $unit {
            fn from_offset(offset: usize) -> Self { Self(offset) }
            fn offset(self) -> usize { self.0 }
        }
    )+ };
}

impl_unit!(ByteOffset, CharOffset, VisualOffset);
