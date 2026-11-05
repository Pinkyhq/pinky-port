use crate::{
    Error, MAX_SUPPLIED_BYTES, Project,
    bounded::{Budget, Buf},
};
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
};

// Portable rules, the same on every desktop system: an input or supplied file must itself be a regular file, not a
// link; the output folder is new or an empty folder that is not a link; every folder inside it is created by this tool
// and every file is created new, so nothing already there can redirect a write.
mod platform {
    use super::*;
    use std::{
        fs::{self, OpenOptions},
        io::ErrorKind,
        path::{Component, PathBuf},
    };

    pub(super) fn open_read(path: &Path, _: &Budget) -> Result<File, Error> {
        let named = fs::symlink_metadata(path).map_err(|_| Error("cannot inspect input file"))?;
        if !named.file_type().is_file() {
            return Err(Error("input must be a regular file, not a link or folder"));
        }
        let file = File::open(path).map_err(|_| Error("cannot open input file"))?;
        let opened = file
            .metadata()
            .map_err(|_| Error("cannot inspect input file"))?;
        if !opened.is_file() || opened.len() != named.len() {
            return Err(Error("input changed while it was opened"));
        }
        Ok(file)
    }

    pub(super) fn output(path: &Path, _: &Budget) -> Result<PathBuf, Error> {
        match fs::symlink_metadata(path) {
            Ok(m) if m.file_type().is_dir() => {
                let mut entries =
                    fs::read_dir(path).map_err(|_| Error("cannot inspect output folder"))?;
                if entries.next().is_some() {
                    return Err(Error("output folder is not empty"));
                }
            }
            Ok(_) => return Err(Error("output must be a folder, not a link or file")),
            Err(e) if e.kind() == ErrorKind::NotFound => {
                fs::create_dir(path).map_err(|_| Error("cannot create output folder"))?;
            }
            Err(_) => return Err(Error("cannot inspect output folder")),
        }
        Ok(path.to_path_buf())
    }

    pub(super) fn create(root: &Path, relative: &str, cx: &Budget) -> Result<File, Error> {
        let path = Path::new(relative);
        if path.is_absolute()
            || path
                .components()
                .any(|c| !matches!(c, Component::Normal(_)))
        {
            return Err(Error("output path escapes project folder"));
        }
        let capacity = root
            .as_os_str()
            .len()
            .checked_add(relative.len())
            .and_then(|n| n.checked_add(8))
            .ok_or(Error("path size overflow"))?;
        cx.charge(capacity)?;
        let mut target = PathBuf::new();
        target
            .try_reserve(capacity)
            .map_err(|_| Error("allocation failed"))?;
        target.push(root);
        let mut parts = path.components().peekable();
        loop {
            let Some(Component::Normal(name)) = parts.next() else {
                return Err(Error("empty output file name"));
            };
            target.push(name);
            if parts.peek().is_none() {
                return OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&target)
                    .map_err(|_| Error("cannot create output file exclusively"));
            }
            match fs::create_dir(&target) {
                Ok(()) => {}
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                    let m = fs::symlink_metadata(&target)
                        .map_err(|_| Error("cannot inspect script folder"))?;
                    if !m.file_type().is_dir() {
                        return Err(Error("script folder is not a folder"));
                    }
                }
                Err(_) => return Err(Error("cannot create script folder")),
            }
        }
    }
}

fn length(file: &File, limit: u64) -> Result<u64, Error> {
    let len = file
        .metadata()
        .map_err(|_| Error("cannot inspect file"))?
        .len();
    if len > limit {
        return Err(Error("file size limit exceeded"));
    }
    Ok(len)
}

/// Reads only the named regular file, refusing a link in its place.
pub fn read_input(path: &Path, limits: &place_reader::Limits) -> Result<Vec<u8>, Error> {
    let cx = Budget::new(limits.max_total_decoded_bytes);
    let mut file = platform::open_read(path, &cx)?;
    length(
        &file,
        u64::try_from(limits.max_file_bytes).map_err(|_| Error("size overflow"))?,
    )?;
    let mut b = Buf::new(&cx);
    let mut chunk = [0u8; 65536];
    loop {
        let n = file
            .read(&mut chunk)
            .map_err(|_| Error("cannot read input file"))?;
        if n == 0 {
            break;
        }
        if b.data.len().saturating_add(n) > limits.max_file_bytes {
            return Err(Error("file size limit exceeded"));
        }
        b.bytes(chunk.get(..n).ok_or(Error("invalid read length"))?)?;
    }
    Ok(b.data)
}

pub(crate) fn write(project: &Project<'_>, output: &Path) -> Result<(), Error> {
    let cx = Budget::new(project.budget);
    let mut supplies = Vec::new();
    let mut bytes = project
        .place_xml
        .len()
        .checked_add(project.assets_tsv.len())
        .and_then(|n| n.checked_add(project.report.len()))
        .ok_or(Error("size overflow"))?;
    for s in &project.scripts {
        bytes = bytes
            .checked_add(s.source.len())
            .ok_or(Error("size overflow"))?;
    }
    let mut total = u64::try_from(bytes).map_err(|_| Error("size overflow"))?;
    for supply in &project.supplies {
        let file = platform::open_read(supply.path, &cx)?;
        let len = length(&file, MAX_SUPPLIED_BYTES)?;
        total = total.checked_add(len).ok_or(Error("size overflow"))?;
        cx.push(&mut supplies, (file, len))?;
    }
    if total > u64::try_from(project.budget).map_err(|_| Error("size overflow"))? {
        return Err(Error("project output size limit exceeded"));
    }
    let root = platform::output(output, &cx)?;
    for (path, bytes) in [
        ("place.xml", project.place_xml.as_slice()),
        ("assets.tsv", project.assets_tsv.as_bytes()),
        ("report.txt", project.report.as_bytes()),
    ] {
        platform::create(&root, path, &cx)?
            .write_all(bytes)
            .map_err(|_| Error("cannot write project file"))?;
    }
    for script in &project.scripts {
        platform::create(&root, &script.file, &cx)?
            .write_all(script.source)
            .map_err(|_| Error("cannot write script"))?;
    }
    let mut chunk = [0u8; 65536];
    for (supply, (mut input, len)) in project.supplies.iter().zip(supplies) {
        let mut file = platform::create(&root, &supply.target, &cx)?;
        let mut copied = 0u64;
        loop {
            let n = input
                .read(&mut chunk)
                .map_err(|_| Error("cannot read supplied file"))?;
            if n == 0 {
                break;
            }
            copied = copied
                .checked_add(u64::try_from(n).map_err(|_| Error("size overflow"))?)
                .ok_or(Error("size overflow"))?;
            if copied > len {
                return Err(Error("supplied file grew during copying"));
            }
            file.write_all(chunk.get(..n).ok_or(Error("invalid read length"))?)
                .map_err(|_| Error("cannot write supplied asset"))?;
        }
        if copied != len {
            return Err(Error("supplied file changed during copying"));
        }
    }
    Ok(())
}
