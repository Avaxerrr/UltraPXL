//! Aggregate speculative pixel budget, excluding the displayed photo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CachePolicy {
    pub bytes: usize,
}

/// Speculative RAW development shares the existing photo workers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RawMode {
    #[default]
    Efficient,
    Balanced,
    Performance,
}

impl CachePolicy {
    pub const MAX_RAW_AHEAD: usize = 4;

    /// The ordinary budget is 1/64 of free memory. Only enlarge it for
    /// a RAW sequence with enough room for the decoder's temporary data.
    pub fn raw(self, mode: RawMode) -> Self {
        let bytes = match self.raw_depth(mode) {
            Self::MAX_RAW_AHEAD => 1 << 30,
            1 => 512 << 20,
            _ => self.bytes,
        };
        Self { bytes }
    }

    pub fn raw_depth(self, mode: RawMode) -> usize {
        match mode {
            RawMode::Performance if self.bytes >= 128 << 20 => Self::MAX_RAW_AHEAD,
            RawMode::Balanced | RawMode::Performance if self.camera_preview() => 1,
            _ => 0,
        }
    }

    pub fn raw_history(self) -> usize {
        if self.bytes >= 1 << 30 { 16 } else { 0 }
    }

    pub fn expanded_raw(self) -> bool {
        self.bytes > 224 << 20
    }

    pub fn for_memory(measurement: Option<(u64, u32)>) -> Self {
        let bytes = match measurement {
            Some((_, load)) if load >= 85 => 0,
            Some((available, load)) => {
                let cap = if load >= 75 { 64 } else { 224 };
                (available / 64).min(cap << 20) as usize
            }
            None => 32 << 20,
        };
        Self { bytes }
    }

    /// Reserve the longer prediction window for active browsing on machines
    /// with room for at least two ordinary decoded frames.
    pub fn second_neighbor(self) -> bool {
        self.bytes >= 64 << 20
    }

    /// Keep camera previews out of the reduced budget at 75% memory load.
    /// A RAW development may be using substantial temporary storage.
    pub fn camera_preview(self) -> bool {
        self.bytes > 64 << 20
    }

    /// For ordinary photos, prioritize preparing the next two over retaining
    /// a third 4K buffer. A large, costly-to-decode previous photo can use
    /// spare capacity but must still leave room for the nearest prediction.
    pub fn retain_history(self, previous: usize, total: usize) -> bool {
        total <= self.bytes && (previous > 64 << 20 || total <= 64 << 20)
    }
}

#[test]
fn raw_prediction_steps_down_before_memory_pressure() {
    let ample = CachePolicy::for_memory(Some((12 << 30, 40)));
    assert_eq!(ample.raw(RawMode::Efficient), ample);
    assert_eq!(ample.raw(RawMode::Balanced).bytes, 512 << 20);
    assert_eq!(ample.raw(RawMode::Performance).bytes, 1 << 30);
    let less = CachePolicy::for_memory(Some((6 << 30, 60)));
    assert_eq!(less.raw(RawMode::Performance).bytes, 512 << 20);
    for m in [
        None,
        Some((3 << 30, 50)),
        Some((16 << 30, 75)),
        Some((16 << 30, 85)),
    ] {
        let p = CachePolicy::for_memory(m);
        assert_eq!(p.raw(RawMode::Performance), p);
        assert_eq!(p.raw(RawMode::Balanced), p);
    }
}

#[test]
fn pressure_reduces_the_cache_before_disabling_it() {
    let ample = CachePolicy::for_memory(Some((40 << 30, 20)));
    assert_eq!(ample.bytes, 224 << 20);
    assert!(ample.bytes >= 12316 * 4218 * 4 + 1280 * 845 * 4);

    assert!(ample.second_neighbor());
    assert!(ample.camera_preview());
    assert!(!CachePolicy::for_memory(Some((8 << 30, 75))).camera_preview());
    assert!(!CachePolicy::for_memory(None).camera_preview());
    assert_eq!(
        CachePolicy::for_memory(Some((8 << 30, 60))).bytes,
        128 << 20
    );
    assert_eq!(CachePolicy::for_memory(Some((8 << 30, 75))).bytes, 64 << 20);
    let low = CachePolicy::for_memory(Some((1 << 30, 80)));
    assert_eq!(low.bytes, 16 << 20);
    assert!(!low.second_neighbor());
    assert_eq!(CachePolicy::for_memory(Some((4 << 30, 85))).bytes, 0);
    assert_eq!(CachePolicy::for_memory(None).bytes, 32 << 20);
}

#[test]
fn ordinary_browsing_does_not_keep_three_extra_4k_frames() {
    let ample = CachePolicy::for_memory(Some((40 << 30, 20)));
    let frame = 3840 * 2160 * 4;
    assert!(ample.retain_history(frame, 2 * frame));
    assert!(!ample.retain_history(frame, 3 * frame));
    assert!(ample.retain_history(198 << 20, 208 << 20));
    assert!(!ample.retain_history(198 << 20, 230 << 20));
}

#[test]
fn simulated_four_eight_and_sixteen_gib_systems_bound_predictions() {
    for gib in [4u64, 8, 16] {
        let ram = gib << 30;
        let mut prev = usize::MAX;
        for load in 0..=100u32 {
            let free = ram * u64::from(100 - load) / 100;
            let policy = CachePolicy::for_memory(Some((free, load)));
            assert!(policy.bytes <= prev);
            assert!(policy.bytes as u64 <= free / 64);
            if load >= 85 {
                assert_eq!(policy.bytes, 0);
            }
            if load >= 75 {
                assert!(policy.bytes <= 64 << 20);
            }
            if policy.bytes < 64 << 20 {
                assert!(!policy.second_neighbor());
            }
            prev = policy.bytes;
        }
    }
}
