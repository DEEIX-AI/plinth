//! `system` 的测试：交给系统打开的链接只放行网页和邮件。

use super::*;

#[test]
fn only_web_and_mail_links_go_to_the_system() {
    for url in ["https://docs.rs", "HTTP://x", "mailto:a@b.c"] {
        assert!(openable_url(url), "{url}");
        assert!(open_url(url).is_ok(), "{url}");
    }
    for url in [
        "file:///Applications/Calculator.app",
        "smb://host/share",
        "-a/Applications/Calculator.app",
        "/tmp/x.command",
        "x-man-page://ls",
        "",
    ] {
        assert!(!openable_url(url), "{url}");
        let error = open_url(url).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied, "{url}");
    }
}

#[test]
fn explorer_gets_the_path_quoted_on_its_own() {
    let select = explorer_select(Path::new(r"C:\My Books\a b.epub"));
    assert_eq!(select, r#"/select,"C:\My Books\a b.epub""#);
}

#[test]
fn sync_provider_detection_distinguishes_cloud_clients_from_local_folders() {
    assert_eq!(
        detect_sync_provider(Path::new("/Users/demo/OneDrive - Contoso/Notes")),
        SyncProvider::OneDrive
    );
    assert_eq!(
        detect_sync_provider(Path::new("/Users/demo/Library/CloudStorage/Dropbox/Notes")),
        SyncProvider::Dropbox
    );
    assert_eq!(
        detect_sync_provider(Path::new(
            "/Users/demo/Library/CloudStorage/GoogleDrive-a/My Drive"
        )),
        SyncProvider::GoogleDrive
    );
    assert_eq!(
        detect_sync_provider(Path::new("/Users/demo/Documents/notes")),
        SyncProvider::Local
    );
    assert!(!SyncProvider::Local.is_system_managed());
    assert!(SyncProvider::OneDrive.is_system_managed());

    if cfg!(target_os = "macos") {
        assert_eq!(
            detect_sync_provider(Path::new(
                "/Users/demo/Library/Mobile Documents/com~apple~CloudDocs/Plinth"
            )),
            SyncProvider::ICloud
        );
        assert!(SyncProvider::ICloud.is_system_managed());
    }

    if let Some(home) = std::env::var_os("HOME") {
        let joined = PathBuf::from(&home).join("Notes/wiki");
        assert_eq!(abbreviate_home(&joined), "~/Notes/wiki");
    }
}
