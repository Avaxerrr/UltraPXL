//! Local queue sources. Never pass a user playlist or a URI to the decoder.
use super::*;
use std::fs;
mod export;
pub use export::save;

const MAX_TRACKS: usize = 50_000;
const MAX_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub start: f64,
    pub end: Option<f64>,
}
impl Track {
    pub fn file(path: PathBuf) -> Self {
        Self {
            path,
            ..Self::default()
        }
    }
    pub fn label(&self) -> &str {
        if self.title.is_empty() {
            self.path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Untitled")
        } else {
            &self.title
        }
    }
}
pub fn text(path: &Path) -> Option<String> {
    read_text(path, 2 * 1024 * 1024)
}
fn read_text(path: &Path, limit: usize) -> Option<String> {
    let mut raw = Vec::new();
    fs::File::open(path)
        .ok()?
        .take((limit + 1) as u64)
        .read_to_end(&mut raw)
        .ok()?;
    if raw.len() > limit {
        return None;
    }
    if let Some(data) = raw.strip_prefix(&[255, 254]) {
        return Some(String::from_utf16_lossy(
            &data
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
                .collect::<Vec<_>>(),
        ));
    }
    String::from_utf8(raw)
        .ok()
        .map(|s| s.trim_start_matches('\u{feff}').to_owned())
}
// A long playlist usually references just one volume. Scope drive type
// checks to this read/write operation, never to a later open.
#[derive(Default)]
struct Drives([Option<bool>; 26]);
impl Drives {
    fn resolve(&mut self, base: &Path, line: &str) -> Option<PathBuf> {
        let name = line.trim_matches('"');
        if name.len() > 32767
            || name.contains('\0')
            || name.starts_with(['\\', '/'])
            || name.contains("://")
            || name.get(2..).is_some_and(|s| s.contains(':'))
        {
            return None;
        }
        let file = base.join(name);
        let [letter, b':', b'\\' | b'/', ..] = file.as_os_str().as_encoded_bytes() else {
            return None;
        };
        if !letter.is_ascii_alphabetic() || !song(&file) {
            return None;
        }
        let slot = &mut self.0[(letter.to_ascii_uppercase() - b'A') as usize];
        (*slot.get_or_insert_with(|| super::super::files::fixed_drive(&file))).then_some(file)
    }
}
fn seconds(s: &str) -> Option<f64> {
    s.trim()
        .parse::<f64>()
        .ok()
        .filter(|t| (0.0..31_536_000.).contains(t))
}
fn cue_time(s: &str) -> Option<f64> {
    let mut parts = s.split(':').map(|s| s.parse::<u32>().ok());
    let (m, s, f) = (parts.next()??, parts.next()??, parts.next()??);
    (s < 60 && f < 75).then_some(m as f64 * 60. + s as f64 + f as f64 / 75.)
}
fn playlist(base: &Path, input: &str, cue: bool) -> Vec<Track> {
    let mut out: Vec<Track> = Vec::new();
    let mut drives = Drives::default();
    let (mut start, mut end) = (0., None);
    let (mut file, mut title, mut performer, mut artist, mut active) =
        (None, String::new(), String::new(), String::new(), false);
    for line in input
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .take(MAX_TRACKS * 5 + 1)
    {
        if out.len() == MAX_TRACKS {
            break;
        }
        if !cue {
            if let Some((_, label)) = line
                .strip_prefix("#EXTINF:")
                .and_then(|s| s.split_once(','))
            {
                title = label.trim().chars().take(1024).collect()
            } else if let Some(name) = line.strip_prefix("#EXTART:") {
                artist = name.trim().chars().take(1024).collect()
            } else if let Some(t) = line.strip_prefix("#EXTVLCOPT:start-time=") {
                start = seconds(t).unwrap_or_default()
            } else if let Some(t) = line.strip_prefix("#EXTVLCOPT:stop-time=") {
                end = seconds(t)
            } else if !line.starts_with('#') {
                if let Some(path) = drives.resolve(base, line) {
                    out.push(Track {
                        path,
                        title: std::mem::take(&mut title),
                        artist: std::mem::take(&mut artist),
                        start,
                        end: end.filter(|&s| s > start),
                    })
                }
                title.clear();
                artist.clear();
                start = 0.;
                end = None;
            }
            continue;
        }
        let Some((key, value)) = line.split_once(char::is_whitespace) else {
            continue;
        };
        let value = value.trim();
        if value.len() > 4096 {
            continue;
        }
        match key.to_ascii_uppercase().as_str() {
            "FILE" => {
                file = value
                    .rsplit_once(char::is_whitespace)
                    .and_then(|(p, _)| drives.resolve(base, p.trim()));
                active = false
            }
            "TRACK" => {
                active = value.to_ascii_uppercase().ends_with("AUDIO");
                title.clear();
                artist.clone_from(&performer)
            }
            "TITLE" if active => title = value.trim_matches('"').into(),
            "PERFORMER" if active => artist = value.trim_matches('"').into(),
            "PERFORMER" => performer = value.trim_matches('"').into(),
            "INDEX" if active => {
                let mut fields = value.split_whitespace();
                if fields.next() != Some("01") {
                    continue;
                }
                let Some(start) = fields.next().and_then(cue_time) else {
                    continue;
                };
                let Some(path) = file.clone() else { continue };
                if let Some(last) = out.last_mut().filter(|x| x.path == path) {
                    if start <= last.start {
                        continue;
                    }
                    last.end = Some(start);
                }
                out.push(Track {
                    path,
                    start,
                    title: title.clone(),
                    artist: artist.clone(),
                    end: None,
                });
                active = false;
            }
            _ => {}
        }
    }
    out
}
pub fn scan(path: PathBuf, order: super::super::Order) -> (Vec<Track>, usize) {
    if !song(&path) {
        let cue = path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("cue"));
        return (
            read_text(&path, MAX_BYTES)
                .map(|t| playlist(path.parent().unwrap_or(Path::new("")), &t, cue))
                .unwrap_or_default(),
            0,
        );
    }
    let mut files = if order.2 {
        order.list(&path, true, |_, _| {}).unwrap_or_default()
    } else {
        let mut files = Vec::new();
        if let Some(dir) = path.parent().and_then(|p| fs::read_dir(p).ok()) {
            for e in dir.flatten() {
                if song(&e.path()) && e.file_type().is_ok_and(|t| t.is_file()) {
                    files.push(e.path())
                }
            }
        }
        ultrapxl_core::sort_paths(&mut files);
        files
    };
    let index = files
        .iter()
        .position(|p| p == &path)
        .or_else(|| {
            files
                .iter()
                .position(|p| p.as_os_str().eq_ignore_ascii_case(path.as_os_str()))
        })
        .unwrap_or_else(|| {
            files.insert(0, path);
            0
        });
    (files.into_iter().map(Track::file).collect(), index)
}
pub fn lyrics(text: &str) -> Vec<(Option<f64>, String)> {
    let mut lines = vec![];
    let mut offset = 0.;
    for line in text.lines().take(10000) {
        let mut tail = line.trim();
        let mut stamps = vec![];
        while let Some((tag, rest)) = tail.strip_prefix('[').and_then(|s| s.split_once(']')) {
            tail = rest;
            if let Some(v) = tag
                .strip_prefix("offset:")
                .and_then(|s| s.parse::<i32>().ok())
            {
                offset = v as f64 / 1000.;
            } else if let Some((m, s)) = tag.split_once(':')
                && let (Ok(m), Ok(s)) = (m.parse::<u32>(), s.parse::<f64>())
                && (0.0..60.).contains(&s)
            {
                stamps.push(m as f64 * 60. + s);
            }
        }
        if tail.is_empty() {
            continue;
        }
        let label: String = tail.trim().chars().take(512).collect();
        if stamps.is_empty() {
            lines.push((None, label))
        } else {
            for t in stamps.into_iter().take(16) {
                lines.push((Some(t), label.clone()))
            }
        }
    }
    if lines.iter().any(|(t, _)| t.is_some()) {
        lines.retain(|(t, _)| t.is_some());
        for (t, _) in &mut lines {
            *t = t.map(|v| v - offset)
        }
        lines.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    }
    lines
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_playlists_preserve_duplicates_and_cue_ranges() {
        let dir = std::env::current_dir().unwrap();
        let q = playlist(
            &dir,
            "#EXTM3U\n#EXTINF:1,First\nB.mp3\nhttps://example.org/x.mp3\nA.flac\nB.mp3\nlist.m3u\n\\\\host\\x.mp3",
            false,
        );
        assert_eq!(q.len(), 3);
        assert_eq!(q[0].label(), "First");
        assert_eq!(q[0].path, q[2].path);
        let q = playlist(
            &dir,
            "FILE \"My song.flac\" WAVE\n TRACK 01 AUDIO\n TITLE \"First\"\n INDEX 01 00:00:00\n TRACK 02 AUDIO\n INDEX 00 00:30:00\n INDEX 01 01:02:15",
            true,
        );
        assert_eq!(q.len(), 2);
        assert_eq!(q[0].end, Some(62.2));
        assert_eq!(q[1].start, 62.2);
    }
    #[test]
    fn timed_lines_are_ordered_and_offset() {
        let l = lyrics("[ar:artist]\n[00:05.1][00:03.1] Again\n[offset:100]");
        assert_eq!(l.len(), 2);
        assert_eq!(l[0], (Some(3.), "Again".into()));
        assert_eq!(lyrics("plain\nlyrics")[1].0, None);
    }
}
