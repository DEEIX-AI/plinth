//! 早期帧保留原先的尽力等待。最终验收必须在同一版本上连续得到两个
//! 已完成的观测。任何一步超出预算都不能把最后一帧当作稳定结果。
use super::*;
use plinth_richtext::lifecycle::EditPoint;

type Point = [f32; 3];

#[derive(Debug, PartialEq)]
struct Geometry {
    area: [f32; 4],
    offset: f32,
    content: f32,
    tops: Option<Vec<f32>>,
    images_rev: u64,
    cursor: Option<[f32; 4]>,
}

impl Geometry {
    fn read(app: &App) -> Self {
        let md = &app.preview.markdown;
        let metrics = md.drawn.metrics();
        let rect = |r: Rect| [r.x, r.y, r.w, r.h];
        Self {
            area: rect(md.area),
            offset: metrics.offset,
            content: metrics.content,
            tops: md.session.layout.as_ref().map(|l| l.tops().to_vec()),
            images_rev: md.images.paint_rev(),
            cursor: app.ime.cursor.map(rect),
        }
    }

    fn finite(&self) -> bool {
        self.area
            .iter()
            .chain([&self.offset, &self.content])
            .chain(self.tops.iter().flatten())
            .chain(self.cursor.iter().flatten())
            .all(|x| x.is_finite())
    }
}

fn pending(app: &App) -> Option<&'static str> {
    let md = &app.preview.markdown;
    if md.is_busy() {
        Some("后台任务")
    } else if md.pending_anchor.is_some() || md.pending_source_jump.is_some() {
        Some("等待滚动定位")
    } else if md.property_layout_dirty {
        Some("属性面板待排版")
    } else if md.animating() {
        Some("过渡或补排中")
    } else {
        None
    }
}

/// 旧截图与中间观察保留原来的次数上限，包含分栏、只读和非 Markdown 文档。
pub(in crate::app) fn settle_markdown(app: &mut App, max_passes: usize) {
    for _ in 0..max_passes {
        app.wait_for_markdown();
        let before = Geometry::read(app);
        paint(app);
        app.advance_markdown();
        if pending(app).is_none() && Geometry::read(app) == before {
            break;
        }
    }
}

#[derive(Debug, PartialEq)]
struct Anchors {
    input: EditPoint<plinth_editor::DocumentId>,
    parsed: usize,
    at: Option<usize>,
    caret: Option<Point>,
    last: Option<Point>,
    bottom: f32,
    heading: Option<usize>,
    selected_rule: Option<std::ops::Range<usize>>,
    reveal: Option<usize>,
}

#[derive(Debug, PartialEq)]
pub(super) struct Observation {
    screen: Geometry,
    anchors: Anchors,
}

impl Observation {
    fn read(app: &App) -> Result<Self, &'static str> {
        if let Some(reason) = pending(app) {
            return Err(reason);
        }
        let input = app.markdown_point().ok_or("不在即时编辑视图")?;
        let doc = app.editor.active().ok_or("没有文档")?;
        let md = &app.preview.markdown;
        if md.motion.is_some() {
            return Err("块仍在过渡");
        }
        if !md.is_checked(doc) {
            return Err("解析版本未追平");
        }
        if !app.markdown_hits_current() {
            return Err("点击位置仍属于旧帧");
        }
        let layout = md.session.layout.as_ref().ok_or("无布局")?;
        if md.building.is_some() || layout.pending() || layout.source != md.session.parse_serial {
            return Err("布局有待更新的块");
        }
        if !layout.has_source_rows() {
            return Err("画面仍沿用未核对原文的临时排版");
        }
        if layout.live_revision().is_some_and(|v| v != doc.revision) {
            return Err("实时排版版本未追平");
        }
        let text = doc.text().rope().ok_or("无原文")?;
        let at = app.live_caret_source();
        let point = |(x, y, h)| [x, y, h];
        let anchors = Anchors {
            input,
            parsed: md.session.parse_serial,
            at,
            caret: at
                .and_then(|s| layout.caret_point_with_affinity(s, app.live_upstream() == Some(s)))
                .map(point),
            last: layout.caret_point(text.len_bytes()).map(point),
            bottom: layout.body_bottom(),
            heading: app.draft_heading_start(),
            selected_rule: app.selected_rule(),
            reveal: md.session.live.layout_caret_for(doc.id, doc.revision),
        };
        let screen = Geometry::read(app);
        if !screen.finite()
            || !anchors.bottom.is_finite()
            || !anchors
                .caret
                .iter()
                .chain(anchors.last.iter())
                .flatten()
                .all(|x| x.is_finite())
        {
            return Err("坐标含无效数值");
        }
        Ok(Self { screen, anchors })
    }

    pub(super) fn tops(&self) -> &[f32] {
        self.screen.tops.as_deref().expect("已排版")
    }

    pub(super) fn scroll_y(&self) -> f32 {
        self.screen.offset
    }

    pub(super) fn ime_y(&self) -> Option<f32> {
        self.screen.cursor.map(|r| r[1])
    }

    /// 同一输入在不同调度下可以有不同的文档编号、解析次数与解码次数。
    /// 精确比较语义位置，几何沿用回放的半个逻辑像素容差。
    pub(super) fn first_difference(&self, next: &Self) -> Option<&'static str> {
        let near = |a: f32, b: f32| (a - b).abs() < 0.5;
        let (a, b) = (&self.screen, &next.screen);
        let (left, right) = (&self.anchors, &next.anchors);
        // 只给偏差分类。精确值留在诊断中，缩短回放时坐标本身可能变化。
        [
            ("原文位置", left.at == right.at),
            ("语法显露", left.reveal == right.reveal),
            ("分隔线", left.selected_rule == right.selected_rule),
            ("标题", left.heading == right.heading),
            ("滚动", near(a.offset, b.offset)),
            ("内容高度", near(a.content, b.content)),
            ("正文底部", near(left.bottom, right.bottom)),
            ("视口", close_points(Some(a.area), Some(b.area))),
            ("输入法框", close_points(a.cursor, b.cursor)),
            ("光标", close_points(left.caret, right.caret)),
            ("文末", close_points(left.last, right.last)),
            ("块数", self.tops().len() == next.tops().len()),
            (
                "块顶部",
                self.tops()
                    .iter()
                    .zip(next.tops())
                    .all(|(&x, &y)| near(x, y)),
            ),
        ]
        .into_iter()
        .find_map(|(label, same)| (!same).then_some(label))
    }

    /// 不输出正文，也不倾倒长文中几万个相同的块位置。
    pub(super) fn difference(&self, next: &Self) -> String {
        let (a, b) = (&self.screen, &next.screen);
        let tops = |g: &Geometry| g.tops.as_ref().map_or(0, Vec::len);
        let first = a
            .tops
            .iter()
            .flatten()
            .zip(b.tops.iter().flatten())
            .enumerate()
            .find(|(_, (x, y))| x != y);
        format!(
            "视口 {:?} → {:?}，滚动 {} → {}，内容高度 {} → {}，块数 {} → {}，首个变化块 {first:?}，图像修订 {} → {}，输入框 {:?} → {:?}，落点 {:?} → {:?}",
            a.area,
            b.area,
            a.offset,
            b.offset,
            a.content,
            b.content,
            tops(a),
            tops(b),
            a.images_rev,
            b.images_rev,
            a.cursor,
            b.cursor,
            self.anchors,
            next.anchors
        )
    }
}

fn close_points<const N: usize>(left: Option<[f32; N]>, right: Option<[f32; N]>) -> bool {
    match (left, right) {
        (Some(a), Some(b)) => a.into_iter().zip(b).all(|(x, y)| (x - y).abs() < 0.5),
        (None, None) => true,
        _ => false,
    }
}

pub(super) fn converge(app: &mut App, max_passes: usize) -> Result<(usize, Observation), String> {
    let mut previous: Option<Observation> = None;
    let mut reason = "缺少两次连续测量".to_string();
    let expected = app.markdown_point();
    let evidence = expected.map(|_| app.edit_evidence());
    for pass in 1..=max_passes {
        app.wait_for_markdown();
        paint(app);
        app.advance_markdown();
        if app.markdown_point() != expected {
            return Err(format!(
                "第 {pass} 轮等待改变了文档或光标，{expected:?} → {:?}",
                app.markdown_point()
            ));
        }
        if let Some(previous) = &evidence {
            let current = app.edit_evidence();
            if &current != previous {
                return Err(format!(
                    "第 {pass} 轮等待改变了编辑经历，{previous:?} → {current:?}"
                ));
            }
        }
        match Observation::read(app) {
            Ok(now) => {
                if let Some(prev) = previous {
                    if prev == now {
                        return Ok((pass, now));
                    }
                    reason = prev.difference(&now);
                }
                previous = Some(now);
            }
            Err(why) => {
                previous = None;
                reason = why.into();
            }
        }
    }
    Err(format!("{max_passes} 轮后仍未收敛，{reason}"))
}

pub(super) fn assert_live_settled(app: &mut App) -> Observation {
    converge(app, 8).unwrap_or_else(|why| panic!("{why}")).1
}

#[test]
fn view_comparison_separates_pixel_drift_from_background_counters() {
    let (mut app, dir) = preview::live_editing_doc(
        "md-screen-comparison",
        "甲 **乙**\n\n后文",
        "乙",
        |app| {
            app.config.ui_animations = Some(false);
            app.window.focused = true;
        },
    );
    let baseline = assert_live_settled(&mut app);
    let mut current = Observation::read(&app).unwrap();
    current.anchors.parsed += 1;
    current.screen.images_rev += 1;
    assert_eq!(baseline.first_difference(&current), None);
    // 稳定后，不同调度下可容许亚像素误差。同一落点不能错半像素或更多。
    let offset = current.screen.cursor.unwrap();
    for k in 0..4 {
        current.screen.cursor.as_mut().unwrap()[k] += 0.25;
        assert_eq!(baseline.first_difference(&current), None);
        current.screen.cursor.as_mut().unwrap()[k] += 0.25;
        assert_eq!(baseline.first_difference(&current), Some("输入法框"));
        current.screen.cursor = Some(offset);
    }
    current.anchors.last = None;
    assert_eq!(baseline.first_difference(&current), Some("文末"));
    current.anchors.last = baseline.anchors.last;
    current.screen.tops.as_mut().unwrap()[1] += 1.;
    assert_eq!(baseline.first_difference(&current), Some("块顶部"));
    current.screen.tops.as_mut().unwrap()[1] = baseline.tops()[1];
    current.anchors.at = None;
    assert_eq!(baseline.first_difference(&current), Some("原文位置"));
    std::fs::remove_dir_all(dir).unwrap();
}
