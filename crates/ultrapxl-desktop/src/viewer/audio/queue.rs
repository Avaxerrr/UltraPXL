use super::*;
/// Stable indices distinguish duplicate entries in a playlist. The played
/// prefix of the current permutation doubles as Back/Forward history.
#[derive(Default)]
pub struct Queue {
    entries: Vec<Track>,
    order: Vec<usize>,
    pub index: usize,
    pub shuffled: bool,
}
impl Queue {
    pub fn new(entries: Vec<Track>, index: usize) -> Self {
        Self {
            order: (0..entries.len()).collect(),
            entries,
            index,
            shuffled: false,
        }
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
    pub fn shuffle(&mut self) {
        if self.len() < 2 {
            return;
        }
        let current = self.order[self.index];
        self.shuffled = !self.shuffled;
        if self.shuffled {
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
            self.order.sort_unstable();
            self.index = self.order.partition_point(|i| *i < current);
        }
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
        self.entries.push(track);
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
            self.order.remove(i);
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
