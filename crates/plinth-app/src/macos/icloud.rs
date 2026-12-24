//! Public Foundation and Darwin metadata for iCloud Drive. No file contents are opened here.

use super::files::file_url;
use super::*;
use objc2::rc::autoreleasepool;

/// 应用自有 Apple Developer 签名时启用的专属 iCloud Ubiquity Container 标识符。
#[cfg_attr(test, allow(dead_code, reason = "called only in non-test builds"))]
pub(crate) const ICLOUD_CONTAINER_ID: &str = "iCloud.io.github.loosand.plinth";

/// 若当前构建带有有效 iCloud Entitlements 与 Provisioning Profile，返回专属容器 `Documents/` 目录；
/// 未签名 / ad-hoc 构建返回 `None`，由调用方回退至标准 iCloud Drive。
#[cfg_attr(test, allow(dead_code, reason = "called only in non-test builds"))]
pub(crate) fn ubiquity_documents_dir() -> Option<PathBuf> {
    autoreleasepool(|_| {
        let id = super::files::ns_string(ICLOUD_CONTAINER_ID)?;
        // SAFETY: `NSFileManager.defaultManager` and `URLForUbiquityContainerIdentifier:` are public
        // Foundation APIs returning an autoreleased `NSURL` (or nil when unentitled). `url_path`
        // copies bytes before the autorelease pool drains.
        unsafe {
            let manager: *mut AnyObject = msg_send![class!(NSFileManager), defaultManager];
            let url: *mut AnyObject =
                msg_send![manager.as_ref()?, URLForUbiquityContainerIdentifier: &*id];
            super::files::url_path(url.as_ref()?).map(|root| root.join("Documents"))
        }
    })
}

#[link(name = "Foundation", kind = "framework")]
unsafe extern "C" {
    static NSURLIsUbiquitousItemKey: &'static AnyObject;
    static NSURLUbiquitousItemDownloadingStatusKey: &'static AnyObject;
    static NSURLUbiquitousItemDownloadingStatusNotDownloaded: &'static AnyObject;
    static NSURLUbiquitousItemUploadingErrorKey: &'static AnyObject;
}

pub(crate) fn is_icloud_item(path: &Path) -> bool {
    autoreleasepool(|_| {
        let Some(url) = file_url(path, true) else {
            return false;
        };
        let mut value: *mut AnyObject = std::ptr::null_mut();
        // SAFETY: Foundation URL resource values can be queried on a worker. The key is a
        // Foundation NSString constant and the returned NSNumber may be nil.
        unsafe {
            let ok: bool = msg_send![&*url, getResourceValue: &mut value,
                forKey: NSURLIsUbiquitousItemKey, error: std::ptr::null_mut::<*mut AnyObject>()];
            ok && value
                .as_ref()
                .is_some_and(|value| msg_send![value, boolValue])
        }
    })
}

/// Availability and an upload diagnostic are independent. Neither is a save receipt.
#[derive(Default)]
pub(crate) struct ICloudFile {
    pub(crate) online_only: bool,
    pub(crate) upload_error: bool,
}

#[allow(
    clippy::disallowed_methods,
    reason = "iCloud Drive status uses local filesystem metadata"
)]
pub(crate) fn icloud_file_status(path: &Path) -> ICloudFile {
    let Ok(metadata) = path.symlink_metadata() else {
        return ICloudFile::default();
    };
    if !metadata.is_file() {
        return ICloudFile::default();
    }
    let mut file = ICloudFile {
        online_only: crate::system::is_dataless(&metadata),
        upload_error: false,
    };
    autoreleasepool(|_| {
        let Some(url) = file_url(path, false) else {
            return;
        };
        // SAFETY: NSArray copies the pointers to live Foundation keys. The URL, dictionary,
        // and resource values remain alive within this worker's autorelease pool.
        unsafe {
            let keys: [*const AnyObject; 2] = [
                NSURLUbiquitousItemDownloadingStatusKey,
                NSURLUbiquitousItemUploadingErrorKey,
            ];
            let array: *mut AnyObject =
                msg_send![class!(NSArray), arrayWithObjects: keys.as_ptr(), count: keys.len()];
            let values: *mut AnyObject = msg_send![&*url, resourceValuesForKeys: array,
                error: std::ptr::null_mut::<*mut AnyObject>()];
            let Some(values) = values.as_ref() else {
                return;
            };
            let status: *mut AnyObject =
                msg_send![values, objectForKey: NSURLUbiquitousItemDownloadingStatusKey];
            file.online_only |= status.as_ref().is_some_and(|value| {
                msg_send![value, isEqual: NSURLUbiquitousItemDownloadingStatusNotDownloaded]
            });
            let error: *mut AnyObject =
                msg_send![values, objectForKey: NSURLUbiquitousItemUploadingErrorKey];
            file.upload_error = error
                .as_ref()
                .is_some_and(|value| msg_send![value, isKindOfClass: class!(NSError)]);
        }
    });
    file
}
