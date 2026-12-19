use std::cmp::Ordering;
use std::path::{Path, PathBuf};

/// Sort files by name, treating runs of decimal digits as numbers. Fold ASCII
/// case and use native path bytes to break ties, including non-Unicode names.
pub fn sort_paths(paths: &mut [PathBuf]) {
    paths.sort_unstable_by(|a, b| compare_paths(a, b));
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
