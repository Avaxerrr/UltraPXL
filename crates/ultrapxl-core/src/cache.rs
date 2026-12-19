//! One predictive frame, separate from the current full-resolution photo.
#[derive(Clone, Copy, Debug)]
pub struct CachePolicy {
    pub bytes: usize,
}

impl CachePolicy {
    pub fn for_memory(measurement: Option<(u64, u32)>) -> Self {
        let bytes = match measurement {
            Some((_, load_percent)) if load_percent >= 85 => 0,
            Some((available, _)) => (available / 64).min(64 << 20) as usize,
            None => 32 << 20,
        };
        Self { bytes }
    }
}

#[test]
fn pressure_reduces_the_cache_before_disabling_it() {
    assert_eq!(
        CachePolicy::for_memory(Some((40 << 30, 20))).bytes,
        64 << 20
    );
    assert_eq!(CachePolicy::for_memory(Some((1 << 30, 80))).bytes, 16 << 20);
    assert_eq!(CachePolicy::for_memory(Some((4 << 30, 85))).bytes, 0);
}
