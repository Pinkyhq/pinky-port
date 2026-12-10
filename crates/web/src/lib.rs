//! Imports place and model files in a browser using the same reader and writer as the command line.
//!
//! All integers are little-endian `u32`. A byte string is its length followed by its bytes.
//!
//! A request starts with one command byte. Command `1` (scan) is followed by the place file as a byte
//! string. Command `2` (build) is followed by the place file as a byte string, then the option count
//! and that many options. Command `3` (file kinds) has no fields.
//!
//! Each option starts with a kind byte. Kind `1` (skip) is followed by an asset ID as a UTF-8 byte
//! string. Kind `2` (supply) is followed by an asset ID and a file name, both as UTF-8 byte strings.
//! The file name must be nonempty and contain neither `/` nor `\`, and cannot be `.` or `..`.
//! The named file is never opened. Kind `3` (skip every asset not supplied) and kind `4` (confirm
//! rights) have no fields. A build requires confirmation. Requests with unknown commands or option
//! kinds, incomplete fields, invalid UTF-8, trailing bytes, more than 100,000 options, or a place
//! file exceeding the reader's file limit are refused.
//!
//! A response starts with one status byte. Status `1` is followed by the UTF-8 error text as a byte
//! string. Status `0` is followed by:
//!
//! - File kinds: the byte strings `.rbxl .rbxlx` (place files), `.rbxm .rbxmx` (model files) and
//!   `.rbxs .lua .txt` (script files, which an editor inserts as scripts without this module), in that
//!   order. Suffixes are lowercase, include their dots, and are separated by single spaces.
//! - Scan: the UTF-8 report and `assets.tsv` text, each as a byte string.
//! - Build: the UTF-8 report, UTF-8 `assets.tsv` text, and `place.xml`, each as a byte string. Next
//!   is the script count, then each script's UTF-8 `Script::file` path and source as byte strings,
//!   in `Project::scripts` order. Paths are relative to the project folder.
//!
//! A response that exceeds a `u32` length is refused. In WebAssembly, call [`port_input`] with
//! the request length, write the request at the returned address, and call [`port_run`] to get the
//! response length. Read the response at the address returned by [`port_output`]. [`port_clear`]
//! releases both buffers. [`port_file_limit`] gives the file size limit in bytes.

#![deny(unsafe_code)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::unreachable,
    clippy::arithmetic_side_effects
)]

use place_reader::{Error, Limits};
use project_writer::{Options, Supply};
use std::{cell::RefCell, path::PathBuf};

const SCAN: u8 = 1;
const BUILD: u8 = 2;
const FILE_KINDS: u8 = 3;
const STATUS_OK: u8 = 0;
const STATUS_ERROR: u8 = 1;
const MAX_OPTIONS: u32 = 100_000;
const TRUNCATED: Error = Error("truncated request");
const ALLOCATION_FAILED: Error = Error("allocation failed");
const RESPONSE_TOO_LARGE: Error = Error("response size limit exceeded");

// The reader identifies formats by content. These suffixes are for a page's file filter.
const PLACE_SUFFIXES: &[u8] = b".rbxl .rbxlx";
const MODEL_SUFFIXES: &[u8] = b".rbxm .rbxmx";
const SCRIPT_SUFFIXES: &[u8] = b".rbxs .lua .txt";

struct Request<'a>(&'a [u8]);

impl<'a> Request<'a> {
    fn take(&mut self, len: usize) -> Result<&'a [u8], Error> {
        let (bytes, remaining) = self.0.split_at_checked(len).ok_or(TRUNCATED)?;
        self.0 = remaining;
        Ok(bytes)
    }

    fn byte(&mut self) -> Result<u8, Error> {
        let (&byte, remaining) = self.0.split_first().ok_or(TRUNCATED)?;
        self.0 = remaining;
        Ok(byte)
    }

    fn number(&mut self) -> Result<u32, Error> {
        let bytes = self
            .take(size_of::<u32>())?
            .try_into()
            .map_err(|_| TRUNCATED)?;
        Ok(u32::from_le_bytes(bytes))
    }

    fn length(&mut self) -> Result<usize, Error> {
        usize::try_from(self.number()?).map_err(|_| Error("request length does not fit"))
    }

    fn text(&mut self) -> Result<&'a str, Error> {
        let len = self.length()?;
        std::str::from_utf8(self.take(len)?).map_err(|_| Error("option must be valid UTF-8"))
    }

    fn finish(self) -> Result<(), Error> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(Error("trailing bytes in request"))
        }
    }

    fn options(&mut self) -> Result<Options, Error> {
        let count = self.number()?;
        if count > MAX_OPTIONS {
            return Err(Error("too many options"));
        }
        let mut options = Options::default();
        for _ in 0..count {
            match self.byte()? {
                1 => {
                    let id = self.text()?;
                    options
                        .skips
                        .try_reserve(1)
                        .map_err(|_| ALLOCATION_FAILED)?;
                    options.skips.push(owned_id(id)?);
                }
                2 => {
                    let id = self.text()?;
                    let name = self.text()?;
                    if matches!(name, "" | "." | "..") || name.contains(['/', '\\']) {
                        return Err(Error("supplied file must be a file name"));
                    }
                    let mut file = PathBuf::new();
                    file.try_reserve_exact(name.len())
                        .map_err(|_| ALLOCATION_FAILED)?;
                    file.push(name);
                    options
                        .supplies
                        .try_reserve(1)
                        .map_err(|_| ALLOCATION_FAILED)?;
                    options.supplies.push(Supply {
                        id: owned_id(id)?,
                        file,
                    });
                }
                3 => options.skip_all = true,
                4 => options.confirm_rights = true,
                _ => return Err(Error("unknown option kind")),
            }
        }
        Ok(options)
    }
}

fn owned_id(id: &str) -> Result<String, Error> {
    let mut owned = String::new();
    owned
        .try_reserve_exact(id.len())
        .map_err(|_| ALLOCATION_FAILED)?;
    owned.push_str(id);
    Ok(owned)
}

struct Response(Vec<u8>);

impl Response {
    fn new(status: u8) -> Result<Self, Error> {
        let mut response = Self(Vec::new());
        response.append(&[status])?;
        Ok(response)
    }

    fn append(&mut self, bytes: &[u8]) -> Result<(), Error> {
        let len = self
            .0
            .len()
            .checked_add(bytes.len())
            .ok_or(RESPONSE_TOO_LARGE)?;
        u32::try_from(len).map_err(|_| RESPONSE_TOO_LARGE)?;
        self.0
            .try_reserve(bytes.len())
            .map_err(|_| ALLOCATION_FAILED)?;
        self.0.extend_from_slice(bytes);
        Ok(())
    }

    fn number(&mut self, value: usize) -> Result<(), Error> {
        let value = u32::try_from(value).map_err(|_| RESPONSE_TOO_LARGE)?;
        self.append(&value.to_le_bytes())
    }

    fn entry(&mut self, bytes: &[u8]) -> Result<(), Error> {
        self.number(bytes.len())?;
        self.append(bytes)
    }
}

fn process(request: &[u8], limits: &Limits) -> Result<Vec<u8>, Error> {
    let mut request = Request(request);
    let command = request.byte()?;
    let mut response = Response::new(STATUS_OK)?;
    match command {
        FILE_KINDS => {
            request.finish()?;
            response.entry(PLACE_SUFFIXES)?;
            response.entry(MODEL_SUFFIXES)?;
            response.entry(SCRIPT_SUFFIXES)?;
        }
        SCAN | BUILD => {
            let len = request.length()?;
            if len > limits.max_file_bytes {
                return Err(Error("file size limit exceeded"));
            }
            let bytes = request.take(len)?;
            let options = if command == BUILD {
                request.options()?
            } else {
                Options::default()
            };
            request.finish()?;
            if command == BUILD && !options.confirm_rights {
                return Err(Error("rights confirmation required"));
            }
            let tree = place_reader::read(bytes, limits)?;
            let project = project_writer::prepare(&tree, &options, limits)?;
            response.entry(project.report.as_bytes())?;
            response.entry(project.assets_tsv.as_bytes())?;
            if command == BUILD {
                response.entry(&project.place_xml)?;
                response.number(project.scripts.len())?;
                for script in project.scripts {
                    response.entry(script.file.as_bytes())?;
                    response.entry(script.source)?;
                }
            }
        }
        _ => return Err(Error("unknown command")),
    }
    Ok(response.0)
}

fn handle_with(request: &[u8], limits: &Limits) -> Vec<u8> {
    match process(request, limits) {
        Ok(response) => response,
        Err(error) => {
            let response = Response::new(STATUS_ERROR).and_then(|mut response| {
                response.entry(error.0.as_bytes())?;
                Ok(response.0)
            });
            match response {
                Ok(bytes) => bytes,
                Err(_) => b"\x01\x11\0\0\0allocation failed".to_vec(),
            }
        }
    }
}

/// Processes one request with the reader's default limits.
pub fn handle(request: &[u8]) -> Vec<u8> {
    handle_with(request, &Limits::default())
}

thread_local! {
    static INPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static OUTPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn port_input(len: u32) -> u32 {
    INPUT.with_borrow_mut(|input| {
        *input = Vec::new();
        let Ok(len) = usize::try_from(len) else {
            return 0;
        };
        if input.try_reserve_exact(len).is_err() {
            return 0;
        }
        input.resize(len, 0);
        u32::try_from(input.as_mut_ptr() as usize).unwrap_or(0)
    })
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn port_run() -> u32 {
    let input = INPUT.take();
    OUTPUT.with_borrow_mut(|output| {
        *output = Vec::new();
        *output = handle(&input);
        u32::try_from(output.len()).unwrap_or(0)
    })
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn port_output() -> u32 {
    OUTPUT.with_borrow(|output| {
        if output.is_empty() {
            return 0;
        }
        u32::try_from(output.as_ptr() as usize).unwrap_or(0)
    })
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn port_clear() {
    INPUT.set(Vec::new());
    OUTPUT.set(Vec::new());
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn port_file_limit() -> u32 {
    u32::try_from(Limits::default().max_file_bytes).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_limit_precedes_reading_the_place_bytes() -> Result<(), Error> {
        let fixture = include_bytes!("../tests/fixtures/gallery.rbxlx");
        let limits = Limits {
            max_file_bytes: fixture.len().saturating_sub(1),
            ..Limits::default()
        };
        let mut request = vec![1];
        let len = u32::try_from(fixture.len()).map_err(|_| Error("fixture is too large"))?;
        request.extend_from_slice(&len.to_le_bytes());
        let error = b"\x01\x18\0\0\0file size limit exceeded";
        assert_eq!(handle_with(&request, &limits), error);
        request.extend_from_slice(fixture);
        assert_eq!(handle_with(&request, &limits), error);
        Ok(())
    }

    fn fill_input(request: &[u8]) {
        INPUT.with_borrow_mut(|input| input.copy_from_slice(request));
    }

    #[test]
    fn exports_transfer_and_release_the_buffers() -> Result<(), Error> {
        let request = [3];
        let expected = handle(&request);
        let expected_len = u32::try_from(expected.len()).map_err(|_| RESPONSE_TOO_LARGE)?;
        assert_eq!(port_output(), 0);
        let address = port_input(1);
        INPUT.with_borrow_mut(|input| {
            assert_eq!(input, &[0]);
            assert_eq!(
                address,
                u32::try_from(input.as_mut_ptr() as usize).unwrap_or(0)
            );
        });
        fill_input(&request);
        assert_eq!(port_run(), expected_len);
        INPUT.with_borrow(|input| assert_eq!(input.capacity(), 0));
        OUTPUT.with_borrow(|output| {
            assert_eq!(output, &expected);
            assert_eq!(
                port_output(),
                u32::try_from(output.as_ptr() as usize).unwrap_or(0)
            );
        });
        port_input(2);
        INPUT.with_borrow(|input| assert_eq!(input, &[0, 0]));
        port_clear();
        INPUT.with_borrow(|input| assert_eq!(input.capacity(), 0));
        OUTPUT.with_borrow(|output| assert_eq!(output.capacity(), 0));
        assert_eq!(port_output(), 0);
        assert_eq!(port_file_limit(), 268_435_456);
        Ok(())
    }
}
