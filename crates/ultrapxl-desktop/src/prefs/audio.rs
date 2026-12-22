//! Audio listening preferences are independent of movies and never store paths.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Listening {
    pub volume: u8,
    pub muted: bool,
    pub rate: u16,
    pub repeat: u8,
    pub fade: u8,
    pub gain: u8,
    pub bands: [i8; 10],
    pub spectrum: bool,
    pub mixed: bool,
    pub skip: u16,
}
impl Default for Listening {
    fn default() -> Self {
        Self {
            volume: 60,
            muted: false,
            rate: 100,
            repeat: 0,
            fade: 0,
            gain: 0,
            bands: [0; 10],
            spectrum: false,
            mixed: false,
            skip: 10,
        }
    }
}
impl Listening {
    pub(super) fn parse(s: &str) -> Option<Self> {
        let mut values = s.split(',').map(str::parse::<i32>);
        let mut next = |min, max| values.next()?.ok().filter(|v| (min..=max).contains(v));
        let volume = next(0, 100)? as u8;
        let mut p = Self {
            volume,
            muted: next(0, 1)? == 1 || volume == 0,
            rate: next(25, 400)? as u16,
            repeat: next(0, 2)? as u8,
            fade: next(0, 12)? as u8,
            gain: next(0, 2)? as u8,
            spectrum: next(0, 1)? == 1,
            mixed: next(0, 1)? == 1,
            skip: next(1, 999)? as u16,
            bands: [0; 10],
        };
        for b in &mut p.bands {
            *b = next(-12, 12)? as i8
        }
        Some(p)
    }
    pub(super) fn encode(self) -> String {
        [
            self.volume.min(100) as i32,
            self.muted as i32,
            self.rate as i32,
            self.repeat as i32,
            self.fade as i32,
            self.gain as i32,
            self.spectrum as i32,
            self.mixed as i32,
            self.skip as i32,
        ]
        .into_iter()
        .chain(self.bands.map(i32::from))
        .map(|v| v.to_string())
        .collect::<Vec<_>>()
        .join(",")
    }
}
#[test]
fn listening_levels_are_bounded_and_separate() {
    let p = Listening {
        bands: [-2; 10],
        rate: 135,
        gain: 2,
        mixed: true,
        ..Default::default()
    };
    assert_eq!(Listening::parse(&p.encode()), Some(p));
    assert!(Listening::parse("200,0,100,0").is_none());
    assert_eq!(
        Listening::parse(&Listening { volume: 200, ..p }.encode())
            .unwrap()
            .volume,
        100
    );
}
