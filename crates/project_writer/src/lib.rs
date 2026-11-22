#![forbid(unsafe_code)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::unreachable,
    clippy::arithmetic_side_effects
)]

mod assets;
mod attributes;
mod bounded;
mod filesystem;
mod names;
mod report;
mod scripts;
mod xml;

use bounded::{Budget, Buf, Map};
pub use filesystem::read_input;
pub use place_reader::Error;
use place_reader::{Limits, Tree, types::Value};
use std::path::{Path, PathBuf};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const MAX_SUPPLIED_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Debug, Default)]
pub struct Options {
    pub supplies: Vec<Supply>,
    pub skips: Vec<String>,
    pub skip_all: bool,
    pub confirm_rights: bool,
    /// The game's own place number, written into the project for scripts that compare `game.PlaceId` with it.
    pub place_id: Option<i32>,
}
#[derive(Debug)]
pub struct Supply {
    pub id: String,
    pub file: PathBuf,
}

#[derive(Debug)]
pub struct Script<'a> {
    pub file: String,
    pub source: &'a [u8],
}

pub struct Project<'a> {
    pub place_xml: Vec<u8>,
    pub assets_tsv: String,
    pub report: String,
    pub scripts: Vec<Script<'a>>,
    supplies: Vec<assets::CopyAsset<'a>>,
    confirmed: bool,
    budget: usize,
}
impl Project<'_> {
    /// Creates a new project or fills an existing empty directory.
    pub fn write(&self, output: &Path) -> Result<(), Error> {
        if !self.confirmed {
            return Err(Error("rights confirmation required"));
        }
        filesystem::write(self, output)
    }
}

struct Layout {
    order: Vec<usize>,
    refs: Vec<usize>,
    directories: Vec<String>,
    paths: Vec<String>,
}

fn layout(tree: &Tree, limits: &Limits, cx: &Budget) -> Result<Layout, Error> {
    if tree.instances.is_empty() || tree.instances.len().saturating_sub(1) > limits.max_instances {
        return Err(Error("instance limit exceeded or missing root"));
    }
    let mut out = Layout {
        order: Vec::new(),
        refs: Vec::new(),
        directories: Vec::new(),
        paths: Vec::new(),
    };
    for _ in &tree.instances {
        cx.push(&mut out.refs, 0)?;
        cx.push(&mut out.directories, String::new())?;
        cx.push(&mut out.paths, String::new())?;
    }
    let root = tree.get(0).ok_or(Error("missing root"))?;
    if root.parent.is_some() || root.referent != 0 {
        return Err(Error("invalid root"));
    }
    *out.directories.get_mut(0).ok_or(Error("invalid root"))? = cx.string("scripts")?;
    let mut pending = Vec::new();
    for &id in root.children.iter().rev() {
        cx.push(&mut pending, (id, 0, 1usize))?;
    }
    let mut used = Map::new();
    while let Some((id, parent, depth)) = pending.pop() {
        if depth > limits.max_depth || id == 0 {
            return Err(Error("invalid tree depth or cycle"));
        }
        let i = tree.get(id).ok_or(Error("invalid child reference"))?;
        let r = out
            .refs
            .get_mut(id)
            .ok_or(Error("invalid child reference"))?;
        if *r != 0 || i.parent != Some(parent) || i.referent != id {
            return Err(Error("invalid tree links"));
        }
        *r = bounded::add(out.order.len(), 1)?;
        cx.push(&mut out.order, id)?;
        if i.class.len() > limits.max_string_bytes || i.name.len() > limits.max_string_bytes {
            return Err(Error("string size limit exceeded"));
        }
        let dir = names::unique(
            out.directories.get(parent).ok_or(Error("invalid parent"))?,
            &i.name,
            "",
            &mut used,
            cx,
        )?;
        *out.directories.get_mut(id).ok_or(Error("invalid child"))? = dir;
        let mut p = Buf::new(cx);
        p.text(out.paths.get(parent).ok_or(Error("invalid parent"))?)?;
        p.text("/")?;
        bounded::escaped(&mut p, &i.name)?;
        *out.paths.get_mut(id).ok_or(Error("invalid child"))? = p.string()?;
        for &child in i.children.iter().rev() {
            cx.push(&mut pending, (child, id, bounded::add(depth, 1)?))?;
        }
    }
    if out.order.len().saturating_add(1) != tree.instances.len() {
        return Err(Error("unreachable tree objects"));
    }
    Ok(out)
}

pub fn prepare<'a>(
    tree: &'a Tree,
    options: &'a Options,
    limits: &Limits,
) -> Result<Project<'a>, Error> {
    let cx = Budget::new(limits.max_total_decoded_bytes);
    let layout = layout(tree, limits, &cx)?;
    let mut scripts = Vec::new();
    let mut script_map = Map::new();
    let mut used = Map::new();
    for dir in &layout.directories {
        cx.insert(&mut used, names::folded(dir, &cx)?, 1)?;
    }
    for &id in &layout.order {
        let i = tree.get(id).ok_or(Error("invalid object"))?;
        let ext = match i.class.as_str() {
            "Script" => ".server.lua",
            "LocalScript" => ".client.lua",
            "ModuleScript" => ".lua",
            _ => continue,
        };
        let Some(value) = i.properties.get("Source") else {
            continue;
        };
        let source = match value {
            Value::String(s) => s.as_bytes(),
            Value::BinaryString(b) => b.as_slice(),
            _ => return Err(Error("script Source is not text or bytes")),
        };
        if source.len() > limits.max_string_bytes {
            return Err(Error("script size limit exceeded"));
        }
        cx.charge(source.len())?;
        let parent = i.parent.ok_or(Error("missing parent"))?;
        let file = names::unique(
            layout
                .directories
                .get(parent)
                .ok_or(Error("invalid parent"))?,
            &i.name,
            ext,
            &mut used,
            &cx,
        )?;
        cx.insert(&mut script_map, id, scripts.len())?;
        cx.push(&mut scripts, Script { file, source })?;
    }
    let findings = scripts::analyze(&scripts, &cx)?;
    let (assets, supplies) =
        assets::collect(tree, &layout, &scripts, &findings, options, limits, &cx)?;
    let assets_tsv = assets::manifest(&assets, &cx)?;
    let report = report::render(tree, &layout, &scripts, &findings, &assets, options, &cx)?;
    let place_xml = xml::serialize(
        tree,
        &layout,
        &scripts,
        &script_map,
        options.place_id,
        limits,
        &cx,
    )?;
    Ok(Project {
        place_xml,
        assets_tsv,
        report,
        scripts,
        supplies,
        confirmed: options.confirm_rights,
        budget: limits.max_total_decoded_bytes,
    })
}
