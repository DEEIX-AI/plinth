/// 程序名开头的 `~/` 按主机展开，参数保留空串、引号和字面量 `~/`。
pub(crate) fn literal_line(command: &str, args: &[String]) -> String {
    let word = |s: &str| {
        if s.is_empty()
            || s.starts_with("~/")
            || s.contains(['\'', '"'])
            || s.contains(char::is_whitespace)
        {
            format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
        } else {
            s.to_owned()
        }
    };
    let program = match command.strip_prefix("~/") {
        Some(rest) => format!("~/{}", word(rest)),
        None => word(command),
    };
    std::iter::once(program)
        .chain(args.iter().map(|s| word(s)))
        .collect::<Vec<_>>()
        .join(" ")
}
