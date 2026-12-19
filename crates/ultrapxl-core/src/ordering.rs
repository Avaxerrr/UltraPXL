use std::cmp::Ordering;
use std::path::{Path, PathBuf};

/// Sort files by name, treating runs of decimal digits as numbers. Fold ASCII
/// case and use native path bytes to break ties, including non-Unicode names.
pub fn sort_paths(paths: &mut [PathBuf]) {
    // A directory scan normally yields one common byte offset. Validate it
    // once per file instead of parsing both paths at every comparison.
    if let Some(start) = paths.first().and_then(|p| name_offset(p))
        && paths.iter().skip(1).all(|p| name_offset(p) == Some(start))
    {
        paths.sort_unstable_by(|a, b| {
            let a = a.as_os_str();
            let b = b.as_os_str();
            natural(
                &a.as_encoded_bytes()[start..],
                &b.as_encoded_bytes()[start..],
            )
            .then_with(|| a.cmp(b))
        });
    } else {
        paths.sort_unstable_by(|a, b| compare_paths(a, b));
    }
}

fn name_offset(path: &Path) -> Option<usize> {
    let bytes = path.as_os_str().as_encoded_bytes();
    let name = path.file_name()?.as_encoded_bytes();
    bytes.strip_suffix(name).map(<[u8]>::len)
}

/// Find the startup preload hint in an already sorted folder snapshot.
/// A missing or differently spelled selection is resolved by the gallery.
pub fn next_after<'a>(sorted: &'a [PathBuf], opened: &Path) -> Option<&'a Path> {
    let i = sorted.binary_search_by(|p| compare_paths(p, opened)).ok()?;
    sorted.get(i + 1).map(PathBuf::as_path)
}

pub(crate) fn compare_paths(a: &Path, b: &Path) -> Ordering {
    let name_a = a.file_name().unwrap_or(a.as_os_str());
    let name_b = b.file_name().unwrap_or(b.as_os_str());
    natural(name_a.as_encoded_bytes(), name_b.as_encoded_bytes())
        .then_with(|| a.as_os_str().cmp(b.as_os_str()))
}

fn natural(mut a: &[u8], mut b: &[u8]) -> Ordering {
    let mut padding = Ordering::Equal;
    while let (Some(&left), Some(&right)) = (a.first(), b.first()) {
        if left.is_ascii_digit() && right.is_ascii_digit() {
            let n = digit_count(a);
            let m = digit_count(b);
            // No integer parsing: numeric fields may exceed the size of u64.
            let x = significant(&a[..n]);
            let y = significant(&b[..m]);
            let cmp = x.len().cmp(&y.len()).then_with(|| x.cmp(y));
            if !cmp.is_eq() {
                return cmp;
            }
            padding = padding.then(n.cmp(&m));
            a = &a[n..];
            b = &b[m..];
        } else {
            let cmp = left.to_ascii_lowercase().cmp(&right.to_ascii_lowercase());
            if !cmp.is_eq() {
                return cmp;
            }
            a = &a[1..];
            b = &b[1..];
        }
    }
    a.len().cmp(&b.len()).then(padding)
}

fn digit_count(s: &[u8]) -> usize {
    s.iter().take_while(|byte| byte.is_ascii_digit()).count()
}

fn significant(digits: &[u8]) -> &[u8] {
    let zeros = digits.iter().take_while(|byte| **byte == b'0').count();
    &digits[zeros..]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hint_only_follows_an_exact_match() {
        let files = ["a/1.png", "a/2.png", "a/10.png"].map(PathBuf::from);
        assert_eq!(next_after(&files, &files[1]), Some(files[2].as_path()));
        assert_eq!(next_after(&files, &files[2]), None);
        assert_eq!(next_after(&files, Path::new("a/3.png")), None);
        assert_eq!(next_after(&[], &files[0]), None);
    }

    #[test]
    fn directory_sort_matches_gallery_search() {
        let mut files: Vec<_> = (0..4096)
            .map(|i| PathBuf::from(format!("山/Album/IMG_{:04}_{}.jpg", i * 103 % 971, i % 29)))
            .collect();
        files.extend(
            [
                "山/Album/img_1.jpg",
                "山/Album/IMG_001.JPG",
                "山/Album/IMG_1.jpg",
            ]
            .map(PathBuf::from),
        );
        for extra in [
            None,
            Some("山/Album/2.jpg/"),
            Some("other/path/100.jpg"),
            Some(".."),
        ] {
            if let Some(extra) = extra {
                files.push(extra.into());
            }
            files.reverse();
            let mut expected = files.clone();
            expected.sort_unstable_by(|a, b| compare_paths(a, b));
            sort_paths(&mut files);
            assert_eq!(files, expected);
        }
    }
}
