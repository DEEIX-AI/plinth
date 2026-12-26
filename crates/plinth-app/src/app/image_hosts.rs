//! Upload preferences exposed by the shared settings renderer. Only desktop
//! builds register the rows or have access to credentials and transports.
use crate::layout::SettingControl;
use plinth_i18n::t;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Provider {
    #[default]
    PicGo,
    PicList,
    Github,
    Oss,
    Cos,
    Qiniu,
    R2,
    S3,
    Compatible,
    Http,
    Command,
    Plugin,
}

impl Provider {
    pub(crate) const ALL: [Self; 12] = [
        Self::PicGo,
        Self::PicList,
        Self::Github,
        Self::Oss,
        Self::Cos,
        Self::Qiniu,
        Self::R2,
        Self::S3,
        Self::Compatible,
        Self::Http,
        Self::Command,
        Self::Plugin,
    ];

    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::PicGo => "PicGo",
            Self::PicList => "PicList",
            Self::Github => "GitHub",
            Self::Oss => t!("host-oss"),
            Self::Cos => t!("host-cos"),
            Self::Qiniu => t!("host-qiniu"),
            Self::R2 => "Cloudflare R2",
            Self::S3 => "Amazon S3",
            Self::Compatible => t!("host-compatible"),
            Self::Http => "HTTP API",
            Self::Command => t!("host-command"),
            Self::Plugin => t!("host-plugin"),
        }
    }

    pub(crate) fn local(self) -> bool {
        matches!(self, Self::PicGo | Self::PicList)
    }
    pub(crate) fn storage(self) -> bool {
        matches!(
            self,
            Self::Oss | Self::Cos | Self::Qiniu | Self::R2 | Self::S3 | Self::Compatible
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Field {
    Profile,
    Edit,
    Name,
    Repo,
    Branch,
    Bucket,
    Region,
    Account,
    Endpoint,
    Access,
    Prefix,
    Domain,
    Program,
    Arguments,
    Manifest,
    Part,
    Pointer,
    Header,
    Secret,
    Forget,
    Auto,
    Remove,
}

impl Field {
    pub(crate) const CONNECTION: [Self; 16] = [
        Self::Repo,
        Self::Branch,
        Self::Bucket,
        Self::Region,
        Self::Account,
        Self::Endpoint,
        Self::Access,
        Self::Prefix,
        Self::Domain,
        Self::Program,
        Self::Arguments,
        Self::Manifest,
        Self::Part,
        Self::Pointer,
        Self::Header,
        Self::Secret,
    ];
    pub(crate) fn in_summary(self) -> bool {
        matches!(self, Self::Profile | Self::Auto | Self::Edit)
    }

    pub(crate) fn in_form(self, p: Provider, saved: bool) -> bool {
        use Field::*;
        match self {
            Profile | Auto | Edit => false,
            Name | Remove => true,
            Repo | Branch => p == Provider::Github,
            Bucket | Access => p.storage(),
            Prefix | Domain => p.storage() || p == Provider::Github,
            Region => p.storage() && p != Provider::R2,
            Account => p == Provider::R2,
            Endpoint => matches!(p, Provider::Http | Provider::Compatible),
            Program | Arguments => p == Provider::Command,
            Manifest => p == Provider::Plugin,
            Part | Pointer | Header => p == Provider::Http,
            Secret => !p.local() && p != Provider::Command,
            Forget => saved,
        }
    }
    pub(crate) fn control(self) -> SettingControl {
        match self {
            Self::Profile => SettingControl::Choice,
            Self::Edit | Self::Secret | Self::Forget | Self::Remove => SettingControl::Button,
            Self::Auto => SettingControl::Switch,
            _ => SettingControl::Text,
        }
    }
    pub(crate) fn label(self) -> &'static str {
        use Field::*;
        match self {
            Profile => t!("host-profile"),
            Edit => t!("host-connection"),
            Name => t!("host-name"),
            Repo => t!("host-repo"),
            Branch => t!("host-branch"),
            Bucket => t!("host-bucket"),
            Region => t!("host-region"),
            Account => t!("host-account"),
            Endpoint => t!("host-endpoint"),
            Access => "Access Key ID",
            Prefix => t!("host-prefix"),
            Domain => t!("host-domain"),
            Program => t!("host-program"),
            Arguments => t!("host-arguments"),
            Manifest => t!("host-manifest"),
            Part => t!("host-part"),
            Pointer => t!("host-pointer"),
            Header => t!("host-header"),
            Secret => t!("host-secret"),
            Forget => t!("host-forget"),
            Auto => t!("host-auto"),
            Remove => t!("host-remove"),
        }
    }
    pub(crate) fn description(self) -> Option<&'static str> {
        use Field::*;
        Some(match self {
            Profile => t!("host-profile-desc"),
            Endpoint => t!("host-endpoint-desc"),
            Domain => t!("host-domain-desc"),
            Program => t!("host-program-desc"),
            Arguments => t!("host-arguments-desc"),
            Manifest => t!("host-manifest-desc"),
            Secret => t!("host-secret-desc"),
            Auto => t!("host-auto-desc"),
            Header => t!("host-header-desc"),
            Remove => t!("host-remove-desc"),
            Region => t!("host-region-desc"),
            _ => return None,
        })
    }
    pub(crate) fn hint(self, provider: Provider) -> &'static str {
        use Field::*;
        match self {
            Repo => "owner/repo",
            Branch => t!("host-default-branch"),
            Bucket if provider == Provider::Cos => "images-APPID",
            Bucket => "my-images",
            Region => match provider {
                Provider::Oss => "cn-hangzhou",
                Provider::Cos => "ap-guangzhou",
                Provider::Qiniu => "cn-east-1",
                _ => "us-east-1",
            },
            Endpoint if provider == Provider::Http => "https://…/upload",
            Endpoint => "https://…",
            Domain if matches!(provider, Provider::Qiniu | Provider::R2) => {
                t!("host-domain-required")
            }
            Domain => "https://images.example.org",
            Prefix => "images",
            Arguments => r#"["upload", "{file}"]"#,
            Manifest => "…/uploader.json",
            Part => "file",
            Pointer => "/url",
            Header => "Authorization",
            _ => "",
        }
    }
}
