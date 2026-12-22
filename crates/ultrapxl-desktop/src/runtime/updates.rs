//! A manual release check. The worker never owns a window or a photo path.
use semver::Version;
use std::{
    cmp::Ordering,
    ffi::c_void,
    ptr::{null, null_mut},
    sync::{Mutex, mpsc},
    time::{Duration, Instant},
};
use windows_sys::{Win32::Networking::WinHttp::*, w};

#[derive(Debug, PartialEq)]
pub(crate) enum Status {
    Available(String),
    Current,
    Ahead(String),
    Unpublished,
    RateLimited,
    Failed,
}

pub(crate) fn start() -> Option<mpsc::Receiver<Status>> {
    // A closed dialog drops its receiver immediately. Reopening it shouldn't
    // start an unbounded number of requests on a slow connection.
    static ACTIVE: Mutex<()> = Mutex::new(());
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("release check".into())
        .spawn(move || {
            let status = if let Ok(_guard) = ACTIVE.try_lock() {
                request().unwrap_or(Status::Failed)
            } else {
                Status::Failed
            };
            let _ = tx.send(status);
        })
        .ok()?;
    Some(rx)
}

fn compare(body: &[u8], installed: &str) -> Option<Status> {
    let release: serde_json::Value = serde_json::from_slice(body).ok()?;
    if release["draft"] != false || release["prerelease"] != false {
        return None;
    }
    let tag = release["tag_name"].as_str()?;
    let latest = Version::parse(tag.strip_prefix('v').unwrap_or(tag)).ok()?;
    if !latest.pre.is_empty() {
        return None;
    }
    let label = format!("{}.{}.{}", latest.major, latest.minor, latest.patch);
    if label.len() > 24 {
        return None;
    }
    Some(
        match latest.cmp_precedence(&Version::parse(installed).ok()?) {
            Ordering::Greater => Status::Available(label),
            Ordering::Equal => Status::Current,
            Ordering::Less => Status::Ahead(label),
        },
    )
}

struct Handle(*mut c_void);

impl Handle {
    fn new(raw: *mut c_void) -> Option<Self> {
        (!raw.is_null()).then_some(Self(raw))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle came from WinHTTP and has a single owner.
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}

fn request() -> Option<Status> {
    let started = Instant::now();
    // SAFETY: this worker uses synchronous WinHTTP with static strings.
    // Handles drop in reverse order. Each output buffer and byte count
    // stays valid for the duration of its call.
    unsafe {
        let session = Handle::new(WinHttpOpen(
            w!("UltraPXL"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        if WinHttpSetTimeouts(session.0, 4000, 5000, 5000, 5000) == 0 {
            return None;
        }
        let host = Handle::new(WinHttpConnect(session.0, w!("api.github.com"), 443, 0))?;
        let req = Handle::new(WinHttpOpenRequest(
            host.0,
            w!("GET"),
            w!("/repos/Avaxerrr/UltraPXL/releases/latest"),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        let flags = WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_REDIRECTS;
        if WinHttpSetOption(
            req.0,
            WINHTTP_OPTION_DISABLE_FEATURE,
            (&raw const flags).cast(),
            size_of_val(&flags) as u32,
        ) == 0
            || WinHttpSendRequest(
                req.0,
                w!("Accept: application/vnd.github+json\r\n"),
                u32::MAX,
                null(),
                0,
                0,
                0,
            ) == 0
            || WinHttpReceiveResponse(req.0, null_mut()) == 0
        {
            return None;
        }
        let mut status = 0u32;
        let mut size = size_of_val(&status) as u32;
        if WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&raw mut status).cast(),
            &mut size,
            null_mut(),
        ) == 0
        {
            return None;
        }
        match status {
            200 => (),
            404 => return Some(Status::Unpublished),
            403 | 429 => return Some(Status::RateLimited),
            _ => return None,
        }
        let mut body = Vec::new();
        let mut buf = [0u8; 8192];
        while started.elapsed() < Duration::from_secs(15) {
            let mut read = 0;
            if WinHttpReadData(req.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut read) == 0
                || body.len() + read as usize > 1024 * 1024
            {
                return None;
            }
            if read == 0 {
                return compare(&body, env!("CARGO_PKG_VERSION"));
            }
            body.extend_from_slice(&buf[..read as usize]);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compare_published_versions_numerically() {
        let check = |tag: &str| {
            let body = serde_json::json!({"tag_name": tag, "draft": false, "prerelease": false});
            compare(body.to_string().as_bytes(), "0.1.9")
        };
        assert_eq!(check("v0.1.10"), Some(Status::Available("0.1.10".into())));
        assert_eq!(check("0.1.9+build"), Some(Status::Current));
        assert_eq!(check("v0.1.8"), Some(Status::Ahead("0.1.8".into())));
        for bad in ["latest", "v0.1", "v0.2.0-rc.1", "v1.2.3/other"] {
            assert_eq!(check(bad), None);
        }
    }

    #[test]
    fn unexpected_responses_cannot_report_success() {
        for bad in [
            "not JSON",
            "{}",
            r#"{"tag_name":"v1.0.0","draft":true,"prerelease":false}"#,
            r#"{"tag_name":"v1.0.0","draft":false,"prerelease":true}"#,
        ] {
            assert_eq!(compare(bad.as_bytes(), "0.1.0"), None);
        }
    }

    #[test]
    #[ignore = "contacts the public UltraPXL releases endpoint"]
    fn live_release_check() {
        let status = start()
            .unwrap()
            .recv_timeout(Duration::from_secs(30))
            .unwrap();
        println!("GitHub release check: {status:?}");
        assert!(!matches!(status, Status::Failed | Status::RateLimited));
    }
}
