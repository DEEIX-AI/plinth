use super::*;
use crate::app::snapshot::{blank_app, sample_folder};
use plinth_core::{Lines, Selection};
use plinth_editor::Command as Edit;
use std::fs;

const FIRST: &str = "https://cdn.example.org/a.png";
const SECOND: &str = "https://cdn.example.org/b.png";
const BODY: &str = r#"![A](a.png "title A")

![B](<图 2.png> "title B")

![Again](./a.png)

<img src="a.png" width="40" alt="html">

`![code](a.png)`

[link](a.png)

![Online](https://example.org/keep.png)

![Final](a.png)"#;

fn sample(tag: &str, body: &str) -> App {
    let root = sample_folder(tag);
    let doc = root.join("note.md");
    fs::write(&doc, "").unwrap();
    let png = plinth_editor::paste::encode_png(1, 1, &[1, 2, 3, 255]).unwrap();
    fs::write(root.join("a.png"), &png).unwrap();
    fs::write(root.join("图 2.png"), &png).unwrap();
    let mut app = blank_app(false);
    app.open_path(&root);
    app.open_path(&doc);
    app.config.markdown_image_upload = Some(true);
    app.run(Edit::Paste(body.into()));
    app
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

fn scan(app: &App, only: Option<Range<usize>>) -> Plan {
    Plan::scan(
        Scope::capture(app).unwrap(),
        app.upload_port().unwrap(),
        &text(app),
        only,
        None,
    )
    .unwrap()
}

fn finish(app: &mut App, plan: Plan, results: Vec<Outcome>) {
    assert_eq!(plan.files.len(), results.len());
    app.advance_upload(
        Batch {
            references: plan.references(),
            plan,
            results,
        },
        false,
    );
}

#[test]
fn batch_deduplicates_but_preserves_source_and_undo() {
    let mut app = sample("image-upload-batch", BODY);
    let plan = scan(&app, None);
    assert_eq!(plan.files.len(), 2);
    assert_eq!(plan.references(), 5);
    let file = plan.files[0].path.clone();
    assert_eq!(plan.files[0].read().unwrap().1, "png");
    let original = fs::read(&file).unwrap();
    app.select(0, 0);
    app.run(Edit::Insert("前言🌲\n\n".into()));
    let doc = app.editor.active_mut().unwrap();
    doc.set_selections(
        vec![Selection::point(1), Selection::point(doc.text().end_pos())],
        1,
    );
    let before = text(&app);
    finish(&mut app, plan, vec![Ok(FIRST.into()), Ok(SECOND.into())]);
    let expected = before
        .replace("a.png \"title A\"", &format!("{FIRST} \"title A\""))
        .replace("<图 2.png>", &format!("<{SECOND}>"))
        .replace("./a.png", FIRST)
        .replace("src=\"a.png\"", &format!("src=\"{FIRST}\""))
        .replace("![Final](a.png)", &format!("![Final]({FIRST})"));
    assert_eq!(text(&app), expected);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.extra_selections(), &[Selection::point(1)]);
    assert_eq!(doc.selection.head, expected.chars().count());
    assert!(!app.config.remote_images_enabled());
    app.run(Edit::Undo);
    assert_eq!(text(&app), before);
    assert_eq!(fs::read(&file).unwrap(), original);
}

#[test]
fn one_occurrence_never_affects_siblings_or_plain_links() {
    let mut app = sample("image-upload-single", BODY);
    let at = BODY.find("![Again]").unwrap();
    let plan = scan(&app, Some(at..at + "![Again](./a.png)".len()));
    assert_eq!(plan.references(), 1);
    finish(&mut app, plan, vec![Ok(FIRST.into())]);
    assert_eq!(text(&app), BODY.replace("./a.png", FIRST));
}

#[test]
fn partial_failure_only_retries_failed_sources() {
    let mut app = sample("image-upload-retry", BODY);
    let plan = scan(&app, None);
    finish(
        &mut app,
        plan,
        vec![Ok(FIRST.into()), Err(Failure::Rejected)],
    );
    assert_eq!(text(&app).matches(FIRST).count(), 4);
    assert_eq!(app.notice.action, Some(NoticeAction::ImageUploadDetails));
    let details = app.tasks.uploads.last.as_ref().unwrap();
    let retry = details.retry.as_deref().unwrap().clone();
    assert_eq!(retry.files.len(), 1);
    assert_eq!(retry.files[0].name(), "图 2.png");
    finish(&mut app, retry, vec![Ok(SECOND.into())]);
    assert_eq!(text(&app).matches(FIRST).count(), 4);
    assert!(text(&app).contains(SECOND));
}

#[test]
fn changed_scope_file_or_source_never_overwrites_the_user() {
    for case in [
        "disabled", "port", "rename", "file", "lock", "undo", "overlap", "code", "cancel",
    ] {
        let mut app = sample(&format!("image-upload-{case}"), "![Demo](a.png)");
        let plan = scan(&app, None);
        match case {
            "disabled" => app.config.markdown_image_upload = Some(false),
            "port" => app.config.markdown_image_upload_port = Some(45555),
            "rename" => {
                app.editor.active_mut().unwrap().path =
                    Some(plan.files[0].path.with_file_name("other.md"))
            }
            "file" => fs::write(&plan.files[0].path, b"changed").unwrap(),
            "lock" => app.editor.active_mut().unwrap().set_locked(true),
            "undo" => app.run(Edit::Undo),
            "overlap" => {
                app.select(8, 9);
                app.run(Edit::Insert("b".into()));
                app.run(Edit::Undo);
            }
            "code" => {
                app.select(0, 0);
                app.run(Edit::Insert("```\n".into()));
            }
            "cancel" => {}
            _ => unreachable!(),
        }
        let before = text(&app);
        app.advance_upload(
            Batch {
                references: 1,
                plan,
                results: vec![Ok(FIRST.into())],
            },
            case == "cancel",
        );
        assert_eq!(text(&app), before, "{case}");
    }
}

#[test]
fn exclude_shared_definitions_remote_and_unsafe_paths() {
    let body = "![a][shared]\n\n[regular][shared]\n\n[shared]: a.png\n\n![x](no.png)\n\n![r](https://example.org/a.png)\n\n![x](data:image/png;base64,AQ==)\n\n![[a.png]]\n\n```md\n![code](a.png)\n```\n\n<picture><source srcset=\"b.webp\"><img src=\"a.png\"></picture>";
    let body = format!(
        "{body}\n\n<img src=\"a.png\" srcset=\"b.webp 2x\">\n\n![host](file://other.invalid/tmp/a.png)"
    );
    let app = sample("image-upload-skip", &body);
    assert!(scan(&app, None).files.is_empty());
    assert_eq!(text(&app), body);
}

#[cfg(unix)]
#[test]
fn symlink_escape_and_file_replacement_fail_closed() {
    let app = sample("image-upload-boundary", "![a](symlink.png)\n\n![b](a.png)");
    let outside = sample_folder("image-upload-outside").join("out.png");
    let root = app.active_folder().unwrap();
    fs::write(&outside, b"not an image").unwrap();
    std::os::unix::fs::symlink(&outside, root.join("symlink.png")).unwrap();
    let plan = scan(&app, None);
    assert_eq!(plan.references(), 1);
    assert_eq!(plan.skipped.outside, 1);
    fs::write(root.join("a.png"), b"not an image").unwrap();
    assert!(matches!(plan.files[0].read(), Err(Failure::Source)));
    assert!(matches!(
        scan(&app, None).files[0].read(),
        Err(Failure::Source)
    ));
}

#[test]
fn idle_and_cancelled_scans_never_start_a_transfer() {
    let mut app = sample("image-upload-quiet", BODY);
    app.config.markdown_image_upload = None;
    assert_eq!(app.upload_port(), None);
    assert!(app.tasks.uploads.pending.is_none());
    app.config.markdown_image_upload = Some(true);
    app.test_image_upload();
    assert!(app.alert_key(
        &winit::keyboard::Key::Named(winit::keyboard::NamedKey::Escape),
        false
    ));
    assert!(app.run_action(crate::keymap::Action::UploadLocalImages));
    assert!(app.tasks.uploads.pending.is_none());
    assert!(app.alert_key(
        &winit::keyboard::Key::Named(winit::keyboard::NamedKey::Escape),
        false
    ));
    assert_eq!(text(&app), BODY);
}

#[test]
fn editing_a_source_into_picture_fallback_skips_its_replacement() {
    let mut app = sample("image-upload-html-edit", "<img src=\"a.png\">");
    let plan = scan(&app, None);
    assert_eq!(plan.references(), 1);
    app.select(0, 0);
    app.run(Edit::Insert("<picture>".into()));
    let before = text(&app);
    finish(&mut app, plan, vec![Ok(FIRST.into())]);
    assert_eq!(text(&app), before);
}

#[test]
fn never_offer_to_resend_ambiguous_uploads() {
    let mut app = sample("image-upload-ambiguous", BODY);
    let plan = scan(&app, None);
    finish(
        &mut app,
        plan,
        vec![Err(Failure::Unknown), Err(Failure::Finalization)],
    );
    assert_eq!(app.notice.action, Some(NoticeAction::ImageUploadDetails));
    let details = app.tasks.uploads.last.as_ref().unwrap();
    assert!(details.retry.is_none());
    assert!(details.links.is_empty());
    assert_eq!(text(&app), BODY);
}

#[test]
fn user_controls_port_independently_of_paste_and_remote_preview() {
    use crate::layout::{DesktopSetting, Setting};
    let mut app = blank_app(false);
    let switch = Setting::Desktop(DesktopSetting::ImageUpload);
    let port = Setting::Desktop(DesktopSetting::ImageUploadPort);
    let localize = app.config.markdown_image_localize_remote;
    let test = Setting::Desktop(DesktopSetting::TestImageUpload);
    app.open_settings();
    app.settings_show_page(crate::layout::SettingsPage::Images);
    assert!(!app.switch_on(switch));
    let entry = Setting::ImageUploads;
    let edit = Setting::ImageHost(Field::Edit);
    assert!(app.settings_layout().row(switch).is_none());
    assert!(app.settings_layout().row(entry).is_some());
    assert_eq!(app.settings_popup_label(entry), t!("host-disabled"));
    app.settings_open_menu(entry);
    assert_eq!(app.detail_subpage_setting(), Some(entry));
    assert!(app.settings_layout().row(switch).is_some());
    assert!(app.settings_layout().row(edit).is_none());
    assert!(app.settings_layout().row(port).is_none());
    assert!(app.settings_layout().row(test).is_none());
    app.settings_toggle(switch);
    assert!(app.settings_layout().row(port).is_none());
    assert!(app.settings_layout().row(edit).is_some());
    app.settings_open_menu(edit);
    assert!(app.settings_layout().row(port).is_some());
    assert!(app.settings_layout().row(test).is_some());
    assert_eq!(app.upload_port(), Some(36677));
    for (input, valid) in [
        ("65536", false),
        ("-1", false),
        ("0", false),
        ("36679", true),
    ] {
        app.settings_start_editing(port);
        app.edit_field(|field| {
            field.select_all();
            field.insert(input)
        });
        app.settings_commit_field();
        assert_eq!(app.settings.error.is_none(), valid);
        assert_eq!(app.upload_port(), Some(if valid { 36679 } else { 36677 }));
        app.settings_cancel_field();
    }
    app.settings_open_menu(edit);
    assert!(app.settings_layout().row(port).is_none());
    assert!(app.settings_layout().row(test).is_some());
    app.settings_toggle(switch);
    assert!(app.settings_layout().row(test).is_none());
    assert_eq!(app.upload_port(), None);
    assert!(!app.config.remote_images_enabled());
    assert_eq!(app.config.markdown_image_localize_remote, localize);
}

#[test]
fn title_width_html_escaping_and_windows_line_breaks_survive_undo() {
    let source = "![示例|120](a.png \"title\")\r\n\r\n<img alt='图' src='a.png' width='64'>\r\n";
    let mut app = sample("image-upload-line-breaks", source);
    let before = text(&app);
    let plan = scan(&app, None);
    let url = "https://img.example.org/a(b).png?x=1&y=2";
    finish(&mut app, plan, vec![Ok(url.into())]);
    assert_eq!(
        text(&app),
        before
            .replacen("a.png", &format!("<{url}>"), 1)
            .replace("'a.png'", &format!("'{}'", url.replace('&', "&amp;")))
    );
    app.run(Edit::Undo);
    assert_eq!(text(&app), before);
}

#[test]
fn skip_reasons_distinguish_missing_oversized_and_unsupported_images() {
    let app = sample(
        "image-upload-reasons",
        "![1](missing.png)\n\n![2](large.png)\n\n![3](a.svg)\n\n![4](a.png)",
    );
    let large = app.active_folder().unwrap().join("large.png");
    fs::File::create(large)
        .unwrap()
        .set_len(20 * 1024 * 1024 + 1)
        .unwrap();
    let plan = scan(&app, None);
    assert_eq!(plan.references(), 1);
    assert_eq!(plan.skipped.unavailable, 1);
    assert_eq!(plan.skipped.oversized, 1);
    assert_eq!(plan.skipped.unsupported, 1);
}

#[test]
fn hidden_and_verbatim_html_sources_never_enter_a_batch() {
    for (i, hidden) in [
        "<!--\n<img src=\"a.png\">\n-->",
        "<div>\n<!--\n<img src=\"a.png\">\n-->\n</div>",
        "<pre>\n<img src=\"a.png\">\n</pre>",
        "<script>\nlet demo = '<img src=\"a.png\">';\n</script>",
        "<code><img src=\"a.png\"></code>",
    ]
    .iter()
    .enumerate()
    {
        let body = format!("{hidden}\n\n![visible](<图 2.png>)");
        let app = sample(&format!("upload-hidden-{i}"), &body);
        let plan = scan(&app, None);
        assert_eq!(plan.files.len(), 1, "{hidden}");
        assert_eq!(plan.files[0].name(), "图 2.png");
    }
}

#[test]
fn ignore_rules_apply_to_scan_and_late_file_reads() {
    let app = sample(
        "upload-ignored",
        "![private](a.png)\n\n![visible](<图 2.png>)",
    );
    let root = app.active_folder().unwrap();
    let plan = scan(&app, None);
    fs::write(root.join(".gitignore"), "a.png\n").unwrap();
    assert!(plan.files[0].read().is_err());
    let plan = scan(&app, None);
    assert_eq!(plan.files.len(), 1);
    assert_eq!(plan.files[0].name(), "图 2.png");
    assert_eq!(plan.skipped.ignored, 1);
    assert_eq!(plan.skipped.reason(), Some(t!("host-insert-ignored")));
}

#[test]
fn switching_off_revokes_queued_work_even_if_reenabled() {
    use crate::layout::{DesktopSetting, Setting};
    let mut app = sample("upload-revoke", "![file](a.png)");
    let (_tx, rx) = mpsc::channel();
    let cancelled = Arc::new(AtomicBool::new(false));
    app.tasks.uploads.pending = Some(Pending {
        rx,
        cancelled: cancelled.clone(),
        port: app.upload_port(),
        excludes: app.config.files_exclude.clone(),
    });
    let toggle = Setting::Desktop(DesktopSetting::ImageUpload);
    app.settings_toggle(toggle);
    app.settings_toggle(toggle);
    assert!(cancelled.load(Ordering::Relaxed));
}

#[test]
fn last_result_survives_an_unrelated_notice() {
    use crate::keymap::Action::ShowImageUploadResult;
    let mut app = sample("upload-recover", BODY);
    assert!(!app.action_available(ShowImageUploadResult));
    let plan = scan(&app, None);
    finish(
        &mut app,
        plan,
        vec![Ok(FIRST.into()), Err(Failure::Rejected)],
    );
    app.notify(NoticeKind::Info, "Saved");
    assert!(app.notice.action.is_none());
    let report = app.tasks.uploads.last.as_ref().unwrap();
    assert_eq!(report.links, [FIRST]);
    assert_eq!(report.retry.as_ref().unwrap().files.len(), 1);
    assert!(app.action_available(ShowImageUploadResult));
    assert!(app.run_action(ShowImageUploadResult));
    assert!(app.alert_key(
        &winit::keyboard::Key::Named(winit::keyboard::NamedKey::Escape),
        false
    ));
}

#[test]
fn excluded_directories_and_changed_settings_block_uploads() {
    let mut app = sample(
        "upload-excludes",
        "![hidden](private/a.png)\n\n![visible](a.png)",
    );
    let root = app.active_folder().unwrap();
    fs::create_dir_all(root.join("private")).unwrap();
    fs::copy(root.join("a.png"), root.join("private/a.png")).unwrap();
    let plan = scan(&app, None);
    assert_eq!(plan.files.len(), 2);
    let (_tx, rx) = mpsc::channel();
    let cancelled = Arc::new(AtomicBool::new(false));
    app.tasks.uploads.pending = Some(Pending {
        rx,
        cancelled: cancelled.clone(),
        port: app.upload_port(),
        excludes: app.config.files_exclude.clone(),
    });
    let mut config = app.config.clone();
    config.files_exclude.push("private/".into());
    app.adopt_config(config);
    assert!(cancelled.load(Ordering::Acquire));
    assert!(plan.check(&app).is_err());
    assert_eq!(scan(&app, None).references(), 1);
}

#[cfg(unix)]
#[test]
fn ignored_aliases_cannot_authorize_their_targets() {
    let app = sample("upload-alias", "![alias](alias.png)");
    let root = app.active_folder().unwrap();
    std::os::unix::fs::symlink("a.png", root.join("alias.png")).unwrap();
    let plan = scan(&app, None);
    assert_eq!(plan.references(), 1);
    fs::write(root.join(".gitignore"), "alias.png\n").unwrap();
    assert!(plan.files[0].read().is_err());
    assert_eq!(scan(&app, None).references(), 0);
}

#[test]
fn selecting_a_provider_changes_visible_settings_and_invalidates_stale_work() {
    use crate::layout::{DesktopSetting, Setting, SettingsPage};
    let mut app = sample("image-hosts-profile", BODY);
    let plan = scan(&app, None);
    app.open_settings();
    app.settings_show_page(SettingsPage::Images);
    let profile = Setting::ImageHost(Field::Profile);
    let port = Setting::Desktop(DesktopSetting::ImageUploadPort);
    let entry = Setting::ImageUploads;
    assert!(app.settings_layout().row(entry).is_some());
    assert!(app.settings_layout().row(profile).is_none());
    assert!(Setting::found("picgo", app.settings_modules()).contains(&entry));
    app.settings_open_result(entry);
    assert!(app.settings_layout().row(profile).is_some());
    assert!(app.settings_layout().row(port).is_none());
    let index = Provider::ALL
        .iter()
        .position(|&p| p == Provider::Github)
        .unwrap();
    use crate::app::{MenuCommand, MenuEntry, MenuTarget};
    app.settings_scroll_setting_into_view(profile);
    app.settings_open_menu(profile);
    let menu = app
        .overlays
        .context_menu
        .as_ref()
        .expect("image host picker");
    let command = MenuCommand::ImageHost(app.host_menu().1 + index);
    assert!(matches!(menu.target, MenuTarget::ImageHosts));
    assert_eq!(App::menu_setting_anchor(&menu.target), Some(profile));
    assert!(app.settings_menu_open(profile));
    assert!(app.settings_menu_open(Setting::ImageHost(Field::Repo)));
    assert!(!app.settings_menu_open(Setting::MarkdownDropFileAction));
    assert!(MenuEntry::offers(&menu.entries, command));
    app.run_menu_command(command);
    assert_eq!(app.host_summary().0, Provider::Github);
    assert!(
        app.settings_layout()
            .row(Setting::ImageHost(Field::Repo))
            .is_some()
    );
    assert!(
        app.settings_layout()
            .row(Setting::ImageHost(Field::Bucket))
            .is_none()
    );
    assert!(app.settings_layout().row(port).is_none());
    let repo = Setting::ImageHost(Field::Repo);
    app.settings_start_editing(repo);
    app.edit_field(|field| field.insert("owner/images"));
    app.settings_commit_field();
    assert_eq!(app.host_value(Field::Repo), "owner/images");
    assert_eq!(
        Book::load().unwrap().current().value(Field::Repo),
        "owner/images"
    );
    assert!(plan.check(&app).is_err());
    assert_eq!(
        Field::Domain.hint(Provider::Github),
        "https://images.example.org"
    );
    assert_eq!(Field::Domain.hint(Provider::R2), t!("host-domain-required"));
    let remove = Setting::ImageHost(Field::Remove);
    assert!(app.settings_layout().row(remove).is_some());
    assert!(app.close_settings_subpage());
    assert_eq!(app.settings.selected, entry);
    assert!(app.settings_popup_label(entry).contains("GitHub"));
    assert!(app.settings_layout().row(repo).is_none());
    app.settings_open_menu(entry);
    assert!(app.settings_layout().row(repo).is_none());
    assert!(app.settings_layout().row(remove).is_none());
    app.settings_open_menu(Setting::ImageHost(Field::Edit));
    assert!(app.settings_layout().row(repo).is_some());
    app.choose_host(0);
    assert_eq!(app.host_summary().0, Provider::PicGo);
    assert!(app.settings_layout().row(port).is_none());
    assert!(app.settings_layout().row(repo).is_none());
}

#[test]
fn custom_folder_grant_is_limited_to_the_new_copy_and_its_revision() {
    let mut app = sample("image-host-copy", "");
    let folder = sample_folder("image-host-shared");
    let copy = folder.join("new.png");
    let other = folder.join("old.png");
    let png = fs::read(app.active_folder().unwrap().join("a.png")).unwrap();
    fs::write(&copy, &png).unwrap();
    fs::write(&other, &png).unwrap();
    app.config.markdown_image_folder = Some(folder.to_string_lossy().into_owned());
    let body = format!(
        "![new](<{}>)\n\n![old](<{}>)",
        copy.display(),
        other.display()
    );
    app.run(Edit::Insert(body.clone()));
    let mut scope = Scope::capture(&app).unwrap();
    Arc::make_mut(&mut scope.profile).auto = true;
    let inserted = InsertedScan {
        profile: (*scope.profile).clone(),
        targets: vec![copy.clone(), other],
        created_copies: [(
            copy.clone(),
            plinth_backend::fs::symlink_metadata(&copy).unwrap(),
        )]
        .into(),
        origin_version: 1,
        keep_local: false,
    };
    let scan_copy = || {
        Plan::scan(
            scope.clone(),
            36677,
            &body,
            Some(0..body.len()),
            Some(&inserted),
        )
        .unwrap()
    };
    let plan = scan_copy();
    assert_eq!(plan.references(), 1);
    assert_eq!(plan.skipped.outside, 1);
    assert_eq!(plan.files[0].read().unwrap().0, png);
    assert!(!plan.files[0].allowed_to_remove());
    fs::write(folder.join(".gitignore"), "new.png").unwrap();
    assert!(plan.files[0].read().is_err());
    assert_eq!(scan_copy().skipped.ignored, 1);
    fs::remove_file(folder.join(".gitignore")).unwrap();
    fs::write(copy, b"changed").unwrap();
    assert!(plan.files[0].read().is_err());
    assert_eq!(scan_copy().skipped.unavailable, 1);
}

#[test]
fn inserting_a_file_does_not_auto_authorize_other_sources() {
    let app = sample("image-hosts-fence", BODY);
    let mut plan = scan(&app, None);
    let mut saved = plan.scope.profile.as_ref().clone();
    saved.auto = true;
    plan.scope.profile = Arc::new(saved.clone());
    let only = plan.files[1].path.clone();
    plan.retain_inserted(&saved, &[only], &Default::default());
    assert_eq!(plan.references(), 1);
    saved.auto = false;
    plan.retain_inserted(&saved, &[], &Default::default());
    assert_eq!(plan.references(), 0);
}

#[cfg(unix)]
#[test]
fn automatic_file_insertion_uses_the_configured_program_only_for_new_images() {
    use std::os::unix::fs::PermissionsExt;
    let mut app = sample("image-auto-insert", "![existing](a.png)\n\n");
    let root = app.active_folder().unwrap().to_path_buf();
    let script = root.join("trusted upload");
    fs::write(
        &script,
        b"#!/bin/sh\n[ -f \"$1\" ] || exit 1\nprintf 'https://cdn.example.org/new.png\\n'\n",
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
    let index = Provider::ALL
        .iter()
        .position(|&p| p == Provider::Command)
        .unwrap();
    app.choose_host(app.host_menu().1 + index);
    app.set_host_value(Field::Program, script.to_str().unwrap())
        .unwrap();
    app.set_host_auto(true);
    assert!(app.host_summary().2);
    app.paste_files(&[root.join("图 2.png")]);
    assert!(text(&app).contains("![existing](a.png)"));
    assert!(
        text(&app).contains("https://cdn.example.org/new.png"),
        "{}",
        text(&app)
    );
    app.run(Edit::Undo);
    assert!(!text(&app).contains("https://cdn.example.org/new.png"));
    assert!(root.join("图 2.png").exists());
    let external = sample_folder("image-custom-attachments");
    app.config.markdown_image_folder = Some(external.to_string_lossy().into_owned());
    let png = fs::read(root.join("a.png")).unwrap();
    app.paste_image(&png);
    assert!(
        text(&app).contains("https://cdn.example.org/new.png"),
        "{}",
        text(&app)
    );
    assert_eq!(fs::read(external.join("image.png")).unwrap(), png);
    app.run(Edit::Undo);
    assert!(!text(&app).contains("https://cdn.example.org/new.png"));
    // An existing sibling never gains upload permission through the save preference.
    app.run(Edit::Insert(format!(
        "\n\n![other](<{}>)",
        external.join("image.png").display()
    )));
    let manual = scan(&app, None);
    assert_eq!(manual.references(), 2);
    assert!(manual.skipped.outside > 0);
    assert_eq!(manual.skipped.reason(), Some(t!("host-insert-outside")));

    let source = sample_folder("image-drop-original").join("photo.png");
    fs::write(&source, &png).unwrap();
    app.run(Edit::Insert("\n\n".into()));
    app.paste_files(std::slice::from_ref(&source));
    assert!(text(&app).contains("https://cdn.example.org/new.png"));
    assert_eq!(fs::read(source).unwrap(), png);
    assert_eq!(fs::read(external.join("photo.png")).unwrap(), png);
    app.run(Edit::Undo);
    app.set_host_auto(false);
    app.paste_files(&[root.join("a.png")]);
    assert!(!text(&app).contains("https://cdn.example.org/new.png"));
}

#[cfg(unix)]
#[test]
fn keep_local_false_removes_only_generated_copies_and_keeps_undo_clean() {
    use std::os::unix::fs::PermissionsExt;
    let mut app = sample("image-drop-local-copy", "");
    let root = app.active_folder().unwrap().to_path_buf();
    let script = root.join("upload.sh");
    fs::write(
        &script,
        b"#!/bin/sh\n[ -f \"$1\" ] || exit 1\nprintf 'https://cdn.example.org/uploaded.png\\n'\n",
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
    let index = Provider::ALL
        .iter()
        .position(|&p| p == Provider::Command)
        .unwrap();
    app.choose_host(app.host_menu().1 + index);
    app.set_host_value(Field::Program, script.to_str().unwrap())
        .unwrap();
    app.set_host_auto(true);
    app.config.markdown_image_folder = Some("assets".into());
    app.config.markdown_image_upload_keep_local = Some(false);

    // 1. Pasting a clipboard screenshot removes the generated copy and Undo never points to it.
    let png = plinth_editor::paste::encode_png(1, 1, &[10, 20, 30, 255]).unwrap();
    app.paste_image(&png);
    let after_paste = text(&app);
    assert!(
        after_paste.contains("https://cdn.example.org/uploaded.png"),
        "{after_paste}"
    );
    assert!(!root.join("assets/image.png").exists());
    app.run(Edit::Undo);
    assert_eq!(text(&app), "");
    app.run(Edit::Redo);
    assert_eq!(text(&app), after_paste);

    // 2. External image: original outside workspace stays, generated copy in assets/ is deleted.
    let external_dir = sample_folder("image-drop-external-src");
    let external_img = external_dir.join("ext.png");
    fs::write(&external_img, &png).unwrap();
    app.run(Edit::Insert("\n\n".into()));
    app.paste_files(std::slice::from_ref(&external_img));
    assert!(external_img.exists(), "external original must stay");
    assert!(
        !root.join("assets/ext.png").exists(),
        "generated attachment copy should be removed"
    );

    // 3. Existing workspace image with CopyExternal is NEVER removed.
    app.run(Edit::Insert("\n\n".into()));
    app.paste_files(&[root.join("a.png")]);
    assert!(
        root.join("a.png").exists(),
        "existing workspace image must never be deleted"
    );

    // 4. Existing attachment already inside assets/ with CopyAlways is NEVER removed.
    let existing_att = root.join("assets/kept.png");
    fs::create_dir_all(root.join("assets")).unwrap();
    fs::write(&existing_att, &png).unwrap();
    app.config.markdown_image_insert_action = Some(plinth_config::ImageInsertAction::CopyAlways);
    app.run(Edit::Insert("\n\n".into()));
    app.paste_files(std::slice::from_ref(&existing_att));
    assert!(
        existing_att.exists(),
        "historical attachment already inside assets/ must never be deleted"
    );

    // 5. Failed upload keeps the generated copy on disk.
    fs::write(&script, b"#!/bin/sh\nexit 1\n").unwrap();
    app.run(Edit::Insert("\n\n".into()));
    app.paste_image(&png);
    assert!(
        root.join("assets/image.png").exists(),
        "failed upload must preserve generated copy"
    );

    // 6. Another workspace note referencing the copy prevents deletion.
    fs::write(
        &script,
        b"#!/bin/sh\n[ -f \"$1\" ] || exit 1\nprintf 'https://cdn.example.org/uploaded.png\\n'\n",
    )
    .unwrap();
    fs::write(root.join("other.md"), "![shared](assets/image-1.png)\n").unwrap();
    app.run(Edit::Insert("\n\n".into()));
    app.paste_image(&png);
    assert!(
        root.join("assets/image-1.png").exists(),
        "copy referenced by another note must be kept"
    );

    // 7. Image upload off + KeepPath + Absolute links directly without copying.
    app.config.markdown_image_upload = Some(false);
    app.config.markdown_image_insert_action = Some(plinth_config::ImageInsertAction::KeepPath);
    app.config.markdown_image_path_style = Some(plinth_config::ImagePathStyle::Absolute);
    app.run(Edit::Insert("\n\n".into()));
    let direct = external_dir.join("direct.png");
    fs::write(&direct, &png).unwrap();
    app.paste_files(std::slice::from_ref(&direct));
    assert!(text(&app).contains(&direct.to_string_lossy().to_string()));
    assert!(!root.join("assets/direct.png").exists());

    let _ = fs::remove_dir_all(&external_dir);
}

#[test]
fn single_insert_delays_progress_and_keeps_failed_upload_retryable() {
    use web_time::{Duration, Instant};
    let mut app = sample("image-insert-progress", "![A](a.png)");
    let plan = scan(&app, None);
    let doc = app.editor.active().unwrap();
    let due = Instant::now() + Duration::from_millis(500);
    app.tasks.uploads.automatic = Some(SingleInsert {
        doc: doc.id,
        revision: doc.revision,
        local: plan.files[0].path.clone(),
        range: 0..text(&app).len(),
        due: Some(due),
    });
    assert_eq!(app.upload_tick(due - Duration::from_millis(1)), Some(due));
    assert!(app.notice.action.is_none());
    assert_eq!(app.upload_tick(due), None);
    assert_eq!(app.notice.action, Some(NoticeAction::CancelImageUpload));
    finish(&mut app, plan, vec![Err(Failure::Rejected)]);
    assert!(matches!(
        app.notice.action,
        Some(NoticeAction::RetryImageUpload)
    ));
    assert_eq!(text(&app), "![A](a.png)");
    // The shortcut must recheck permissions even though it has a saved plan.
    app.config.markdown_image_upload = Some(false);
    app.run_notice_action();
    assert!(app.tasks.uploads.pending.is_none());
    assert!(
        app.notice
            .text
            .as_deref()
            .is_some_and(|s| s.contains(t!("upload-image-stopped")))
    );
    assert_eq!(text(&app), "![A](a.png)");
}
