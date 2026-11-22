#![forbid(unsafe_code)]

use place_reader::{Error, Limits};
use project_writer::{Options, Supply};
use std::{ffi::OsString, io::Write, path::PathBuf, process::ExitCode};

const USAGE: &str = "usage: pinky-port <place file> <output folder> [--supply ID=FILE]... [--skip ID]... [--skip-all] [--place-id NUMBER] [--confirm-rights]";
fn text(s: OsString) -> Result<String, Error> {
    s.into_string()
        .map_err(|_| Error("option must be valid UTF-8"))
}
fn push<T>(list: &mut Vec<T>, value: T) -> Result<(), Error> {
    list.try_reserve(1)
        .map_err(|_| Error("allocation failed"))?;
    list.push(value);
    Ok(())
}
fn run() -> Result<u8, Error> {
    let mut args = std::env::args_os().skip(1);
    let input = PathBuf::from(args.next().ok_or(Error(USAGE))?);
    let output = PathBuf::from(args.next().ok_or(Error(USAGE))?);
    let mut options = Options::default();
    let mut count = 0usize;
    while let Some(arg) = args.next() {
        count = count.saturating_add(1);
        if count > 100_000 {
            return Err(Error("too many options"));
        }
        match arg.to_str() {
            Some("--confirm-rights") => options.confirm_rights = true,
            Some("--skip-all") => options.skip_all = true,
            Some("--place-id") => {
                let number = text(args.next().ok_or(Error("--place-id needs a number"))?)?;
                options.place_id = Some(
                    Some(number.as_str())
                        .filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
                        .and_then(|n| n.parse::<i32>().ok())
                        .filter(|n| *n >= 1)
                        .ok_or(Error(
                            "--place-id needs a whole number from 1 to 2147483647",
                        ))?,
                );
            }
            Some("--skip") => push(
                &mut options.skips,
                text(args.next().ok_or(Error("--skip needs an ID"))?)?,
            )?,
            Some("--supply") => {
                let arg = text(args.next().ok_or(Error("--supply needs ID=FILE"))?)?;
                let (id, file) = arg
                    .split_once('=')
                    .filter(|(id, file)| !id.is_empty() && !file.is_empty())
                    .ok_or(Error("--supply needs ID=FILE"))?;
                let mut owned_id = String::new();
                owned_id
                    .try_reserve_exact(id.len())
                    .map_err(|_| Error("allocation failed"))?;
                owned_id.push_str(id);
                let mut path = PathBuf::new();
                path.try_reserve_exact(file.len())
                    .map_err(|_| Error("allocation failed"))?;
                path.push(file);
                push(
                    &mut options.supplies,
                    Supply {
                        id: owned_id,
                        file: path,
                    },
                )?;
            }
            _ => return Err(Error(USAGE)),
        }
    }
    let limits = Limits::default();
    let bytes = project_writer::read_input(&input, &limits)?;
    let tree = place_reader::read(&bytes, &limits)?;
    drop(bytes);
    let project = project_writer::prepare(&tree, &options, &limits)?;
    if !options.confirm_rights {
        std::io::stdout()
            .lock()
            .write_all(project.report.as_bytes())
            .map_err(|_| Error("cannot write report to stdout"))?;
        return Ok(2);
    }
    project.write(&output)?;
    Ok(0)
}
fn main() -> ExitCode {
    match run() {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            let _ = writeln!(std::io::stderr().lock(), "error: {error}");
            ExitCode::from(1)
        }
    }
}
