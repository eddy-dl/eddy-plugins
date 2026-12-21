//! Eddy's novel extractor cores, one module per site family. The app
//! depends on this crate (git) for its built-in extractors; each
//! family's WASM plugin (in its own directory here) depends on it by
//! path, so a fix lands in one place and ships both ways.

pub use madara_core as madara;
pub use lightnovelwp_core as lightnovelwp;
pub use scribblehub_core as scribblehub;
