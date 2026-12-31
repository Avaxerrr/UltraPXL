//! Shared media scales and video popover geometry for painting and input.
use crate::viewer::VideoStatus;

/// The same bottom-to-top scale drives both equalizers.
pub(crate) fn eq_gain(fraction: f32) -> i8 {
    (fraction.clamp(0., 1.) * 24.).round() as i8 - 12
}

pub(crate) fn eq_fraction(db: i8) -> f32 {
    f32::from(db.clamp(-12, 12) + 12) / 24.
}

pub(crate) fn frequency(hz: u32) -> String {
    if hz >= 1000 {
        format!("{}k", hz / 1000)
    } else {
        hz.to_string()
    }
}

pub(crate) fn gain_label(db: i8) -> String {
    if db > 0 {
        format!("+{db}")
    } else {
        db.to_string()
    }
}

pub(crate) fn volume_fraction(level: u16) -> f32 {
    f32::from(level.min(200)) / 200.
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Volume,
    Speed,
    Skip,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Slider,
    Preset(u16),
    Field,
    Apply,
    Reset,
    Minus,
    Plus,
}
pub type Bounds = [i32; 4];

impl Kind {
    pub fn bounds(self, w: i32, h: i32) -> Bounds {
        match self {
            Self::Volume => [10, h - 102, 232, 52],
            Self::Speed => [w - 278, h - 252, 268, 198],
            Self::Skip => [(w - 268) / 2, h - 204, 268, 150],
        }
    }
    pub fn value(self, s: &VideoStatus) -> u16 {
        match self {
            Self::Volume => s.sound.volume.into(),
            Self::Speed => s.speed,
            Self::Skip => s.skip,
        }
    }
    pub fn label(self, value: u16) -> String {
        match self {
            Self::Speed => format!("{}×", value as f32 / 100.),
            Self::Skip => format!("{value} s"),
            Self::Volume => format!("{value}%"),
        }
    }
    pub fn adjust(self, value: u16, steps: i32) -> u16 {
        let (min, max, step) = match self {
            Self::Speed => (25, 400, 5),
            Self::Skip => (1, 999, 1),
            Self::Volume => (0, 200, 5),
        };
        (value as i32 + steps * step).clamp(min, max) as u16
    }
    pub fn parse(self, text: &str) -> Option<u16> {
        match self {
            Self::Skip => text.parse().ok().filter(|s| (1..=999).contains(s)),
            Self::Speed => {
                let (whole, frac) = text.split_once(['.', ',']).unwrap_or((text, ""));
                if frac.len() > 2 || !frac.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                let n = if whole.is_empty() {
                    0
                } else {
                    whole.parse::<u16>().ok()?
                };
                let cents = format!("{frac:0<2}").parse::<u16>().ok()?;
                let value = n.checked_mul(100)?.checked_add(cents)?;
                (25..=400).contains(&value).then_some(value)
            }
            _ => None,
        }
    }
    pub fn parts(self, mut add: impl FnMut(Part, Bounds)) {
        use Part::*;
        if self == Self::Volume {
            add(Slider, [8, 6, 164, 40]);
            add(Reset, [175, 8, 50, 36]);
            return;
        }
        let speed = self == Self::Speed;
        if speed {
            add(Minus, [12, 40, 28, 28]);
            add(Slider, [44, 39, 180, 30]);
            add(Plus, [228, 40, 28, 28]);
        }
        let y = if speed { 76 } else { 40 };
        let presets: &[u16] = if speed {
            &[25, 50, 75, 100, 125, 150, 175, 200, 300, 400]
        } else {
            &[1, 3, 5, 10, 15, 30]
        };
        let columns = if speed { 5 } else { 3 };
        let stride = if speed { 50 } else { 83 };
        for (i, &v) in presets.iter().enumerate() {
            let i = i as i32;
            add(
                Preset(v),
                [
                    12 + i % columns * stride,
                    y + i / columns * 33,
                    stride - 5,
                    28,
                ],
            );
        }
        let bottom = if speed { 154 } else { 110 };
        add(Field, [12, bottom, 110, 30]);
        add(Apply, [128, bottom, 60, 30]);
        add(Reset, [194, bottom, 62, 30]);
    }
    pub fn hit(self, x: i32, y: i32) -> Option<Part> {
        let mut result = None;
        self.parts(|part, [l, t, w, h]| {
            if (l..l + w).contains(&x) && (t..t + h).contains(&y) {
                result = Some(part)
            }
        });
        result
    }
    pub fn slider(self, x: i32) -> u16 {
        match self {
            Self::Volume => {
                let v = ((x - 16) as f32 / 148.).clamp(0., 1.) * 200.;
                if (v - 100.).abs() < 4. {
                    100
                } else {
                    v.round() as u16
                }
            }
            Self::Speed => 25 + 5 * (((x - 52) as f32 / 164.).clamp(0., 1.) * 75.).round() as u16,
            _ => unreachable!(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_audio_scales_round_trip() {
        for db in -12..=12 {
            assert_eq!(eq_gain(eq_fraction(db)), db);
        }
        assert_eq!((eq_gain(-1.), eq_gain(2.)), (-12, 12));
        assert_eq!(gain_label(0), "0");
        assert_eq!(frequency(16000), "16k");
        assert_eq!(volume_fraction(100), 0.5);
        assert_eq!(volume_fraction(250), 1.);
    }
    #[test]
    fn decimal_input_and_slider_limits() {
        use Kind::*;
        for (input, expected) in [
            ("1.13", 113),
            ("1.5", 150),
            ("1,25", 125),
            (".25", 25),
            ("4", 400),
        ] {
            assert_eq!(Speed.parse(input), Some(expected));
        }
        for input in [
            "0", "4.01", "1.222", "1,2.3", "..", "1e2", "-1", "NaN", "65535",
        ] {
            assert_eq!(Speed.parse(input), None);
        }
        assert_eq!(Skip.parse("999"), Some(999));
        assert_eq!(Skip.parse("0"), None);
        assert_eq!(Volume.slider(92), 100);
        assert_eq!(Volume.slider(200), 200);
        assert_eq!(Speed.slider(52), 25);
        assert_eq!(Speed.slider(216), 400);
        for kind in [Skip, Speed, Volume] {
            let [x, y, w, h] = kind.bounds(360, 300);
            assert!(x >= 0 && y >= 40 && x + w <= 360 && y + h <= 254);
            kind.parts(|part, [l, t, width, height]| {
                assert!(l >= 0 && t >= 0 && l + width <= w && t + height <= h);
                assert_eq!(kind.hit(l + width / 2, t + height / 2), Some(part));
            });
        }
    }
}
