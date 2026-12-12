use std::cmp::Ordering;

/// 按自然顺序比较两个名字：连续数字按数值比较，其余字符不区分大小写，因此 `file2` 排在
/// `file10` 之前。
///
/// 这是全序，只有两个名字完全相同时才返回 `Equal`：按上述规则相同时，先比较第一处数值相同、
/// 位数不同的数字（位数少的在前，`file1` 排在 `file01` 之前），再按原样逐字节比较（`A.rs`
/// 排在 `a.rs` 之前）。
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (whole_a, whole_b) = (a, b);
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    // 第一处数值相同、位数不同的数字的比较结果，规则相同时据此区分。
    let mut digits = Ordering::Equal;

    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return digits.then_with(|| whole_a.cmp(whole_b)),
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let ((x, x_len), (y, y_len)) = (take_number(&mut a), take_number(&mut b));
                match x.cmp(&y) {
                    Ordering::Equal => digits = digits.then(x_len.cmp(&y_len)),
                    other => return other,
                }
            }
            (Some(x), Some(y)) => {
                match x.to_lowercase().cmp(y.to_lowercase()) {
                    Ordering::Equal => {}
                    other => return other,
                }

                a.next();
                b.next();
            }
        }
    }
}

/// 读取 `chars` 开头的连续数字并前移迭代器，返回其数值（超过 `u128` 的范围时饱和）和位数。
fn take_number(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> (u128, usize) {
    let (mut n, mut len): (u128, usize) = (0, 0);

    while let Some(d) = chars.peek().and_then(|c| c.to_digit(10)) {
        n = n.saturating_mul(10).saturating_add(d as u128);
        len += 1;
        chars.next();
    }

    (n, len)
}
