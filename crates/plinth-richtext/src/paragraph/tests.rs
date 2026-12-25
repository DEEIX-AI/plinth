use super::*;

fn texts(lines: &[&str], kind: Kind) -> Vec<String> {
    change(lines, kind).into_iter().map(|l| l.text).collect()
}

#[test]
fn quotes_and_lists_toggle_on_every_selected_line() {
    assert_eq!(texts(&["一", "", "二"], Kind::Quote), ["> 一", "", "> 二"]);
    assert_eq!(texts(&["> 一", ">> 二"], Kind::Quote), ["一", "> 二"]);
    assert_eq!(texts(&["一", "二"], Kind::Ordered), ["1. 一", "2. 二"]);
    assert_eq!(texts(&["- 一", "* 二"], Kind::Ordered), ["1. 一", "2. 二"]);
    assert_eq!(texts(&["1. 一", "2. 二"], Kind::Ordered), ["一", "二"]);
    // 任务框跟着换记号，去掉列表时一起去掉。
    assert_eq!(texts(&["1. [x] 做完"], Kind::Bullet), ["- [x] 做完"]);
    assert_eq!(texts(&["- [ ] 待办"], Kind::Bullet), ["待办"]);
    // 引用里的列表保留引用和缩进。
    assert_eq!(texts(&[">   二"], Kind::Bullet), [">   - 二"]);
}

#[test]
fn wiki_link_targets_and_callout_headers_are_detected() {
    assert_eq!(wiki_link_target("[["), Some((2, WikiTarget::Note)));
    assert_eq!(
        wiki_link_target("参考 [[dir/note"),
        Some((9, WikiTarget::Note))
    );
    assert_eq!(
        wiki_link_target("跳到 [[#小节"),
        Some((10, WikiTarget::Heading))
    );
    assert_eq!(wiki_link_target("[[note|别名"), None);
    assert_eq!(wiki_link_target("[[note]] 后"), None);
    assert_eq!(wiki_link_target("[[note#anchor"), None);
    assert_eq!(wiki_link_target("`[[note"), None);
    assert_eq!(slash("[[dir/"), None);

    assert_eq!(callout_kind_target("> [!"), Some(4));
    assert_eq!(callout_kind_target("> [!wa"), Some(4));
    assert_eq!(callout_kind_target("> [!note]"), None);
    assert_eq!(callout_kind_target("[!note"), None);

    let header = callout_header("> [!Tip] 自定义标题").expect("callout header");
    assert_eq!(header.alert, plinth_markdown::Alert::Tip);
    assert_eq!(header.quote_end, 2);
    assert_eq!(header.marker, 2..8);
    assert_eq!(&"> [!Tip] 自定义标题"[header.trailing], " 自定义标题");
    assert!(callout_header("> [!UNKNOWN]").is_none());
}
