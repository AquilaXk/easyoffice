//! Offline stand-in for the `ureq` crate (PD-403).
//!
//! rhwp 0.9 links `ureq` (with `rustls` and `ring`) unconditionally for the native build, only to download
//! web fonts when its SVG-to-PDF path meets a font that is not on disk (`src/renderer/native_webfonts.rs`).
//! EasyOffice works offline and never asks rhwp for that download, so this crate replaces `ureq` through
//! `[patch.crates-io]`: it has exactly the calls rhwp makes, and every request fails with an error. No HTTP
//! client and no TLS library are compiled into the shell or the Quick Look extension.

use std::fmt;
use std::time::Duration;

/// The only error: this build has no network access.
#[derive(Debug)]
pub struct Error;

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("network access is disabled in this build")
    }
}

impl std::error::Error for Error {}

/// Settings of an [`Agent`]; none has an effect.
pub struct ConfigBuilder;

impl ConfigBuilder {
    pub fn timeout_global(self, _timeout: Option<Duration>) -> Self {
        self
    }

    pub fn max_redirects(self, _count: u32) -> Self {
        self
    }

    pub fn build(self) -> Config {
        Config
    }
}

pub struct Config;

pub struct Agent;

impl Agent {
    pub fn config_builder() -> ConfigBuilder {
        ConfigBuilder
    }

    pub fn get<S: AsRef<str>>(&self, _url: S) -> RequestBuilder {
        RequestBuilder
    }
}

impl From<Config> for Agent {
    fn from(_config: Config) -> Self {
        Agent
    }
}

pub struct RequestBuilder;

impl RequestBuilder {
    /// Always fails: there is no network.
    pub fn call(self) -> Result<Response, Error> {
        Err(Error)
    }
}

pub struct Response {
    body: Body,
}

impl Response {
    pub fn body_mut(&mut self) -> &mut Body {
        &mut self.body
    }
}

pub struct Body;

impl Body {
    pub fn with_config(&mut self) -> BodyReader {
        BodyReader
    }
}

pub struct BodyReader;

impl BodyReader {
    pub fn limit(self, _bytes: u64) -> Self {
        self
    }

    pub fn read_to_vec(self) -> Result<Vec<u8>, Error> {
        Err(Error)
    }
}
