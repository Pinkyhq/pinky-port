#![forbid(unsafe_code)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::unreachable,
    clippy::arithmetic_side_effects
)]

pub mod base64;
pub mod binary;
pub mod compression;
mod input;
pub mod tree;
pub mod types;
pub mod xml;
pub mod xml_parse;

pub use tree::Tree;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(pub &'static str);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for Error {}

#[derive(Debug, Clone)]
pub struct Limits {
    pub max_file_bytes: usize,
    pub max_chunk_bytes: usize,
    /// Also caps cumulative allocation to bound expansion of repeated values.
    pub max_total_decoded_bytes: usize,
    pub max_instances: usize,
    pub max_classes: usize,
    pub max_depth: usize,
    pub max_string_bytes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_file_bytes: 268_435_456,
            max_chunk_bytes: 268_435_456,
            max_total_decoded_bytes: 1_073_741_824,
            max_instances: 2_000_000,
            max_classes: 4_096,
            max_depth: 1_000,
            max_string_bytes: 67_108_864,
        }
    }
}

/// Reads a binary or XML place/model without performing any external I/O.
pub fn read(bytes: &[u8], limits: &Limits) -> Result<Tree, Error> {
    if bytes.len() > limits.max_file_bytes {
        return Err(Error("file size limit exceeded"));
    }
    let mut cx = input::Context::new(limits);
    if bytes.starts_with(b"<roblox!") {
        binary::decode(bytes, &mut cx)
    } else {
        xml::decode(bytes, &mut cx)
    }
}
