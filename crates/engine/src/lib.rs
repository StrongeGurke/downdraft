//! Segmented, resumable download engine.
//!
//! The engine is UI agnostic: create an [`Engine`], subscribe to its
//! [`Event`]s and drive it through its methods.

mod adaptive;
mod archive;
mod backup;
mod batch;
mod bundle;
mod components;
mod duplicates;
mod engine;
mod error;
mod file;
mod geo;
mod history;
mod hls;
mod hosts;
mod http;
mod job;
mod limiter;
mod logos;
#[cfg(test)]
mod mangle;
mod model;
pub mod net;
mod power;
mod process;
mod providers;
mod reputation;
mod scan;
mod schedule;
mod search;
mod secret;
mod segments;
mod services;
mod storage;
mod store;
mod stream;
mod torrent;
mod trackers;
mod usenet;
mod video;

pub use backup::Preview as BackupPreview;
pub use batch::{expand, extract_urls};
pub use components::Component;
pub use duplicates::{Duplicate, Reason};
pub use engine::{Engine, NewDownload, Probe};
pub use error::{Error, Remains, Result};
pub use history::{Record, Summary, Total};
pub use hosts::HostProfile;
pub use logos::site;
pub use model::*;
pub use providers::{AccountInfo, Availability, CacheState, Feed, Provider, Remote, RemoteFile, SignIn, AUTO_ACCOUNT, PROVIDERS};
pub use search::{Release, Topic};
pub use services::{ComponentState, RouteCheck, RouteReport, StreamInfo, StreamWish};
pub use storage::{Service, SERVICES};
pub use video::{Entry, Found};

/// Random bytes from the system as lower-case hex.
pub fn random_hex(bytes: usize) -> String {
    let mut b = vec![0u8; bytes];
    getrandom::fill(&mut b).expect("the system has no random numbers");
    b.iter().map(|b| format!("{b:02x}")).collect()
}

/// Comparison whose duration does not reveal how much of a secret matches.
pub fn same_secret(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}
