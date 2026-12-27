//! Only a verified SetupWeave installation can consume a signed upgrade.
//! The private release key is never part of the application or its CI build.
use super::{Status, fetch};
use crate::prefs;
use p256::ecdsa::{Signature, VerifyingKey, signature::Verifier};
use semver::Version;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

const PIN: &str = include_str!("../../../../../tools/update-key.hex");
const LIMIT: u64 = 512 * 1024 * 1024;
const SIGNATURE: &str = "setup.sig";
const SETUP: &str = "setup.exe";

fn hex<const N: usize>(text: &str) -> Option<[u8; N]> {
    if !text.is_ascii() || text.len() != 2 * N {
        return None;
    }
    let mut bytes = [0; N];
    for (i, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(bytes)
}

struct Signed {
    version: String,
    size: u64,
    digest: [u8; 32],
}

impl Signed {
    fn parse(input: &[u8], key: &str, installed: &str, previews: bool) -> Option<Self> {
        let (message, signature) = std::str::from_utf8(input)
            .ok()?
            .trim_end()
            .rsplit_once(' ')?;
        let key = VerifyingKey::from_sec1_bytes(&hex::<65>(key.trim())?).ok()?;
        let signature = Signature::from_slice(&hex::<64>(signature)?).ok()?;
        key.verify(message.as_bytes(), &signature).ok()?;
        let mut parts = message.strip_prefix("UltraPXL-Windows-x64-v1 ")?.split(' ');
        let version = parts.next()?;
        let latest = Version::parse(version).ok()?;
        if !super::eligible(&latest, previews)
            || !latest.build.is_empty()
            || version.len() > 24
            || !latest
                .cmp_precedence(&Version::parse(installed).ok()?)
                .is_gt()
        {
            return None;
        }
        let size = parts.next()?.parse().ok()?;
        let digest = hex(parts.next()?)?;
        if parts.next().is_some() || !(1..=LIMIT).contains(&size) {
            return None;
        }
        Some(Self {
            version: version.into(),
            size,
            digest,
        })
    }

    // Keep the file open without write/delete sharing until CreateProcess returns.
    fn verified(&self, path: &Path) -> Option<File> {
        let mut file = OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(path)
            .ok()?;
        if file.metadata().ok()?.len() != self.size {
            return None;
        }
        let mut hash = Sha256::new();
        if io::copy(&mut file, &mut hash).ok()? != self.size
            || <[u8; 32]>::from(hash.finalize()) != self.digest
        {
            return None;
        }
        Some(file)
    }
}

pub(super) fn installed_dir() -> Option<PathBuf> {
    if prefs::portable() {
        return None;
    }
    let dir = std::env::current_exe().ok()?.parent()?.to_owned();
    let receipt = dir.join(".setup/receipt.json");
    if !receipt.is_file() || !dir.join(".setup/maintenance.exe").is_file() {
        return None;
    }
    // A copied installation or a sandbox fixture must never update the
    // registered copy. Only follow this user's actual SetupWeave location.
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};
    use windows_sys::{Win32::System::Registry::*, w};
    let mut buffer = vec![0u16; 32768];
    let mut size = (buffer.len() * 2) as u32;
    // SAFETY: the buffer holds the advertised byte count. Only REG_SZ is accepted.
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\com.avaxerrr.ultrapxl"),
            w!("InstallLocation"),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if result != 0 || size < 2 {
        return None;
    }
    let registered = PathBuf::from(OsString::from_wide(&buffer[..size as usize / 2 - 1]));
    (fs::canonicalize(registered).ok()? == fs::canonicalize(&dir).ok()?).then_some(dir)
}

fn cache() -> Option<PathBuf> {
    installed_dir()?;
    Some(prefs::data_dir()?.join("Updates"))
}

const PREVIEWS: &str = "prereleases";

pub(crate) fn prereleases() -> bool {
    prefs::data_dir().is_some_and(|dir| dir.join("Updates").join(PREVIEWS).is_file())
}

pub(crate) fn set_prereleases(enabled: bool) -> Option<()> {
    let root = prefs::data_dir()?.join("Updates");
    let flag = root.join(PREVIEWS);
    if enabled {
        fs::create_dir_all(&root).ok()?;
        fs::write(flag, b"Include beta and release candidate updates").ok()?;
    } else {
        if flag.try_exists().ok()? {
            fs::remove_file(flag).ok()?;
        }
        // The installer is also rechecked on exit, even if another window
        // holds the download lock during this change.
        cleanup();
    }
    Some(())
}

pub(crate) fn automatic() -> Option<bool> {
    Some(!cache()?.join("manual").try_exists().ok()?)
}

pub(crate) fn set_automatic(enabled: bool) -> Option<()> {
    let root = cache()?;
    fs::create_dir_all(&root).ok()?;
    let flag = root.join("manual");
    if enabled {
        if flag.try_exists().ok()? {
            fs::remove_file(flag).ok()?;
        }
        super::background();
    } else {
        fs::write(flag, b"Manual checks only").ok()?;
        let _ = fs::remove_file(root.join(SIGNATURE));
        let _ = fs::remove_file(root.join(SETUP));
    }
    Some(())
}

pub(super) fn due() -> bool {
    let Some(root) = cache() else {
        return false;
    };
    if fs::create_dir_all(&root).is_err() {
        return false;
    }
    // Serialize automatic check scheduling across viewer processes.
    let Ok(mut stamp) = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .open(root.join("last-check"))
    else {
        return false;
    };
    if stamp.metadata().is_ok_and(|m| {
        m.len() > 0
            && m.modified()
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|d| d < Duration::from_secs(86400))
    }) {
        return false;
    }
    stamp.write_all(b"1").is_ok()
}

fn load(root: &Path) -> Option<Signed> {
    let path = root.join(SIGNATURE);
    if fs::metadata(&path).ok()?.len() > 512 {
        return None;
    }
    Signed::parse(
        &fs::read(path).ok()?,
        PIN,
        env!("CARGO_PKG_VERSION"),
        root.join(PREVIEWS).is_file(),
    )
}

pub(crate) fn queued() -> Option<String> {
    let root = cache()?;
    let signed = load(&root)?;
    (root.join(SETUP).metadata().ok()?.len() == signed.size).then_some(signed.version)
}

pub(super) fn cleanup() {
    let Some(root) = cache() else {
        return;
    };
    let Some(_guard) = lock(&root) else {
        return;
    };
    let _ = fs::remove_file(root.join("download.part"));
    if queued().is_none() {
        let _ = fs::remove_file(root.join(SIGNATURE));
        let _ = fs::remove_file(root.join(SETUP));
    }
}

fn lock(root: &Path) -> Option<File> {
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .open(root.join("download.lock"))
        .ok()
}

pub(super) fn stage(version: &str, auto: bool) -> Option<Status> {
    let root = cache()?;
    stage_from(
        &root,
        version,
        env!("CARGO_PKG_VERSION"),
        auto,
        |path, limit, consume| fetch("github.com", path, limit, consume),
    )
}

fn stage_from(
    root: &Path,
    version: &str,
    installed: &str,
    auto: bool,
    mut get: impl FnMut(&str, u64, &mut dyn FnMut(&[u8]) -> bool) -> Option<u32>,
) -> Option<Status> {
    fs::create_dir_all(root).ok()?;
    let _lock = lock(root)?;
    let manual = root.join("manual");
    let requested = Version::parse(version).ok()?;
    let enabled = || {
        (!auto || matches!(manual.try_exists(), Ok(false)))
            && super::eligible(&requested, root.join(PREVIEWS).is_file())
    };
    if !enabled() {
        return None;
    }
    let asset =
        format!("/Avaxerrr/UltraPXL/releases/download/v{version}/UltraPXL-{version}-Setup-x64.exe");
    let mut sig = Vec::new();
    if get(&format!("{asset}.sig"), 512, &mut |data| {
        sig.extend_from_slice(data);
        true
    })? != 200
    {
        return None;
    }
    let signed = Signed::parse(&sig, PIN, installed, root.join(PREVIEWS).is_file())?;
    if signed.version != version {
        return None;
    }
    let partial = root.join("download.part");
    let _ = fs::remove_file(&partial);
    let mut file = File::create_new(&partial).ok()?;
    let mut hash = Sha256::new();
    let mut received = 0u64;
    let status = get(&asset, signed.size, &mut |chunk| {
        if received % (1024 * 1024) < chunk.len() as u64 && !enabled() {
            return false;
        }
        hash.update(chunk);
        received += chunk.len() as u64;
        file.write_all(chunk).is_ok()
    });
    let valid = status == Some(200)
        && received == signed.size
        && <[u8; 32]>::from(hash.finalize()) == signed.digest
        && file.sync_all().is_ok();
    drop(file);
    if !valid || !enabled() {
        let _ = fs::remove_file(&partial);
        return None;
    }
    fs::rename(partial, root.join(SETUP)).ok()?;
    let temp = root.join("signature.part");
    let _ = fs::remove_file(&temp);
    File::create_new(&temp).ok()?.write_all(&sig).ok()?;
    fs::rename(temp, root.join(SIGNATURE)).ok()?;
    Some(Status::Ready(version.into()))
}

pub(crate) fn apply_on_exit() {
    let Some(dir) = installed_dir() else {
        return;
    };
    let Some(root) = cache() else {
        return;
    };
    let Some(_guard) = lock(&root) else {
        return;
    };
    let Some(signed) = load(&root) else {
        return;
    };
    let setup = root.join(SETUP);
    let Some(_file) = signed.verified(&setup) else {
        let _ = fs::remove_file(root.join(SIGNATURE));
        let _ = fs::remove_file(setup);
        return;
    };
    if signed.version.contains('-') && !prereleases() {
        return;
    }
    // SetupWeave validates ownership and checks other open windows before
    // changing any managed files. Failed attempts can retry on the next exit.
    let _ = Command::new(setup)
        .current_dir(&dir)
        .args(["upgrade", "--silent", "--wait-for-close", "--dir"])
        .arg(&dir)
        .spawn();
}

#[cfg(test)]
mod tests {
    use super::*;
    use p256::ecdsa::{SigningKey, signature::Signer};

    #[test]
    fn signed_metadata_binds_version_platform_size_and_content() {
        let fixture = SigningKey::from_slice(&[31; 32]).unwrap();
        let key = fixture.verifying_key().to_encoded_point(false);
        let encode = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let public = encode(key.as_bytes());
        let payload = b"installer test payload";
        let digest = encode(&Sha256::digest(payload));
        let sign = |version: &str, size: u64| {
            let msg = format!("UltraPXL-Windows-x64-v1 {version} {size} {digest}");
            let sig: Signature = fixture.sign(msg.as_bytes());
            format!("{msg} {}", encode(&sig.to_bytes()))
        };
        let check = |line: &str| Signed::parse(line.as_bytes(), &public, "0.1.9", false);
        let good = sign("0.1.10", payload.len() as u64);
        let signed = check(&good).unwrap();
        assert_eq!(signed.digest, <[u8; 32]>::from(Sha256::digest(payload)));
        assert!(Signed::parse(good.as_bytes(), PIN, "0.1.9", false).is_none());
        for version in ["0.2.0-beta.2", "0.2.0-rc.1"] {
            let record = sign(version, 1);
            assert!(check(&record).is_none());
            assert!(Signed::parse(record.as_bytes(), &public, "0.1.9", true).is_some());
            assert!(Signed::parse(record.as_bytes(), &public, "0.2.0", true).is_none());
        }
        for bad in [
            good.replace("x64", "arm"),
            good.replace("0.1.10", "0.2.0"),
            sign("0.1.9", 1),
            sign("0.1.8", 1),
            sign("0.2.0-rc.1", 1),
            sign("0.2.0+build", 1),
            sign("0.2.0", 0),
            sign("0.2.0", LIMIT + 1),
        ] {
            assert!(check(&bad).is_none());
        }
        let path = std::env::temp_dir().join(format!("ultrapxl-verify-{}.tmp", std::process::id()));
        File::create_new(&path).unwrap().write_all(payload).unwrap();
        let guard = signed.verified(&path).unwrap();
        assert!(File::create(&path).is_err());
        drop(guard);
        fs::write(&path, vec![0; payload.len()]).unwrap();
        assert!(signed.verified(&path).is_none());
        fs::remove_file(path).unwrap();
    }

    #[test]
    #[ignore = "requires a locally signed Windows installer and its .sig sidecar"]
    fn release_signer_matches_updater() {
        let setup = PathBuf::from(std::env::var_os("ULTRAPXL_TEST_SETUP").unwrap());
        let signature = fs::read(setup.with_extension("exe.sig")).unwrap();
        let signed = Signed::parse(&signature, PIN, "0.0.0", true).unwrap();
        assert_eq!(signed.version, env!("CARGO_PKG_VERSION"));
        assert!(signed.verified(&setup).is_some());
        assert!(Signed::parse(&signature, PIN, env!("CARGO_PKG_VERSION"), true).is_none());
        // Exercise the same streaming path as a GitHub download without
        // publishing a release or running an installer on the test machine.
        use std::io::Read;
        let root = std::env::temp_dir().join(format!("ultrapxl-signed-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let stage_test = |truncate: bool| {
            stage_from(
                &root,
                &signed.version,
                "0.0.0",
                true,
                |path, limit, consume| {
                    if path.ends_with(".sig") {
                        assert!(path.ends_with(&format!(
                            "/{}.sig",
                            setup.file_name().unwrap().to_string_lossy()
                        )));
                        assert!(consume(&signature));
                    } else {
                        assert_eq!(limit, signed.size);
                        let mut src = File::open(&setup).unwrap();
                        let mut buf = vec![0; 65536];
                        loop {
                            let n = src.read(&mut buf).unwrap();
                            if n == 0 {
                                break;
                            }
                            assert!(consume(&buf[..n]));
                            if truncate {
                                break;
                            }
                        }
                    }
                    Some(200)
                },
            )
        };
        if signed.version.contains('-') {
            assert!(stage_test(false).is_none());
            fs::write(root.join(PREVIEWS), b"enabled").unwrap();
        }
        assert!(stage_test(true).is_none());
        assert!(!root.join(SETUP).exists() && !root.join("download.part").exists());
        assert_eq!(
            stage_test(false),
            Some(Status::Ready(signed.version.clone()))
        );
        assert!(signed.verified(&root.join(SETUP)).is_some());
        if signed.version.contains('-') {
            fs::remove_file(root.join(PREVIEWS)).unwrap();
            assert!(stage_test(false).is_none());
        }
        fs::write(root.join("manual"), b"manual").unwrap();
        assert!(stage_test(false).is_none());
        for name in ["manual", SIGNATURE, SETUP, "download.lock"] {
            fs::remove_file(root.join(name)).unwrap();
        }
        fs::remove_dir(root).unwrap();
    }
}
