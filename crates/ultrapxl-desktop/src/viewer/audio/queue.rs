use super::*;
/// Stable indices distinguish duplicate entries in a playlist. The played
/// prefix of the current permutation doubles as Back/Forward history.
#[derive(Default)]
pub struct Queue {
    entries: Arc<Vec<Track>>,
    before_shuffle: Option<Vec<usize>>,
    query: String,
    select_all: bool,
    high_surrogate: Option<u16>,
    labels: Vec<String>,
    filtered: Vec<usize>,
    save: Option<mpsc::Receiver<&'static str>>,
    order: Vec<usize>,
    pub index: usize,
    pub shuffled: bool,
}
impl Queue {
    pub fn new(entries: Vec<Track>, index: usize) -> Self {
        Self {
            order: (0..entries.len()).collect(),
            entries: Arc::new(entries),
            index,
            ..Self::default()
        }
    }
    // The first track can already be playing when a long folder scan
    // finishes. Retain search input, any active save and tags it supplied.
    pub fn scanned(&mut self, mut entries: Vec<Track>, index: usize) {
        if let Some(previous) = self.current()
            && let Some(t) = entries.get_mut(index)
            && t.path == previous.path
        {
            t.title.clone_from(&previous.title);
            t.artist.clone_from(&previous.artist);
        }
        self.entries = Arc::new(entries);
        self.order = (0..self.entries.len()).collect();
        self.index = index;
        self.labels.clear();
        self.filter();
    }
    pub fn len(&self) -> usize {
        self.order.len()
    }
    pub fn get(&self, i: usize) -> Option<&Track> {
        self.entries.get(*self.order.get(i)?)
    }
    pub fn current(&self) -> Option<&Track> {
        self.get(self.index)
    }
    fn label(t: &Track) -> String {
        let file = t.path.file_name().unwrap_or_default().to_string_lossy();
        format!("{file} {} {}", t.title, t.artist).to_lowercase()
    }
    // Use tags that have already arrived from playback. Opening the
    // queue never scans the contents of unplayed files.
    pub fn remember_tags(&mut self, title: &str, artist: &str) {
        let Some(&id) = self.order.get(self.index) else {
            return;
        };
        let t = &self.entries[id];
        if (!t.title.is_empty() || title.is_empty()) && (!t.artist.is_empty() || artist.is_empty())
        {
            return;
        }
        let t = &mut Arc::make_mut(&mut self.entries)[id];
        if t.title.is_empty() {
            t.title = title.to_owned();
        }
        if t.artist.is_empty() {
            t.artist = artist.to_owned();
        }
        if let Some(label) = self.labels.get_mut(id) {
            *label = Self::label(t);
            self.filter();
        }
    }
    pub fn saving(&self) -> bool {
        self.save.is_some()
    }
    pub fn save(&mut self, window: usize, path: PathBuf) {
        if self.save.is_none() {
            self.save = Some(audio::list::save(
                window,
                path,
                self.entries.clone(),
                self.order.clone(),
            ));
        }
    }

    pub fn poll_save(&mut self) -> Option<&'static str> {
        let status = match self.save.as_ref()?.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => "Playlist could not be saved",
        };
        self.save = None;
        Some(status)
    }

    pub fn query(&self) -> &str {
        &self.query
    }
    pub fn select_query(&mut self, selected: bool) {
        self.select_all = selected && !self.query.is_empty();
        self.high_surrogate = None;
    }
    pub fn query_selected(&self) -> bool {
        self.select_all
    }
    pub fn type_unit(&mut self, unit: u16) {
        if (0xd800..=0xdbff).contains(&unit) {
            self.high_surrogate = Some(unit);
        } else if let Some(ch) =
            char::decode_utf16(self.high_surrogate.take().into_iter().chain([unit]))
                .next()
                .and_then(|v| v.ok())
                .filter(|ch| !ch.is_control())
        {
            let mut buf = [0; 4];
            self.type_text(ch.encode_utf8(&mut buf));
        }
    }
    pub fn type_text(&mut self, text: &str) {
        let mut q = if self.select_all {
            String::new()
        } else {
            self.query.clone()
        };
        q.extend(
            text.chars()
                .filter(|c| !c.is_control())
                .take(128usize.saturating_sub(q.chars().count())),
        );
        self.search(q);
    }
    pub fn backspace(&mut self, all: bool) {
        let mut q = self.query.clone();
        if all || self.select_all {
            q.clear();
        } else {
            q.pop();
        }
        self.search(q);
    }
    pub fn search(&mut self, text: String) {
        self.select_query(false);
        self.query = text;
        self.filter();
    }
    fn filter(&mut self) {
        self.filtered.clear();
        if self.query.is_empty() {
            self.labels = Vec::new();
            self.filtered = Vec::new();
            return;
        }
        // Build these lazily and reuse across keystrokes and reorders.
        for t in &self.entries[self.labels.len()..] {
            self.labels.push(Self::label(t));
        }
        let folded = self.query.to_lowercase();
        let terms: Vec<_> = folded.split_whitespace().collect();
        self.filtered
            .extend(self.order.iter().enumerate().filter_map(|(row, &i)| {
                terms
                    .iter()
                    .all(|&term| self.labels[i].contains(term))
                    .then_some(row)
            }));
    }
    pub fn visible_count(&self) -> usize {
        if self.query.is_empty() {
            self.len()
        } else {
            self.filtered.len()
        }
    }
    pub fn visible_at(&self, row: usize) -> Option<usize> {
        if self.query.is_empty() {
            (row < self.len()).then_some(row)
        } else {
            self.filtered.get(row).copied()
        }
    }
    pub fn visible_current(&self) -> usize {
        if self.query.is_empty() {
            self.index
        } else {
            self.filtered.binary_search(&self.index).unwrap_or(0)
        }
    }
    pub fn shuffle(&mut self) {
        if self.len() < 2 && !self.shuffled {
            return;
        }
        let current = self.order[self.index];
        self.shuffled = !self.shuffled;
        if self.shuffled {
            self.before_shuffle = Some(self.order.clone());
            self.order.swap(self.index, 0);
            let mut seed = windows::core::GUID::new().map_or(12345, |v| v.to_u128() as u64);
            for last in (2..self.len()).rev() {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                self.order.swap(last, 1 + (seed as usize % last));
            }
            self.index = 0;
        } else {
            self.order = self.before_shuffle.take().unwrap();
            self.index = self.order.iter().position(|&i| i == current).unwrap();
        }
        self.filter();
    }
    pub fn add(&mut self, track: Track, next: bool) {
        self.order.insert(
            if next && self.len() > 0 {
                self.index + 1
            } else {
                self.len()
            },
            self.entries.len(),
        );
        if let Some(original) = &mut self.before_shuffle {
            original.push(self.entries.len());
        }
        Arc::make_mut(&mut self.entries).push(track);
        self.filter();
    }
    pub fn edit(&mut self, i: usize, delta: isize) {
        if i >= self.len() {
            return;
        }
        let current = self.order[self.index];
        if delta == 0 {
            if i == self.index {
                return;
            }
            let removed = self.order.remove(i);
            if let Some(original) = &mut self.before_shuffle {
                original.retain(|&id| id != removed);
            }
            if let Some(label) = self.labels.get_mut(removed) {
                *label = String::new();
            }
            Arc::make_mut(&mut self.entries)[removed] = Track::default();
        } else {
            let to = if delta == isize::MAX {
                self.index + usize::from(i > self.index)
            } else {
                i.saturating_add_signed(delta).min(self.len() - 1)
            };
            let item = self.order.remove(i);
            self.order.insert(to, item);
        }
        self.index = self.order.iter().position(|v| *v == current).unwrap();
        self.filter();
    }
    pub fn upcoming(&self, repeat: u8) -> Option<usize> {
        if repeat == 1 {
            return Some(self.index);
        }
        let end = if repeat == 2 {
            self.len() + self.index + 1
        } else {
            self.len()
        };
        (self.index + 1..end)
            .map(|i| i % self.len())
            .find(|&i| self.get(i).is_some_and(|t| audio::song(&t.path)))
    }
}
#[test]
fn shuffled_history_edits_and_repeat_preserve_selection() {
    let mut q = Queue::new(
        ["1.mp3", "2.mp3", "image.jpg", "1.mp3"]
            .map(|p| Track::file(p.into()))
            .into(),
        1,
    );
    assert_eq!(q.upcoming(0), Some(3));
    assert_eq!(q.upcoming(1), Some(1));
    q.shuffle();
    assert_eq!(q.index, 0);
    assert_eq!(q.current().unwrap().label(), "2");
    q.shuffle();
    assert_eq!(q.index, 1);
    q.edit(0, 0);
    assert_eq!(q.index, 0);
    q.edit(2, isize::MAX);
    assert_eq!(q.upcoming(0), Some(1));
    q.index = 2;
    assert_eq!(q.upcoming(2), Some(0));
}

#[test]
fn filtering_preserves_true_positions_and_playback_history() {
    let mut q = Queue::new(
        ["03.wav", "01.mp3", "02.wav", "03.wav"]
            .map(|p| Track::file(p.into()))
            .into(),
        1,
    );
    q.search("WAV".into());
    assert_eq!(q.visible_count(), 3);
    assert_eq!(q.visible_at(1), Some(2));
    q.edit(3, -3);
    assert_eq!(q.current().unwrap().label(), "01");
    assert_eq!(q.visible_at(2), Some(3));
    q.edit(1, 0);
    q.shuffle();
    assert_eq!(q.current().unwrap().label(), "01");
    q.shuffle();
    assert_eq!(q.visible_at(1), Some(2));
    q.search("absent".into());
    assert_eq!(q.visible_count(), 0);
    q.remember_tags("Song", "Absent");
    assert_eq!(q.visible_count(), 1);
    assert_eq!(q.visible_at(0), Some(q.index));
    q.search(String::new());
    assert_eq!(q.visible_count(), 3);
    assert!(q.labels.is_empty());
}

#[test]
fn large_queue_filters_by_filename_title_and_artist_without_scanning_disk() {
    let mut q = Queue::new(
        (0..50_000)
            .map(|i| Track {
                artist: if i == 35_234 {
                    "Björk".into()
                } else {
                    String::new()
                },
                title: if i == 35_234 {
                    "Rain".into()
                } else {
                    String::new()
                },
                ..Track::file(format!("album/{i}.flac").into())
            })
            .collect(),
        35_234,
    );
    let now = Instant::now();
    q.search("bj\u{f6}rk rain 5234".into());
    assert_eq!(q.visible_count(), 1);
    assert_eq!(q.visible_at(0), Some(35_234));
    let first = now.elapsed();
    let now = Instant::now();
    q.search(".flac".into());
    assert_eq!(q.visible_count(), 50_000);
    let again = now.elapsed();
    q.edit(35_234, -35_234);
    q.shuffle();
    q.shuffle();
    assert_eq!(q.index, 0);
    eprintln!("50,000 tracks, first search {first:?}, subsequent search {again:?}");
}

#[test]
fn queue_input_preserves_unicode_and_bounds_paste() {
    let mut q = Queue::new(vec![Track::file("song-\u{1f3b5}.mp3".into())], 0);
    q.type_text("miss");
    assert_eq!(q.visible_count(), 0);
    q.select_query(true);
    for unit in "\u{1f3b5}".encode_utf16() {
        q.type_unit(unit);
    }
    assert_eq!(q.visible_count(), 1);
    q.backspace(false);
    assert_eq!(q.query(), "");
    q.type_text(&"\nabc".repeat(200));
    assert_eq!(q.query().len(), 128);
    assert!(!q.query().contains('\n'));
}

#[test]
fn scanning_retains_query_and_tags_from_early_playback() {
    let file = Track::file("now.wav".into());
    let mut q = Queue::new(vec![file.clone()], 0);
    q.remember_tags("Song", "Soloist");
    q.type_text("soloist");
    q.scanned(vec![Track::file("other.wav".into()), file], 1);
    assert_eq!(q.visible_at(0), Some(1));
    assert_eq!(q.current().unwrap().label(), "Song");
    q.backspace(true);
    assert_eq!(q.visible_count(), 2);
}
