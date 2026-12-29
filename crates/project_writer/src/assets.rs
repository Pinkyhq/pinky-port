use crate::{
    Error, Layout, Options, Script,
    bounded::{Budget, Buf, Map, escaped},
    scripts::Analysis,
};
use place_reader::{
    Limits, Tree,
    types::{Content, Value},
};
use std::path::Path;

pub(crate) struct Asset {
    pub id: String,
    pub kind: &'static str,
    pub file: String,
    pub places: Vec<String>,
    pub more: bool,
    pub status: &'static str,
}
pub(crate) struct CopyAsset<'a> {
    pub path: &'a Path,
    pub target: String,
}

pub(crate) fn numeric(s: &str) -> Option<&str> {
    if s.is_empty() || !s.bytes().all(|c| c.is_ascii_digit()) || s.parse::<u64>().is_err() {
        return None;
    }
    let s = s.trim_start_matches('0');
    Some(if s.is_empty() { "0" } else { s })
}
pub(crate) fn address(s: &str) -> Option<&str> {
    if let Some(id) = s.strip_prefix("rbxassetid://") {
        return numeric(id);
    }
    if s.starts_with("rbxasset://") {
        return Some(s);
    }
    if s.starts_with("http://") || s.starts_with("https://") {
        if let Some((path, query)) = s.split_once('?') {
            // An asset's thumbnail address shows the asset's own picture.
            let thumbnail = path.to_ascii_lowercase().ends_with("/thumbs/asset.ashx");
            for p in query.split('&') {
                if let Some((key, id)) = p.split_once('=')
                    && (key == "id" || thumbnail && key.eq_ignore_ascii_case("assetid"))
                    && let Some(id) = numeric(id.split('#').next().unwrap_or(""))
                {
                    return Some(id);
                }
            }
        }
        if let Some((_, id)) = s.split_once("/asset/") {
            return numeric(id.split(['?', '#', '/']).next().unwrap_or(""));
        }
    }
    None
}
fn kind(name: &str) -> &'static str {
    match name {
        "Texture" | "TextureId" | "TextureID" | "Image" | "Decal Texture" | "ShirtTemplate"
        | "PantsTemplate" | "Graphic" | "SkyboxBk" | "SkyboxDn" | "SkyboxFt" | "SkyboxLf"
        | "SkyboxRt" | "SkyboxUp" | "TopImage" | "MidImage" | "BottomImage" | "SunTextureId"
        | "MoonTextureId" | "CursorIcon" | "Icon" | "Outfit1" | "Outfit2" => "image",
        "MeshId" | "MeshID" => "mesh",
        "SoundId" => "sound",
        "AnimationId" => "animation",
        _ => "other",
    }
}
fn add(
    assets: &mut Vec<Asset>,
    map: &mut Map<String, usize>,
    id: &str,
    kind: &'static str,
    place: &str,
    cx: &Budget,
) -> Result<(), Error> {
    let mut key = Buf::new(cx);
    key.text(if kind == "script" {
        "script:"
    } else {
        "asset:"
    })?;
    key.text(id)?;
    let key = key.string()?;
    let n = if let Some(&n) = map.get(&key) {
        n
    } else {
        let n = assets.len();
        cx.insert(map, key, n)?;
        cx.push(
            assets,
            Asset {
                id: cx.string(id)?,
                kind,
                file: String::new(),
                places: Vec::new(),
                more: false,
                status: if kind == "script" {
                    "in-script"
                } else if id.starts_with("rbxasset://") {
                    "builtin"
                } else {
                    "needs-file"
                },
            },
        )?;
        n
    };
    let a = assets.get_mut(n).ok_or(Error("invalid asset index"))?;
    if a.kind != kind {
        a.kind = "other";
    }
    if !a.places.iter().any(|p| p == place) {
        if a.places.len() < 20 {
            cx.push(&mut a.places, cx.string(place)?)?;
        } else {
            a.more = true;
        }
    }
    Ok(())
}
fn scan_value(
    assets: &mut Vec<Asset>,
    map: &mut Map<String, usize>,
    name: &str,
    v: &Value,
    place: &str,
    limits: &Limits,
    cx: &Budget,
) -> Result<(), Error> {
    let mut stack = Vec::new();
    cx.push(&mut stack, (name, v, 0usize))?;
    while let Some((name, v, depth)) = stack.pop() {
        if depth > limits.max_depth {
            return Err(Error("attribute depth limit exceeded"));
        }
        let (s, content) = match v {
            Value::String(s) => (Some(s.as_str()), false),
            Value::BinaryString(s) => (std::str::from_utf8(s).ok(), false),
            Value::ContentId(s) | Value::Content(Content::Uri(s)) => (Some(s.as_str()), true),
            Value::Font(f) => {
                for s in std::iter::once(f.family.as_str()).chain(f.cached_face_id.as_deref()) {
                    if !s.is_empty() {
                        add(assets, map, address(s).unwrap_or(s), "other", place, cx)?;
                    }
                }
                (None, false)
            }
            Value::Attributes(v) => {
                for (k, v) in v {
                    cx.push(&mut stack, (k.as_str(), v, depth.saturating_add(1)))?;
                }
                (None, false)
            }
            _ => (None, false),
        };
        if let Some(s) = s {
            if s.len() > limits.max_string_bytes {
                return Err(Error("string size limit exceeded"));
            }
            if let Some(id) = address(s).or(if content && !s.is_empty() {
                Some(s)
            } else {
                None
            }) {
                add(assets, map, id, kind(name), place, cx)?;
            }
        }
    }
    Ok(())
}

pub(crate) fn extension(path: &Path) -> Result<&str, Error> {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .ok_or(Error("supplied file needs an allowed extension"))?;
    [
        "png", "jpg", "jpeg", "bmp", "tga", "mesh", "obj", "ogg", "mp3", "wav", "anim",
    ]
    .into_iter()
    .find(|allowed| ext.eq_ignore_ascii_case(allowed))
    .ok_or(Error("supplied file extension is not allowed"))
}

pub(crate) fn collect<'a>(
    tree: &Tree,
    layout: &Layout,
    scripts: &[Script<'_>],
    analysis: &Analysis<'_>,
    options: &'a Options,
    limits: &Limits,
    cx: &Budget,
) -> Result<(Vec<Asset>, Vec<CopyAsset<'a>>), Error> {
    let mut assets = Vec::new();
    let mut map = Map::new();
    let mut props = Vec::new();
    for &id in &layout.order {
        let i = tree.get(id).ok_or(Error("invalid object"))?;
        let path = layout.paths.get(id).ok_or(Error("invalid object path"))?;
        if let Some(asset) = address(&i.name) {
            add(&mut assets, &mut map, asset, "other", path, cx)?;
        }
        props.clear();
        cx.reserve(&mut props, i.properties.len())?;
        props.extend(i.properties.iter());
        props.sort_unstable_by(|a, b| a.0.cmp(b.0));
        for (name, v) in &props {
            if name.as_str() == "Source"
                && matches!(i.class.as_str(), "Script" | "LocalScript" | "ModuleScript")
            {
                continue;
            }
            scan_value(&mut assets, &mut map, name, v, path, limits, cx)?;
        }
    }
    for &(script, id) in &analysis.ids {
        if let Some(id) = numeric(id) {
            add(
                &mut assets,
                &mut map,
                id,
                "script",
                &scripts.get(script).ok_or(Error("invalid script"))?.file,
                cx,
            )?;
        }
    }
    let mut known = Map::new();
    for a in assets.iter().filter(|a| a.kind != "script") {
        cx.insert(&mut known, a.id.as_str(), ())?;
    }
    let mut supplied = Map::new();
    let mut skipped = Map::new();
    let mut copies = Vec::new();
    for id in &options.skips {
        let id = numeric(id).unwrap_or(id);
        if !known.contains_key(id) {
            return Err(Error("skip ID was not found in asset properties"));
        }
        cx.insert(&mut skipped, cx.string(id)?, ())?;
    }
    for supply in &options.supplies {
        let id =
            numeric(&supply.id).ok_or(Error("supplied asset ID must be an unsigned integer"))?;
        if supplied.contains_key(id) || skipped.contains_key(id) {
            return Err(Error("duplicate or conflicting asset choice"));
        }
        if !known.contains_key(id) {
            return Err(Error("supply ID was not found in asset properties"));
        }
        let ext = extension(&supply.file)?;
        let mut target = Buf::new(cx);
        target.display(format_args!("assets/{id}.{ext}"))?;
        let target = target.string()?;
        cx.insert(&mut supplied, cx.string(id)?, cx.string(&target)?)?;
        cx.push(
            &mut copies,
            CopyAsset {
                path: &supply.file,
                target,
            },
        )?;
    }
    for a in &mut assets {
        if a.status != "needs-file" {
            continue;
        }
        if let Some(file) = supplied.get(a.id.as_str()) {
            a.status = "supplied";
            a.file = cx.string(file)?;
        } else if options.skip_all || skipped.contains_key(a.id.as_str()) {
            a.status = "skipped";
        }
    }
    assets.sort_unstable_by(|a, b| (&a.id, a.kind).cmp(&(&b.id, b.kind)));
    Ok((assets, copies))
}
pub(crate) fn locations(b: &mut Buf<'_>, a: &Asset) -> Result<(), Error> {
    for (n, p) in a.places.iter().enumerate() {
        if n != 0 {
            b.text("; ")?;
        }
        escaped(b, p)?;
    }
    if a.more {
        b.text("; ...")?;
    }
    Ok(())
}
pub(crate) fn manifest(assets: &[Asset], cx: &Budget) -> Result<String, Error> {
    let mut b = Buf::new(cx);
    b.text("id\tkind\tfile\twhere\tstatus\n")?;
    for a in assets {
        escaped(&mut b, &a.id)?;
        b.display(format_args!("\t{}\t", a.kind))?;
        escaped(&mut b, &a.file)?;
        b.text("\t")?;
        locations(&mut b, a)?;
        b.display(format_args!("\t{}\n", a.status))?;
    }
    b.string()
}
