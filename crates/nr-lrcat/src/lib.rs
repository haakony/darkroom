//! Imports a Lightroom Classic catalog (`.lrcat`), opened read-only; Adobe develop settings
//! are not carried over. Layout of Lightroom 3-6 and Classic 7-14; 1 and 2 are refused.

pub mod folders;
pub mod importer;
pub mod labels;
pub mod lua;
pub mod open;
mod org;
pub mod paths;
mod placeholder;
pub mod read;
mod read_org;
pub mod smart;
mod stacks;
pub mod summary;
pub mod time;

#[cfg(any(test, feature = "fixture"))]
pub mod fixture;
#[cfg(any(test, feature = "fixture"))]
pub mod sample;

pub use importer::{Importer, Target};
pub use read::{LrCatalog, read};
pub use summary::Summary;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_elsewhere;
#[cfg(test)]
mod tests_folders;
#[cfg(test)]
mod tests_smart;
