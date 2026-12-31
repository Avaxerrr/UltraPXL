//! Conversion between native fields and playback preferences. The player
//! is untouched until the complete dialog validates.
use super::*;
use crate::{
    commands::audio::PRESETS,
    prefs::{AfterVideo, CaptionStyle, Listening, Playback, VideoHdr},
    ui::adjustment::Kind,
};
const ENDINGS: [AfterVideo; 3] = [AfterVideo::Stop, AfterVideo::Next, AfterVideo::RepeatFolder];
const DELAYS: [u16; 4] = [50, 90, 160, 0];

fn field(hwnd: HWND, id: i32, value: impl ToString) {
    // SAFETY: input lengths are bounded and the edit copies the text.
    unsafe {
        SendDlgItemMessageW(hwnd, id, EM_SETLIMITTEXT, 12, 0);
        SetDlgItemTextW(hwnd, id, wide(value.to_string()).as_ptr());
    }
}
fn value(hwnd: HWND, id: i32) -> String {
    let mut buf = [0; 16];
    // SAFETY: GetDlgItemTextW bounds writes by the UTF-16 buffer length.
    let n = unsafe { GetDlgItemTextW(hwnd, id, buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..n as usize])
        .trim()
        .to_owned()
}
fn preset_list(s: &Listening) -> impl Iterator<Item = (String, [i8; 10])> + '_ {
    PRESETS
        .iter()
        .map(|&(name, bands)| (name.into(), bands))
        .chain(s.presets().flatten())
}
pub(super) fn ready(hwnd: HWND, page: i32) -> bool {
    // SAFETY: each group is created atomically and lives until dialog close.
    unsafe { !GetDlgItem(hwnd, if page == VIDEO { V_RATE } else { A_RATE }).is_null() }
}
pub(super) fn init(hwnd: HWND, s: &Settings, page: i32) {
    for (id, labels) in [
        (
            DECODER,
            &["Automatic (hardware preferred)", "Software only"][..],
        ),
        (VIDEO_HDR, &VideoHdr::ALL.map(VideoHdr::label)),
        (AFTER, &["Stop", "Play next video", "Repeat folder"]),
        (REPEAT, &["Off", "One track", "Queue"]),
        (GAIN, &["Off", "Track", "Album"]),
        (
            SCRUB,
            &[
                "Fast · 50 ms",
                "Normal · 90 ms",
                "Slow · 160 ms",
                "On release",
            ],
        ),
    ] {
        if section(id) != Some(page) {
            continue;
        }
        for label in labels {
            add(hwnd, id, label)
        }
    }
    if page == VIDEO {
        for style in CaptionStyle::ALL {
            add(hwnd, CAPTION, style.name())
        }
        video(hwnd, s.playback);
        return;
    }
    add(hwnd, FADE, "Gapless");
    for n in 1..=12 {
        add(hwnd, FADE, &format!("Crossfade · {n} s"))
    }
    for (name, _) in preset_list(&s.listening) {
        add(hwnd, EQ, &name)
    }
    add(hwnd, EQ, "Custom bands");
    equalizer::init(hwnd);
    audio(hwnd, &s.listening, s.listening);
}
pub(super) fn video(h: HWND, p: Playback) {
    field(h, V_RATE, format!("{:.2}", p.rate as f32 / 100.));
    field(h, V_SKIP, p.skip);
    field(h, V_VOLUME, p.volume);
    field(h, SIZE, p.captions.size);
    check(h, AUTOPLAY, p.autoplay);
    check(h, MILLI, p.precise);
    check(h, RESUME, p.remember);
    choose(h, DECODER, p.software as usize);
    choose(h, VIDEO_HDR, p.hdr as usize);
    choose(h, AFTER, p.after as usize);
    choose(h, CAPTION, p.captions.style as usize);
}
pub(super) fn audio(h: HWND, slots: &Listening, p: Listening) {
    field(h, A_RATE, format!("{:.2}", p.rate as f32 / 100.));
    field(h, A_SKIP, p.skip);
    field(h, A_VOLUME, p.volume);
    check(h, SPECTRUM, p.spectrum);
    check(h, REMEMBER, p.remember);
    check(h, AUDIBLE, p.audible_scrub);
    choose(h, FADE, p.fade as usize);
    choose(h, REPEAT, p.repeat as usize);
    choose(h, GAIN, p.gain as usize);
    choose(
        h,
        SCRUB,
        DELAYS.iter().position(|&ms| ms == p.scrub_ms).unwrap_or(1),
    );
    enable_preview(h);
    equalizer::set(h, p.bands);
    match_preset(h, slots);
}
pub(super) fn enable_preview(h: HWND) {
    // SAFETY: the checkbox belongs to this window.
    unsafe {
        windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow(
            GetDlgItem(h, AUDIBLE),
            (index(h, SCRUB) != 3) as i32,
        );
    }
}
pub(super) fn select_preset(h: HWND, p: &Listening) {
    if let Some((_, values)) = preset_list(p).nth(index(h, EQ)) {
        equalizer::set(h, values)
    }
}
pub(super) fn match_preset(h: HWND, p: &Listening) {
    let values = equalizer::read(h);
    let pos = preset_list(p)
        .position(|(_, v)| values == v)
        .unwrap_or_else(|| preset_list(p).count());
    choose(h, EQ, pos)
}
type Error = (i32, String);
fn number(h: HWND, id: i32, kind: Kind) -> Result<u16, Error> {
    kind.parse(&value(h, id).replace(',', ".")).ok_or_else(|| {
        (
            id,
            match kind {
                Kind::Speed => "Enter a speed from 0.25 to 4.00.",
                _ => "Enter a seek step from 1 to 999 seconds.",
            }
            .into(),
        )
    })
}
fn volume(h: HWND, id: i32, old: u8) -> Result<u8, Error> {
    // Keep an existing session boost on unrelated edits. Never save it
    // above 100%, just like the in-player volume controls.
    value(h, id)
        .parse::<u8>()
        .ok()
        .filter(|v| *v <= 100 || *v == old)
        .ok_or_else(|| {
            (
                id,
                "Enter 0 to 100%. Use the player for temporary boost.".into(),
            )
        })
}
pub(super) fn collect(h: HWND, s: &mut Settings) -> Result<(), Error> {
    s.listening.mixed = checked(h, MIXED);
    if ready(h, VIDEO) {
        let v = &mut s.playback;
        v.rate = number(h, V_RATE, Kind::Speed)?;
        v.skip = number(h, V_SKIP, Kind::Skip)?;
        v.volume = volume(h, V_VOLUME, v.volume)?;
        // Mute belongs to the player. Saving or resetting a page must not unmute it.
        v.muted |= v.volume == 0;
        v.autoplay = checked(h, AUTOPLAY);
        v.precise = checked(h, MILLI);
        v.remember = checked(h, RESUME);
        v.software = index(h, DECODER) == 1;
        v.hdr = VideoHdr::ALL
            .get(index(h, VIDEO_HDR))
            .copied()
            .unwrap_or_default();
        v.after = ENDINGS.get(index(h, AFTER)).copied().unwrap_or_default();
        v.captions.style = CaptionStyle::ALL
            .get(index(h, CAPTION))
            .copied()
            .unwrap_or_default();
        v.captions.size = value(h, SIZE)
            .parse()
            .ok()
            .filter(|x| (50..=200).contains(x))
            .ok_or_else(|| (SIZE, "Enter a subtitle size from 50 to 200%.".into()))?;
    }
    if !ready(h, AUDIO) {
        return Ok(());
    }
    let a = &mut s.listening;
    a.rate = number(h, A_RATE, Kind::Speed)?;
    a.skip = number(h, A_SKIP, Kind::Skip)?;
    a.volume = volume(h, A_VOLUME, a.volume)?;
    a.muted |= a.volume == 0;
    a.spectrum = checked(h, SPECTRUM);
    a.remember = checked(h, REMEMBER);
    a.audible_scrub = checked(h, AUDIBLE);
    a.scrub_ms = DELAYS.get(index(h, SCRUB)).copied().unwrap_or(90);
    a.fade = index(h, FADE).min(12) as u8;
    a.repeat = index(h, REPEAT).min(2) as u8;
    a.gain = index(h, GAIN).min(2) as u8;
    a.bands = equalizer::read(h);
    Ok(())
}
