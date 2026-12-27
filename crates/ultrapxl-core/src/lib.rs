//! Deterministic viewer decisions. All paths and coordinates come from the host.
#![forbid(unsafe_code)]

mod cache;
mod navigation;
mod ordering;
mod viewport;

pub use cache::{CachePolicy, RawMode};
pub use navigation::Gallery;
pub use ordering::{next_after, sort_paths};
pub use viewport::Viewport;
