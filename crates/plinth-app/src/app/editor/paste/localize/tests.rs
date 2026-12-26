use super::*;
use crate::app::snapshot::{blank_app, sample_folder};
use plinth_core::Selection;
use std::fs;

const IMAGE: &str = "![图](https://example.test/trip.png)";

fn sample(tag: &str) -> (App, PathBuf) {
    let root = sample_folder(tag);
    let notes = root.join("notes");
    fs::create_dir_all(&notes).unwrap();
    fs::write(notes.join("Trip.md"), "").unwrap();
    let mut app = blank_app(false);
    app.open_path(&root);
    app.open_path(&notes.join("Trip.md"));
    app.config.markdown_image_localize_remote = Some(true);
    app.config.markdown_image_folder = Some("img".into());
    (app, notes.join("img"))
}

fn text(app: &App) -> String {
    app.editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .to_string()
}

fn prepare(app: &mut App, input: &str, fetch: Fetch) -> RemotePaste {
    let doc = app.editor.active().unwrap();
    let before = (doc.id, doc.selection.from());
    app.run(Command::Paste(input.into()));
    RemotePaste::capture(app, before, fetch).unwrap()
}

fn download(app: &mut App) -> PasteLocalizeResult {
    prepare(app, IMAGE, |_| Ok(b"test".to_vec()))
        .download()
        .unwrap()
}

#[test]
fn reversed_table_paste_localizes_only_the_inserted_markdown_and_undo_restores_cells() {
    for ending in [plinth_core::LineEnding::Lf, plinth_core::LineEnding::CrLf] {
        let (mut app, folder) = sample("paste-table-remote");
        app.editor.active_mut().unwrap().line_ending = ending;
        let source = format!(
            "前言 {IMAGE}\n\n| A | B | C |\n| --- | --- | --- |\n| {IMAGE} | 2 | 3 |\n| 留 | 5 | 6 |\n"
        )
        .replace('\n', ending.as_str());
        app.run(Command::Paste(source.clone()));
        app.set_preview_mode(plinth_editor::PreviewMode::Preview);
        let selection = Selection::point(source[..source.find("6 |").unwrap()].chars().count());
        let doc = app.editor.active_mut().unwrap();
        doc.selection = selection;
        let rectangle = TableSelection {
            doc: doc.id,
            revision: doc.revision,
            block: 1,
            range: source.find("| A |").unwrap()..source.len(),
            anchor: (2, 2),
            focus: (1, 1),
        };
        app.set_table_selection_overlay(rectangle);
        app.clipboard.copied = Some(format!("甲|乙\n{IMAGE}"));
        app.clipboard.copied_editor_data = Some(r#"{"mode":"markdown"}"#.into());
        let inserted_at = app.paste_into_editor().unwrap();
        let pasted = text(&app);
        let job = RemotePaste::capture(&app, inserted_at, |url| {
            assert_eq!(url, "https://example.test/trip.png");
            Ok(b"test".to_vec())
        })
        .unwrap();
        assert_eq!(job.text, format!("甲\\|乙<br>{IMAGE}"));
        assert!(app.apply_remote_image(job.download().unwrap()).is_none());
        assert_eq!(text(&app).matches(IMAGE).count(), 2);
        assert!(text(&app).contains("甲\\|乙<br>![图](img/trip.png)"));
        assert_eq!(fs::read(folder.join("trip.png")).unwrap(), b"test");
        app.run(Command::Undo);
        assert_eq!(text(&app), pasted);
        app.run(Command::Undo);
        assert_eq!(text(&app), source);
        assert_eq!(app.editor.active().unwrap().selection, selection);
    }
}

#[test]
fn delayed_download_tracks_surrounding_edits_and_preserves_cursors() {
    let (mut app, folder) = sample("paste-around");
    let result = download(&mut app);
    assert!(!folder.exists());
    app.run(Command::Insert("\n继续输入".into()));
    app.select(0, 0);
    app.run(Command::Insert("前言🌲 ".into()));
    let doc = app.editor.active_mut().unwrap();
    doc.set_selections(
        vec![Selection::point(1), Selection::point(doc.text().end_pos())],
        1,
    );
    app.apply_remote_image(result);
    let expected = "前言🌲 ![图](img/trip.png)\n继续输入";
    assert_eq!(text(&app), expected);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.selection.head, expected.chars().count());
    assert_eq!(doc.extra_selections(), &[Selection::point(1)]);
    assert_eq!(fs::read(folder.join("trip.png")).unwrap(), b"test");
    app.run(Command::Undo);
    assert_eq!(text(&app), format!("前言🌲 {IMAGE}\n继续输入"));
    assert_eq!(fs::read(folder.join("trip.png")).unwrap(), b"test");
}

#[test]
fn stale_or_revoked_download_never_creates_files_or_rewrites_text() {
    for case in [
        "disabled",
        "workspace",
        "folder",
        "undo",
        "overlap",
        "locked",
        "renamed",
        "switch",
    ] {
        let (mut app, folder) = sample(case);
        let result = download(&mut app);
        match case {
            "disabled" => app.config.markdown_image_localize_remote = Some(false),
            "workspace" => app.panels.project_markdown.localize_remote_images = Some(false),
            "folder" => app.config.markdown_image_folder = Some("other".into()),
            "undo" => app.run(Command::Undo),
            "overlap" => {
                app.select(2, 3);
                app.run(Command::Insert("改".into()));
                app.run(Command::Undo);
            }
            "locked" => app.editor.active_mut().unwrap().set_locked(true),
            "renamed" => {
                app.editor.active_mut().unwrap().path = Some(folder.with_file_name("other.md"))
            }
            "switch" => {
                let other = folder.with_file_name("other.md");
                fs::write(&other, "").unwrap();
                app.open_path(&other);
            }
            _ => unreachable!(),
        }
        let before = text(&app);
        assert!(app.apply_remote_image(result).is_none());
        assert_eq!(text(&app), before, "{case}");
        assert!(
            !folder.exists() && !folder.with_file_name("other").exists(),
            "{case}"
        );
    }
}

#[test]
fn download_checks_lock_and_scope_again_before_saving() {
    let (mut app, folder) = sample("paste-blocked");
    let result = download(&mut app);
    let root = app.active_folder().unwrap().to_owned();
    let lock = note_io::acquire_workspace_write_lock(Some(&root)).unwrap();
    app.apply_remote_image(result);
    assert_eq!(text(&app), IMAGE);
    assert!(!folder.exists());
    drop(lock);
    #[cfg(unix)]
    {
        let result = download(&mut app);
        let outside = sample_folder("paste-external");
        std::os::unix::fs::symlink(&outside, &folder).unwrap();
        app.apply_remote_image(result);
        assert!(!outside.join("trip.png").exists());
        assert_eq!(text(&app), IMAGE.repeat(2));
    }
}

#[test]
fn downloaded_images_follow_explicit_names_preserve_extensions_and_never_overwrite() {
    let (mut app, folder) = sample("paste-named");
    app.config.markdown_image_name = Some("shot".into());
    let job = prepare(
        &mut app,
        "![alt](https://example.com/source.jpg) ![](https://example.com/b.png)",
        |_| Ok(b"data".to_vec()),
    );
    let result = job.download().unwrap();
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("shot.jpg"), b"keep").unwrap();
    let next = app.apply_remote_image(result).unwrap();
    app.queue_remote_image(next);
    assert_eq!(text(&app), "![alt](img/shot-1.jpg) ![](img/shot.png)");
    assert_eq!(fs::read(folder.join("shot.jpg")).unwrap(), b"keep");
    for file in ["shot-1.jpg", "shot.png"] {
        assert_eq!(fs::read(folder.join(file)).unwrap(), b"data");
    }
}

#[test]
fn localize_remote_markdown_downloads_dedups_and_respects_path_style_and_code() {
    let (mut app, folder) = sample("paste-web");
    app.config.markdown_image_path_style = Some(plinth_config::ImagePathStyle::DotSlash);
    let input = concat!(
        "![图一](https://cdn.example.com/images/hero.png \"封面\")\n",
        "![写真](https://cdn.example.com/photo?size=2x)\n",
        "![图二](<HTTPS://cdn.example.com/images/hero.png>)\n",
        "![失效](https://cdn.example.com/missing.png)\n",
        "`![行内](https://cdn.example.com/ignored.png)`\n",
        "```markdown\n![代码](https://cdn.example.com/ignored.png)\n```\n",
    );
    let job = prepare(&mut app, input, |url| match url {
        "https://cdn.example.com/images/hero.png" => Ok(b"hero".to_vec()),
        "https://cdn.example.com/photo?size=2x" => Ok(vec![0xff, 0xd8, 0xff, 0xe0]),
        "https://cdn.example.com/missing.png" => Err("404".into()),
        _ => panic!("unexpected download {url}"),
    });
    app.queue_remote_image(job);
    let expected = input
        .replace("https://cdn.example.com/images/hero.png", "./img/hero.png")
        .replace(
            "<HTTPS://cdn.example.com/images/hero.png>",
            "./img/hero.png",
        )
        .replace("https://cdn.example.com/photo?size=2x", "./img/photo.jpg");
    assert_eq!(text(&app), expected);
    assert_eq!(fs::read_dir(folder).unwrap().count(), 2);
}

#[test]
fn localize_remote_markdown_matches_uppercase_scheme_and_truncates_long_names() {
    let (mut app, folder) = sample("paste-long");
    let a = format!("HTTPS://cdn.example.com/images/{}a.png", "x".repeat(260));
    let b = format!("HTTP://cdn.example.com/images/{}b.png", "x".repeat(260));
    let cjk = format!("https://cdn.example.com/{}.png", "封面图".repeat(40));
    let input = format!(
        "![A]({a})\n![A2]({})\n![B]({b})\n![C]({cjk})\n",
        a.to_ascii_lowercase()
    );
    let job = prepare(&mut app, &input, |url| {
        assert!(url.starts_with("http://") || url.starts_with("https://"));
        Ok(b"data".to_vec())
    });
    app.queue_remote_image(job);
    let paths = fs::read_dir(folder)
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(paths.len(), 3);
    for path in paths {
        let name = path.file_name();
        let name = name.to_str().unwrap();
        assert!(name.len() <= MAX_REMOTE_IMAGE_STEM_BYTES + 16 && name.ends_with(".png"));
    }
    assert!(!text(&app).contains("://"));
}

#[test]
fn adjacent_pastes_can_finish_out_of_order_without_overwriting_each_other() {
    let (mut app, folder) = sample("paste-race");
    let first = download(&mut app);
    let second = prepare(&mut app, IMAGE, |_| Ok(b"second".to_vec()))
        .download()
        .unwrap();
    app.apply_remote_image(second);
    app.apply_remote_image(first);
    assert_eq!(text(&app), "![图](img/trip-1.png)![图](img/trip.png)");
    assert_eq!(fs::read(folder.join("trip.png")).unwrap(), b"second");
    assert_eq!(fs::read(folder.join("trip-1.png")).unwrap(), b"test");
}

#[test]
fn revocation_while_fetching_stops_the_rest_of_the_paste() {
    let (mut app, folder) = sample("paste-revoke");
    let input = format!("{IMAGE}\n![](https://example.test/second.png)");
    let job = prepare(&mut app, &input, |url| {
        assert!(url.ends_with("/trip.png"));
        Ok(b"test".to_vec())
    });
    let result = job.download().unwrap();
    app.config.markdown_image_localize_remote = Some(false);
    assert!(app.apply_remote_image(result).is_none());
    assert!(!folder.exists());
    assert_eq!(text(&app), input);
}
