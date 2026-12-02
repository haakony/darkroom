//! Indexes folders of real photos into a catalog: scanning, metadata, thumbnails and
//! the cached preview tiers. Photo folders are only ever read, never written.

mod batch;
pub mod cache;
pub mod events;
pub mod images;
pub mod indexer;
mod looks;
pub mod meta;
mod pass;
pub mod relink;
pub mod roots;
pub mod scan;
pub mod sidecar;
pub mod store;
pub mod watch;
pub mod xmpdb;
pub mod xmpq;
mod xmpwrite;

pub use events::{Event, EventSink, Phase};
pub use images::{Images, Source};
pub use indexer::{Indexer, Options};
pub use xmpq::XmpQueue;
// Decoding moved to nr-image; these keep the old paths working.
pub use nr_image::{Format, RawKind, decode, preview};

/// Long-edge sizes for the three image tiers.
pub const THUMB_EDGE: u32 = 384;
pub const PREVIEW_EDGE: u32 = 2048;
pub const FULL_EDGE: u32 = 3000;

#[cfg(test)]
mod fixtures;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_files;
#[cfg(test)]
mod tests_indexer;
#[cfg(test)]
mod tests_rig;
#[cfg(test)]
mod tests_watch;
#[cfg(test)]
mod tests_xmpq;
