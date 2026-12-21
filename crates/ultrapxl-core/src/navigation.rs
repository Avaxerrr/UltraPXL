use crate::ordering::compare_paths;
use std::path::{Path, PathBuf};

/// The selected path is always in the list, even before folder discovery.
/// An empty gallery has index 0 internally and exposes no selection.
#[derive(Debug, Default)]
pub struct Gallery {
    files: Vec<PathBuf>,
    selected: usize,
    generation: u64,
    pending: Option<Pending>,
}

// Store intent in constant space, even when a key repeats during a slow scan.
#[derive(Debug, Default)]
struct Pending {
    anchor: Anchor,
    offset: isize,
}

#[derive(Debug, Default)]
enum Anchor {
    #[default]
    Opened,
    First,
    Last,
}

impl Gallery {
    /// Explicitly opening the same path again also invalidates previous work.
    pub fn open(&mut self, path: PathBuf) {
        self.files = vec![path];
        self.selected = 0;
        self.pending = Some(Pending::default());
        self.generation += 1;
    }

    /// Install a snapshot made with [`crate::sort_paths`]. The host checks
    /// the scan session before dispatch. On an error, supply an empty list.
    pub fn set_files(&mut self, mut sorted: Vec<PathBuf>) {
        let Some(current) = self.current() else {
            return;
        };
        let opened = match sorted.binary_search_by(|path| compare_paths(path, current)) {
            Ok(i) => i,
            Err(i) => {
                // Explorer/CLI spelling can differ from the directory's casing.
                // Look at the adjacent equivalent names before adding a path
                // that was missing from a partial or unsupported-file listing.
                let equivalent = [i.checked_sub(1), Some(i)]
                    .into_iter()
                    .flatten()
                    .find(|&j| {
                        sorted.get(j).is_some_and(|p| {
                            p.as_os_str().eq_ignore_ascii_case(current.as_os_str())
                        })
                    });
                if let Some(j) = equivalent {
                    sorted[j] = current.to_owned();
                    j
                } else {
                    sorted.insert(i, current.to_owned());
                    i
                }
            }
        };
        self.install(sorted, opened);
    }

    /// A non-name sort has no natural-order insertion point. Match the opened path
    /// exactly first, then permit a casing difference like Explorer does.
    pub fn set_custom_order(&mut self, mut sorted: Vec<PathBuf>) {
        let Some(current) = self.current() else {
            return;
        };
        let opened = sorted
            .iter()
            .position(|p| p == current)
            .or_else(|| {
                sorted
                    .iter()
                    .position(|p| p.as_os_str().eq_ignore_ascii_case(current.as_os_str()))
            })
            .unwrap_or_else(|| {
                sorted.push(current.to_owned());
                sorted.len() - 1
            });
        sorted[opened] = current.to_owned();
        self.install(sorted, opened);
    }

    fn install(&mut self, sorted: Vec<PathBuf>, opened: usize) {
        self.files = sorted;
        self.selected = opened;
        if let Some(pending) = self.pending.take() {
            let base = match pending.anchor {
                Anchor::Opened => opened,
                Anchor::First => 0,
                Anchor::Last => self.len() - 1,
            };
            self.select(base.saturating_add_signed(pending.offset));
        }
    }

    pub fn current(&self) -> Option<&Path> {
        self.files.get(self.selected).map(PathBuf::as_path)
    }

    pub fn index(&self) -> Option<usize> {
        (!self.is_empty()).then_some(self.selected)
    }

    pub fn len(&self) -> usize {
        self.files.len()
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    pub fn is_scanning(&self) -> bool {
        self.pending.is_some()
    }

    /// Tag a decode with this value and check it before presenting. A → B → A
    /// yields three distinct generations even though the final path matches.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// A new revision or page of the same file needs a fresh decode and
    /// texture key. Keep the selected path, sort order and pending scan.
    pub fn reload_current(&mut self) {
        if !self.is_empty() {
            self.generation += 1;
        }
    }

    /// Unlike navigation, preloading never clamps to an already visible image.
    pub fn neighbor(&self, delta: isize) -> Option<&Path> {
        let index = self.selected.checked_add_signed(delta)?;
        self.files.get(index).map(PathBuf::as_path)
    }

    pub fn navigate(&mut self, delta: isize) {
        if let Some(pending) = &mut self.pending {
            let offset = pending.offset.saturating_add(delta);
            pending.offset = match pending.anchor {
                Anchor::First => offset.max(0),
                Anchor::Last => offset.min(0),
                Anchor::Opened => offset,
            };
        } else {
            self.select(self.selected.saturating_add_signed(delta));
        }
    }

    pub fn home(&mut self) {
        if let Some(pending) = &mut self.pending {
            pending.anchor = Anchor::First;
            pending.offset = 0;
        } else {
            self.select(0);
        }
    }

    pub fn end(&mut self) {
        if let Some(pending) = &mut self.pending {
            pending.anchor = Anchor::Last;
            pending.offset = 0;
        } else {
            self.select(self.len().saturating_sub(1));
        }
    }

    fn select(&mut self, index: usize) {
        let selected = index.min(self.len().saturating_sub(1));
        if self.selected != selected {
            self.selected = selected;
            self.generation += 1;
        }
    }

    /// Replace a complete snapshot after discovery. Follow the same name or
    /// a host-verified rename. When removed, prefer the old next neighbor.
    pub fn refresh(&mut self, files: Vec<PathBuf>, renamed: Option<&Path>) {
        if self.is_scanning() {
            return;
        }
        let Some(current) = self.current() else {
            return;
        };
        let find = |path: &Path| files.iter().position(|p| p == path);
        let chosen = renamed
            .and_then(find)
            .or_else(|| find(current))
            .or_else(|| {
                files
                    .iter()
                    .position(|p| p.as_os_str().eq_ignore_ascii_case(current.as_os_str()))
            })
            .or_else(|| self.neighbor(1).and_then(find))
            .or_else(|| self.neighbor(-1).and_then(find))
            .unwrap_or_else(|| self.selected.min(files.len().saturating_sub(1)));
        if files.get(chosen).map(PathBuf::as_path) != Some(current) {
            self.generation += 1;
        }
        self.files = files;
        self.selected = chosen;
    }

    /// Apply only after successful recycling and an identity check in the host.
    pub fn remove_current(&mut self) {
        if self.is_empty() {
            return;
        }
        self.pending = None;
        self.files.remove(self.selected);
        self.selected = self.selected.min(self.len().saturating_sub(1));
        self.generation += 1;
    }
}
