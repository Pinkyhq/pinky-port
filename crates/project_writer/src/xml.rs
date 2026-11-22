use crate::{
    Error, Layout, Script, attributes,
    bounded::{Budget, Buf, Map},
};
use place_reader::{Limits, Tree, types::*};

pub(crate) fn escape(b: &mut Buf<'_>, value: &str) -> Result<(), Error> {
    for c in value.chars() {
        match c {
            '&' => b.text("&amp;")?,
            '<' => b.text("&lt;")?,
            '>' => b.text("&gt;")?,
            '"' => b.text("&quot;")?,
            '\'' => b.text("&apos;")?,
            '\n' => b.text("&#10;")?,
            '\r' => b.text("&#13;")?,
            '\t' => b.text("&#9;")?,
            '\0'..='\u{1f}' | '\u{fffe}' | '\u{ffff}' => {
                return Err(Error("character cannot be represented in XML"));
            }
            _ => b.text(c.encode_utf8(&mut [0; 4]))?,
        }
    }
    Ok(())
}
fn tag(b: &mut Buf<'_>, name: &str, args: std::fmt::Arguments<'_>) -> Result<(), Error> {
    b.display(format_args!("<{name}>"))?;
    b.display(args)?;
    b.display(format_args!("</{name}>"))
}
fn text_tag(b: &mut Buf<'_>, name: &str, s: &str) -> Result<(), Error> {
    b.display(format_args!("<{name}>"))?;
    escape(b, s)?;
    b.display(format_args!("</{name}>"))
}
fn array<T: std::fmt::Display>(b: &mut Buf<'_>, values: &[T], names: &[&str]) -> Result<(), Error> {
    for (v, n) in values.iter().zip(names) {
        tag(b, n, format_args!("{v}"))?;
    }
    Ok(())
}
fn frame(b: &mut Buf<'_>, v: &CFrame) -> Result<(), Error> {
    array(b, &v.position, &["X", "Y", "Z"])?;
    for (row, names) in v.orientation.iter().zip([
        ["R00", "R01", "R02"],
        ["R10", "R11", "R12"],
        ["R20", "R21", "R22"],
    ]) {
        array(b, row, &names)?;
    }
    Ok(())
}
fn content(b: &mut Buf<'_>, s: &str) -> Result<(), Error> {
    if s.is_empty() {
        b.text("<null></null>")
    } else {
        text_tag(b, "url", s)
    }
}
pub(crate) fn base64(b: &mut Buf<'_>, bytes: &[u8]) -> Result<(), Error> {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    for block in bytes.chunks(3) {
        let a = block
            .first()
            .copied()
            .ok_or(Error("invalid base64 block"))?;
        let c = block.get(1).copied().unwrap_or(0);
        let d = block.get(2).copied().unwrap_or(0);
        let mut enc = [b'='; 4];
        for (slot, index) in enc
            .iter_mut()
            .zip([
                usize::from(a >> 2),
                usize::from((a & 3) << 4 | c >> 4),
                usize::from((c & 15) << 2 | d >> 6),
                usize::from(d & 63),
            ])
            .take(block.len().saturating_add(1))
        {
            *slot = *TABLE.get(index).ok_or(Error("invalid base64 index"))?;
        }
        b.bytes(&enc)?;
    }
    Ok(())
}
fn reference(b: &mut Buf<'_>, r: Option<usize>, refs: &[usize]) -> Result<(), Error> {
    match r {
        None => b.text("null"),
        Some(id) => {
            let n = refs
                .get(id)
                .copied()
                .filter(|n| *n != 0)
                .ok_or(Error("invalid property reference"))?;
            b.display(format_args!("R{n}"))
        }
    }
}
// Bytes that are plain text are written readably as `string`; anything else stays base64 in `BinaryString`.
// The project reader decodes by the element's type, so both forms keep the bytes exactly.
fn plain_text(bytes: &[u8]) -> bool {
    std::str::from_utf8(bytes).is_ok_and(|text| {
        text.chars().all(|c| {
            (!c.is_control() || matches!(c, '\t' | '\n')) && !matches!(c, '\u{fffe}' | '\u{ffff}')
        })
    })
}

fn kind(v: &Value) -> &'static str {
    match v {
        Value::BinaryString(s) if plain_text(s) => "string",
        Value::BinaryString(_)
        | Value::SharedString(_)
        | Value::NetAssetRef(_)
        | Value::Tags(_)
        | Value::Attributes(_)
        | Value::MaterialColors(_) => "BinaryString",
        Value::String(_) => "string",
        Value::ContentId(_) => "ContentId",
        Value::Content(_) => "Content",
        Value::Bool(_) => "bool",
        Value::Int32(_) | Value::BrickColor(_) => "int",
        Value::Int64(_) => "int64",
        Value::Float32(_) => "float",
        Value::Float64(_) => "double",
        Value::UDim(_) => "UDim",
        Value::UDim2(_) => "UDim2",
        Value::Ray { .. } => "Ray",
        Value::Faces(_) => "Faces",
        Value::Axes(_) => "Axes",
        Value::Color3(_) => "Color3",
        Value::Color3uint8(_) => "Color3uint8",
        Value::Vector2(_) => "Vector2",
        Value::Vector3(_) => "Vector3",
        Value::Vector2int16(_) => "Vector2int16",
        Value::Vector3int16(_) => "Vector3int16",
        Value::CFrame(_) => "CoordinateFrame",
        Value::Enum(_) => "token",
        Value::EnumItem { .. } => "EnumItem",
        Value::Ref(_) => "Ref",
        Value::NumberSequence(_) => "NumberSequence",
        Value::ColorSequence(_) => "ColorSequence",
        Value::NumberRange(_) => "NumberRange",
        Value::Rect(_) => "Rect2D",
        Value::PhysicalProperties(_) => "PhysicalProperties",
        Value::OptionalCFrame(_) => "OptionalCoordinateFrame",
        Value::UniqueId(_) => "UniqueId",
        Value::Font(_) => "Font",
        Value::SecurityCapabilities(_) => "SecurityCapabilities",
    }
}
fn value(
    b: &mut Buf<'_>,
    v: &Value,
    name: &str,
    refs: &[usize],
    limits: &Limits,
) -> Result<(), Error> {
    match v {
        Value::BinaryString(s) if plain_text(s) => {
            if s.len() > limits.max_string_bytes {
                return Err(Error("string size limit exceeded"));
            }
            escape(
                b,
                std::str::from_utf8(s).map_err(|_| Error("invalid UTF-8"))?,
            )?;
        }
        Value::BinaryString(s) | Value::SharedString(s) | Value::NetAssetRef(s) => {
            if s.len() > limits.max_string_bytes {
                return Err(Error("string size limit exceeded"));
            }
            base64(b, s)?;
        }
        Value::String(s) => {
            if s.len() > limits.max_string_bytes {
                return Err(Error("string size limit exceeded"));
            }
            escape(b, s)?;
        }
        Value::ContentId(s) => content(b, s)?,
        Value::Content(v) => match v {
            Content::None => content(b, "")?,
            Content::Uri(s) => content(b, s)?,
            Content::Object(r) => {
                b.text("<object>")?;
                reference(b, Some(*r), refs)?;
                b.text("</object>")?;
            }
        },
        Value::Bool(v) => b.display(format_args!("{v}"))?,
        Value::Int32(v) => b.display(format_args!("{v}"))?,
        Value::Int64(v) => b.display(format_args!("{v}"))?,
        Value::Float32(v) => b.display(format_args!("{v}"))?,
        Value::Float64(v) => b.display(format_args!("{v}"))?,
        Value::BrickColor(v) => b.display(format_args!("{v}"))?,
        Value::Enum(v) => b.display(format_args!("{v}"))?,
        Value::SecurityCapabilities(v) => b.display(format_args!("{v}"))?,
        Value::Faces(v) => tag(b, "faces", format_args!("{v}"))?,
        Value::Axes(v) => tag(b, "axes", format_args!("{v}"))?,
        Value::UDim(v) => {
            tag(b, "S", format_args!("{}", v.scale))?;
            tag(b, "O", format_args!("{}", v.offset))?;
        }
        Value::UDim2(v) => {
            for (v, [s, o]) in v.iter().zip([["XS", "XO"], ["YS", "YO"]]) {
                tag(b, s, format_args!("{}", v.scale))?;
                tag(b, o, format_args!("{}", v.offset))?;
            }
        }
        Value::Color3(v) => array(b, v, &["R", "G", "B"])?,
        Value::Color3uint8([r, g, c]) => b.display(format_args!(
            "{}",
            u32::from(*r) << 16 | u32::from(*g) << 8 | u32::from(*c)
        ))?,
        Value::Vector2(v) => array(b, v, &["X", "Y"])?,
        Value::Vector3(v) => array(b, v, &["X", "Y", "Z"])?,
        Value::Vector2int16(v) => array(b, v, &["X", "Y"])?,
        Value::Vector3int16(v) => array(b, v, &["X", "Y", "Z"])?,
        Value::CFrame(v) => frame(b, v)?,
        Value::OptionalCFrame(v) => {
            if let Some(v) = v {
                b.text("<CFrame>")?;
                frame(b, v)?;
                b.text("</CFrame>")?;
            }
        }
        Value::Ray { origin, direction } => {
            b.text("<origin>")?;
            array(b, origin, &["X", "Y", "Z"])?;
            b.text("</origin><direction>")?;
            array(b, direction, &["X", "Y", "Z"])?;
            b.text("</direction>")?;
        }
        Value::Rect(v) => {
            for (v, name) in v.iter().zip(["min", "max"]) {
                b.display(format_args!("<{name}>"))?;
                array(b, v, &["X", "Y"])?;
                b.display(format_args!("</{name}>"))?;
            }
        }
        Value::EnumItem { ty, value } => {
            text_tag(b, "Type", ty)?;
            tag(b, "Value", format_args!("{value}"))?;
        }
        Value::Ref(v) => reference(b, *v, refs)?,
        Value::NumberSequence(v) => {
            for v in v {
                b.display(format_args!("{} {} {} ", v.time, v.value, v.envelope))?;
            }
        }
        Value::ColorSequence(v) => {
            for v in v {
                b.display(format_args!("{} ", v.time))?;
                for c in v.color {
                    b.display(format_args!("{c} "))?;
                }
                b.text("0 ")?;
            }
        }
        Value::NumberRange(v) => {
            for v in v {
                b.display(format_args!("{v} "))?;
            }
        }
        Value::PhysicalProperties(v) => {
            tag(b, "CustomPhysics", format_args!("{}", v.is_some()))?;
            if let Some(v) = v {
                array(
                    b,
                    v,
                    &[
                        "Density",
                        "Friction",
                        "Elasticity",
                        "FrictionWeight",
                        "ElasticityWeight",
                        "AcousticAbsorption",
                    ],
                )?;
            }
        }
        Value::UniqueId(v) => b.display(format_args!(
            "{:016x}{:08x}{:08x}",
            v.random as u64, v.time, v.index
        ))?,
        Value::Font(v) => {
            b.text("<Family>")?;
            content(b, &v.family)?;
            b.text("</Family>")?;
            tag(b, "Weight", format_args!("{}", v.weight))?;
            text_tag(b, "Style", if v.style == 1 { "Italic" } else { "Normal" })?;
            if let Some(s) = &v.cached_face_id {
                b.text("<CachedFaceId>")?;
                content(b, s)?;
                b.text("</CachedFaceId>")?;
            }
        }
        Value::Tags(v) => {
            let mut raw = Buf::new(b.cx);
            for (i, s) in v.iter().enumerate() {
                if i != 0 {
                    raw.bytes(&[0])?;
                }
                raw.text(s)?;
            }
            base64(b, &raw.data)?;
        }
        Value::Attributes(v) => {
            let raw = attributes::encode(v, name == "PropertiesSerialize", b.cx)?;
            base64(b, &raw)?;
        }
        Value::MaterialColors(v) => {
            let mut raw = [0u8; 69];
            for (slot, c) in raw.iter_mut().skip(6).zip(v.iter().flatten()) {
                *slot = *c;
            }
            base64(b, &raw)?;
        }
    }
    Ok(())
}

/// The engine's Font items, by the face each stands for in files saved with FontFace: family, weight, style
/// (0 Normal, 1 Italic). The families are those of Font.fromEnum in the platform's API reference; the weights follow
/// the item names, as both sample games store them (Bold 700, Light 300, the rest 400).
const FONT_ITEMS: [(&str, u16, u8, u32); 18] = [
    ("LegacyArial", 400, 0, 0),
    ("Arial", 400, 0, 1),
    ("Arimo", 400, 0, 1),
    ("Arial", 700, 0, 2),
    ("Arimo", 700, 0, 2),
    ("SourceSansPro", 400, 0, 3),
    ("SourceSansPro", 700, 0, 4),
    ("SourceSansPro", 300, 0, 5),
    ("SourceSansPro", 400, 1, 6),
    ("AccanthisADFStd", 400, 0, 7),
    ("Guru", 400, 0, 8),
    ("ComicNeueAngular", 400, 0, 9),
    ("Inconsolata", 400, 0, 10),
    ("HighwayGothic", 400, 0, 11),
    ("Zekton", 400, 0, 12),
    ("PressStart2P", 400, 0, 13),
    ("Balthazar", 400, 0, 14),
    ("RomanAntique", 400, 0, 15),
];
/// The Font item a FontFace stands for; none for a face the engine has no item for.
fn font_item(font: &Font) -> Option<u32> {
    let family = font
        .family
        .strip_prefix("rbxasset://fonts/families/")?
        .strip_suffix(".json")?;
    FONT_ITEMS
        .iter()
        .find(|(name, weight, style, _)| {
            *name == family && *weight == font.weight && *style == font.style
        })
        .map(|item| item.3)
}

pub(crate) fn serialize(
    tree: &Tree,
    layout: &Layout,
    scripts: &[Script<'_>],
    script_map: &Map<usize, usize>,
    place_id: Option<i32>,
    limits: &Limits,
    cx: &Budget,
) -> Result<Vec<u8>, Error> {
    let mut b = Buf::new(cx);
    b.text("<pinky version=\"1\" era=\"e1\"")?;
    if let Some(place_id) = place_id {
        b.display(format_args!(" place=\"{place_id}\""))?;
    }
    b.text(">\n")?;
    let mut stack = Vec::new();
    for &id in tree
        .get(0)
        .ok_or(Error("missing root"))?
        .children
        .iter()
        .rev()
    {
        cx.push(&mut stack, (id, false))?;
    }
    let mut props = Vec::new();
    while let Some((id, end)) = stack.pop() {
        if end {
            b.text("</Item>\n")?;
            continue;
        }
        let i = tree.get(id).ok_or(Error("invalid object"))?;
        b.text("<Item class=\"")?;
        escape(&mut b, &i.class)?;
        b.text("\" referent=\"")?;
        reference(&mut b, Some(id), &layout.refs)?;
        b.text("\">\n<Properties>\n<string name=\"Name\">")?;
        escape(&mut b, &i.name)?;
        b.text("</string>\n")?;
        props.clear();
        cx.reserve(&mut props, i.properties.len())?;
        props.extend(i.properties.iter());
        props.sort_unstable_by(|a, b| a.0.cmp(b.0));
        for (name, v) in &props {
            if name.len() > limits.max_string_bytes {
                return Err(Error("property name size limit exceeded"));
            }
            if name.as_str() == "Name" {
                return Err(Error("duplicate Name property"));
            }
            if name.as_str() == "Source"
                && let Some(&n) = script_map.get(&id)
            {
                b.text("<ProtectedString name=\"Source\" file=\"")?;
                escape(&mut b, &scripts.get(n).ok_or(Error("invalid script"))?.file)?;
                b.text("\"/>\n")?;
                continue;
            }
            // A file saved with FontFace and no Font also gets the Font item that face stands for.
            if name.as_str() == "FontFace"
                && !i.properties.contains_key("Font")
                && let Value::Font(font) = v
                && let Some(item) = font_item(font)
            {
                b.display(format_args!("<token name=\"Font\">{item}</token>\n"))?;
            }
            let kind = kind(v);
            b.display(format_args!("<{kind} name=\""))?;
            escape(&mut b, name)?;
            b.text("\">")?;
            value(&mut b, v, name, &layout.refs, limits)?;
            b.display(format_args!("</{kind}>\n"))?;
        }
        b.text("</Properties>\n")?;
        cx.push(&mut stack, (id, true))?;
        for &child in i.children.iter().rev() {
            cx.push(&mut stack, (child, false))?;
        }
    }
    b.text("</pinky>\n")?;
    Ok(b.data)
}
