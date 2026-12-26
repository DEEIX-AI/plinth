//! No plaintext fallback. Only an opaque account ID is written into the preset.
use super::Failure;
const SERVICE: &str = "com.plinth.image-upload";

pub(super) fn read(account: &str) -> Result<String, Failure> {
    let value = String::from_utf8(native::read(account)?).map_err(|_| Failure::Credential)?;
    valid(&value)?;
    Ok(value)
}

fn valid(value: &str) -> Result<(), Failure> {
    if value.is_empty()
        || value.len() > 2048
        || !value.bytes().all(|b| b.is_ascii_graphic() || b == b' ')
    {
        return Err(Failure::Credential);
    }
    Ok(())
}

pub(super) fn set(account: &str, value: Option<&str>) -> Result<(), Failure> {
    if let Some(value) = value {
        valid(value)?;
    }
    native::set(account, value)
}

#[cfg(target_os = "macos")]
mod native {
    use super::*;
    use security_framework::passwords::{
        delete_generic_password, get_generic_password, set_generic_password,
    };
    pub(super) fn read(account: &str) -> Result<Vec<u8>, Failure> {
        get_generic_password(SERVICE, account).map_err(|_| Failure::Credential)
    }
    pub(super) fn set(account: &str, value: Option<&str>) -> Result<(), Failure> {
        match value {
            Some(text) => set_generic_password(SERVICE, account, text.as_bytes()),
            None => delete_generic_password(SERVICE, account),
        }
        .map_err(|_| Failure::Credential)
    }
}

#[cfg(windows)]
mod native {
    use super::*;
    use windows::Win32::Security::Credentials::{
        CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree,
        CredReadW, CredWriteW,
    };
    use windows::core::{PCWSTR, PWSTR};
    fn target(account: &str) -> Vec<u16> {
        format!("{SERVICE}/{account}\0").encode_utf16().collect()
    }
    #[allow(
        unsafe_code,
        reason = "calls CredReadW and releases its buffer with CredFree"
    )]
    pub(super) fn read(account: &str) -> Result<Vec<u8>, Failure> {
        let name = target(account);
        let mut item = std::ptr::null_mut();
        // SAFETY: the nul-terminated name lives through the call. A successful
        // read owns one allocation that we copy before freeing with CredFree.
        unsafe {
            CredReadW(PCWSTR(name.as_ptr()), CRED_TYPE_GENERIC, None, &mut item)
                .map_err(|_| Failure::Credential)?;
            let n = (*item).CredentialBlobSize as usize;
            let raw = (*item).CredentialBlob;
            let result = if raw.is_null() || n > 2048 {
                Err(Failure::Credential)
            } else {
                Ok(std::slice::from_raw_parts(raw, n).to_vec())
            };
            CredFree(item.cast());
            result
        }
    }
    #[allow(
        unsafe_code,
        reason = "calls CredWriteW or CredDeleteW with owned buffers"
    )]
    pub(super) fn set(account: &str, value: Option<&str>) -> Result<(), Failure> {
        let mut name = target(account);
        // SAFETY: both buffers remain valid for the synchronous call. The
        // credential blob is explicitly sized and is never used as a C string.
        unsafe {
            if let Some(text) = value {
                let mut bytes = text.as_bytes().to_vec();
                let item = CREDENTIALW {
                    Type: CRED_TYPE_GENERIC,
                    TargetName: PWSTR(name.as_mut_ptr()),
                    CredentialBlobSize: bytes.len() as u32,
                    CredentialBlob: bytes.as_mut_ptr(),
                    Persist: CRED_PERSIST_LOCAL_MACHINE,
                    ..Default::default()
                };
                CredWriteW(&item, 0)
            } else {
                CredDeleteW(PCWSTR(name.as_ptr()), CRED_TYPE_GENERIC, None)
            }
        }
        .map_err(|_| Failure::Credential)
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
mod native {
    use super::*;
    use std::{
        io::{Read, Write},
        process::{Command, Stdio},
    };
    fn command(action: &str, account: &str) -> Command {
        let mut cmd = crate::web::command("secret-tool");
        cmd.arg(action);
        if action == "store" {
            cmd.arg("--label=Plinth image upload");
        }
        cmd.args(["service", SERVICE, "account", account])
            .stderr(Stdio::null());
        cmd
    }
    pub(super) fn read(account: &str) -> Result<Vec<u8>, Failure> {
        let mut child = command("lookup", account)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|_| Failure::Credential)?;
        let mut bytes = Vec::new();
        let ok = child
            .stdout
            .take()
            .is_some_and(|out| out.take(2050).read_to_end(&mut bytes).is_ok());
        if !ok || bytes.len() >= 2050 {
            let _ = child.kill();
        }
        if !child.wait().is_ok_and(|s| s.success()) || !ok {
            return Err(Failure::Credential);
        }
        if bytes.last() == Some(&b'\n') {
            bytes.pop();
        }
        Ok(bytes)
    }
    pub(super) fn set(account: &str, value: Option<&str>) -> Result<(), Failure> {
        let mut child = command(if value.is_some() { "store" } else { "clear" }, account)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .map_err(|_| Failure::Credential)?;
        let ok = child.stdin.take().is_some_and(|mut input| {
            input
                .write_all(value.unwrap_or_default().as_bytes())
                .is_ok()
        });
        if child.wait().is_ok_and(|s| s.success()) && ok {
            Ok(())
        } else {
            Err(Failure::Credential)
        }
    }
}
