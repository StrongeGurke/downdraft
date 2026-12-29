//! Segmented, resumable download engine.
//!
//! The engine is UI agnostic: create an [`Engine`], subscribe to its
//! [`Event`]s and drive it through its methods.

mod batch;
mod engine;
mod error;
mod file;
mod hls;
mod http;
mod job;
mod limiter;
mod model;
mod schedule;
mod secret;
mod segments;
mod store;

pub use batch::{expand, extract_urls};
pub use engine::{Engine, NewDownload, Probe};
pub use error::{Error, Result};
pub use model::*;
