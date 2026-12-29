use crate::{
    Error, base64,
    input::{Context, Map, add, at, at_mut},
    tree::{Tree, Warning},
    types::*,
    xml_parse::{self, Element, local},
};

pub(crate) fn decode(bytes: &[u8], cx: &mut Context<'_>) -> Result<Tree, Error> {
    let nodes = xml_parse::parse(bytes, cx)?;
    let root = at(&nodes, 0)?;
    if local(&root.name) != "roblox" || root.attr("version") != Some("4") {
        return Err(Error("invalid XML root or version"));
    }
    whitespace(root)?;
    let mut tree = Tree::new(cx)?;
    if cx.decimal_bytes {
        cx.push(&mut tree.warnings, Warning::DecimalBytes)?;
    }
    let mut stack = Vec::new();
    let mut referents = Map::default();
    let mut shared = Map::default();
    let mut classes = Map::default();
    let mut rewrites = Vec::new();
    for &node in root.children.iter().rev() {
        cx.push(&mut stack, (node, 0usize))?;
    }
    while let Some((node, parent)) = stack.pop() {
        let node = at(&nodes, node)?;
        match local(&node.name) {
            "External" if parent == 0 => {}
            "Meta" if parent == 0 => {
                let key = cx.string(node.attr("name").ok_or(Error("Meta missing name"))?)?;
                let value = cx.string(leaf(node)?)?;
                cx.insert(&mut tree.metadata, key, value)?;
            }
            "SharedStrings" if parent == 0 => {
                whitespace(node)?;
                for &id in &node.children {
                    let entry = at(&nodes, id)?;
                    if local(&entry.name) != "SharedString" {
                        return Err(Error("invalid SharedStrings entry"));
                    }
                    let key = cx.string(
                        entry
                            .attr("md5")
                            .ok_or(Error("SharedString missing hash"))?,
                    )?;
                    let bytes = base64::decode_with(leaf(entry)?.as_bytes(), cx)?;
                    cx.insert(&mut shared, key, bytes)?;
                }
            }
            "Item" => {
                whitespace(node)?;
                let class = node.attr("class").ok_or(Error("Item missing class"))?;
                if !classes.contains_key(class) {
                    if classes.len() >= cx.limits.max_classes {
                        return Err(Error("class limit exceeded"));
                    }
                    let key = cx.string(class)?;
                    cx.insert(&mut classes, key, ())?;
                }
                let id = tree.add(class, cx)?;
                tree.link(id, parent, cx)?;
                if let Some(referent) = node.attr("referent") {
                    let key = cx.string(referent)?;
                    if cx.insert(&mut referents, key, id)?.is_some() {
                        return Err(Error("duplicate XML referent"));
                    }
                }
                for &child in &node.children {
                    let child_node = at(&nodes, child)?;
                    match local(&child_node.name) {
                        "Properties" => {
                            whitespace(child_node)?;
                            for &prop_id in &child_node.children {
                                let prop = at(&nodes, prop_id)?;
                                let key =
                                    prop.attr("name").ok_or(Error("property missing name"))?;
                                let kind = local(&prop.name);
                                let value =
                                    if matches!(kind, "Ref" | "SharedString" | "NetAssetRef") {
                                        let target = leaf(prop)?;
                                        if kind == "Ref" && target == "nil" {
                                            continue;
                                        }
                                        let kind = match kind {
                                            "Ref" => 0,
                                            "SharedString" => 1,
                                            _ => 2,
                                        };
                                        if kind != 0 || !matches!(target, "" | "null") {
                                            let key = cx.string(key)?;
                                            let target = cx.string(target)?;
                                            cx.push(&mut rewrites, (id, key, target, kind))?;
                                        }
                                        Some(if kind == 0 {
                                            Value::Ref(None)
                                        } else {
                                            Value::BinaryString(Vec::new())
                                        })
                                    } else {
                                        let mut embedded = false;
                                        let value = value(prop, &nodes, &mut embedded, cx)?;
                                        if embedded {
                                            let property = cx.string(key)?;
                                            cx.push(
                                                &mut tree.warnings,
                                                Warning::EmbeddedContent {
                                                    object: id,
                                                    property,
                                                },
                                            )?;
                                        }
                                        value
                                    };
                                if let Some(value) = value {
                                    let instance = at_mut(&mut tree.instances, id)?;
                                    if key == "Name" {
                                        if let Value::String(name) = value {
                                            instance.name = name;
                                        } else {
                                            return Err(Error("Name must be a string"));
                                        }
                                    } else {
                                        let key = cx.string(key)?;
                                        cx.insert(&mut instance.properties, key, value)?;
                                    }
                                }
                            }
                        }
                        "Item" => {}
                        _ => return Err(Error("unexpected child of Item")),
                    }
                }
                for &child in node.children.iter().rev() {
                    if local(&at(&nodes, child)?.name) == "Item" {
                        cx.push(&mut stack, (child, id))?;
                    }
                }
            }
            _ => return Err(Error("unexpected XML element")),
        }
    }
    for (id, key, target, kind) in rewrites {
        let replacement = if kind == 0 {
            Some(Value::Ref(referents.get(&target).copied()))
        } else if let Some(bytes) = shared.get(&target) {
            let bytes = cx.copy(bytes)?;
            Some(if kind == 1 {
                Value::SharedString(bytes)
            } else {
                Value::NetAssetRef(bytes)
            })
        } else {
            None
        };
        if let Some(value) = replacement {
            cx.insert(&mut at_mut(&mut tree.instances, id)?.properties, key, value)?;
        }
    }
    tree.finish(cx)?;
    Ok(tree)
}

fn whitespace(node: &Element) -> Result<(), Error> {
    if node.text.trim().is_empty() {
        Ok(())
    } else {
        Err(Error("unexpected XML text"))
    }
}

fn leaf(node: &Element) -> Result<&str, Error> {
    if node.children.is_empty() {
        Ok(&node.text)
    } else {
        Err(Error("unexpected XML value element"))
    }
}

fn boolean(text: &str) -> Result<bool, Error> {
    match text {
        "true" | "True" | "TRUE" => Ok(true),
        "false" | "False" | "FALSE" => Ok(false),
        _ => Err(Error("invalid XML boolean")),
    }
}

fn number<T: std::str::FromStr>(text: &str) -> Result<T, Error> {
    text.trim().parse().map_err(|_| Error("invalid XML number"))
}

struct Fields<'a> {
    nodes: &'a [Element],
    ids: std::slice::Iter<'a, usize>,
}

impl<'a> Fields<'a> {
    fn new(node: &'a Element, nodes: &'a [Element]) -> Result<Self, Error> {
        whitespace(node)?;
        Ok(Self {
            nodes,
            ids: node.children.iter(),
        })
    }
    fn next(&mut self, name: &str) -> Result<&'a Element, Error> {
        let node = at(
            self.nodes,
            *self
                .ids
                .next()
                .ok_or(Error("missing XML value component"))?,
        )?;
        if local(&node.name) != name {
            return Err(Error("unexpected XML value component"));
        }
        Ok(node)
    }
    fn number<T: std::str::FromStr>(&mut self, name: &str) -> Result<T, Error> {
        number(leaf(self.next(name)?)?)
    }
    fn done(self) -> Result<(), Error> {
        if self.ids.len() == 0 {
            Ok(())
        } else {
            Err(Error("extra XML value component"))
        }
    }
}

fn vector<const N: usize, T: std::str::FromStr + Default + Copy>(
    node: &Element,
    nodes: &[Element],
    names: [&str; N],
) -> Result<[T; N], Error> {
    let mut fields = Fields::new(node, nodes)?;
    let mut result = [T::default(); N];
    for (v, name) in result.iter_mut().zip(names) {
        *v = fields.number(name)?;
    }
    fields.done()?;
    Ok(result)
}

fn frame(node: &Element, nodes: &[Element]) -> Result<CFrame, Error> {
    let [x, y, z, a, b, c, d, e, f, g, h, i] = vector(
        node,
        nodes,
        [
            "X", "Y", "Z", "R00", "R01", "R02", "R10", "R11", "R12", "R20", "R21", "R22",
        ],
    )?;
    Ok(CFrame {
        position: [x, y, z],
        orientation: [[a, b, c], [d, e, f], [g, h, i]],
    })
}

fn content(
    node: &Element,
    nodes: &[Element],
    uri_allowed: bool,
    embedded: &mut bool,
    cx: &mut Context<'_>,
) -> Result<Option<String>, Error> {
    let mut fields = Fields::new(node, nodes)?;
    let id = *fields.ids.next().ok_or(Error("missing XML content"))?;
    let child = at(nodes, id)?;
    let value = match local(&child.name) {
        "null" => {
            if !leaf(child)?.is_empty() {
                return Err(Error("nonempty null content"));
            }
            None
        }
        "binary" | "hash" => {
            leaf(child)?;
            *embedded = true;
            None
        }
        "url" => Some(cx.string(leaf(child)?)?),
        "uri" if uri_allowed => Some(cx.string(leaf(child)?)?),
        _ => return Err(Error("invalid XML content")),
    };
    fields.done()?;
    Ok(value)
}

fn value(
    node: &Element,
    nodes: &[Element],
    embedded: &mut bool,
    cx: &mut Context<'_>,
) -> Result<Option<Value>, Error> {
    let kind = local(&node.name);
    if !matches!(kind, "NumberRange" | "NumberSequence" | "ColorSequence")
        && node
            .attributes
            .iter()
            .any(|(name, text)| name == "xsi:nil" && boolean(text) == Ok(true))
    {
        return Ok(None);
    }
    let value = match kind {
        "string" | "ProtectedString" => Value::String(cx.string(leaf(node)?)?),
        "BinaryString" => Value::BinaryString(base64::decode_with(leaf(node)?.as_bytes(), cx)?),
        "bool" => Value::Bool(boolean(leaf(node)?.trim())?),
        "int" => Value::Int32(number(leaf(node)?)?),
        "int64" => Value::Int64(number(leaf(node)?)?),
        "float" => Value::Float32(number(leaf(node)?)?),
        "double" => Value::Float64(number(leaf(node)?)?),
        "token" => {
            let text = leaf(node)?;
            match text.trim().parse() {
                Ok(value) => Value::Enum(value),
                Err(_) => Value::EnumName(cx.string(text)?),
            }
        }
        "SecurityCapabilities" => Value::SecurityCapabilities(number(leaf(node)?)?),
        "UniqueId" => Value::UniqueId(UniqueId::parse(leaf(node)?)?),
        "Vector2" => Value::Vector2(vector(node, nodes, ["X", "Y"])?),
        "Vector3" => Value::Vector3(vector(node, nodes, ["X", "Y", "Z"])?),
        "Vector2int16" => Value::Vector2int16(vector(node, nodes, ["X", "Y"])?),
        "Vector3int16" => Value::Vector3int16(vector(node, nodes, ["X", "Y", "Z"])?),
        "CoordinateFrame" => Value::CFrame(frame(node, nodes)?),
        "OptionalCoordinateFrame" => {
            let mut fields = Fields::new(node, nodes)?;
            let frame = if fields.ids.len() == 0 {
                None
            } else {
                Some(frame(fields.next("CFrame")?, nodes)?)
            };
            fields.done()?;
            Value::OptionalCFrame(frame)
        }
        "Color3" if !node.children.is_empty() => {
            Value::Color3(vector(node, nodes, ["R", "G", "B"])?)
        }
        "Color3" | "Color3uint8" => {
            let n: u32 = number(leaf(node)?)?;
            let r = (n >> 16) as u8;
            let g = (n >> 8) as u8;
            let b = n as u8;
            if local(&node.name) == "Color3" {
                Value::Color3([
                    f32::from(r) / 255.0,
                    f32::from(g) / 255.0,
                    f32::from(b) / 255.0,
                ])
            } else {
                Value::Color3uint8([r, g, b])
            }
        }
        "Axes" | "Faces" => {
            let faces = local(&node.name) == "Faces";
            let [v]: [u8; 1] = vector(node, nodes, [if faces { "faces" } else { "axes" }])?;
            if v > if faces { 63 } else { 7 } {
                return Err(Error("invalid XML bit mask"));
            }
            if faces {
                Value::Faces(v)
            } else {
                Value::Axes(v)
            }
        }
        "UDim" => {
            let mut fields = Fields::new(node, nodes)?;
            let value = UDim {
                scale: fields.number("S")?,
                offset: fields.number("O")?,
            };
            fields.done()?;
            Value::UDim(value)
        }
        "UDim2" => {
            let mut fields = Fields::new(node, nodes)?;
            let x = UDim {
                scale: fields.number("XS")?,
                offset: fields.number("XO")?,
            };
            let y = UDim {
                scale: fields.number("YS")?,
                offset: fields.number("YO")?,
            };
            fields.done()?;
            Value::UDim2([x, y])
        }
        "Ray" => {
            let mut fields = Fields::new(node, nodes)?;
            let origin = vector(fields.next("origin")?, nodes, ["X", "Y", "Z"])?;
            let direction = vector(fields.next("direction")?, nodes, ["X", "Y", "Z"])?;
            fields.done()?;
            Value::Ray { origin, direction }
        }
        "Rect2D" => {
            let mut fields = Fields::new(node, nodes)?;
            let min = vector(fields.next("min")?, nodes, ["X", "Y"])?;
            let max = vector(fields.next("max")?, nodes, ["X", "Y"])?;
            fields.done()?;
            Value::Rect([min, max])
        }
        "Content" => Value::Content(
            content(node, nodes, true, embedded, cx)?.map_or(Content::None, Content::Uri),
        ),
        "ContentId" => {
            Value::ContentId(content(node, nodes, false, embedded, cx)?.unwrap_or_default())
        }
        "NumberRange" | "NumberSequence" | "ColorSequence" => {
            let mut numbers = leaf(node)?.split_whitespace();
            let mut next =
                || number::<f32>(numbers.next().ok_or(Error("missing sequence component"))?);
            if local(&node.name) == "NumberRange" {
                let value = Value::NumberRange([next()?, next()?]);
                if numbers.next().is_some() {
                    return Err(Error("extra range component"));
                }
                value
            } else {
                let mut points = Vec::new();
                let mut colors = Vec::new();
                while let Some(time) = numbers.next() {
                    let time = number(time)?;
                    let mut next = || {
                        number::<f32>(numbers.next().ok_or(Error("missing sequence component"))?)
                    };
                    if local(&node.name) == "NumberSequence" {
                        cx.push(
                            &mut points,
                            NumberKeypoint {
                                time,
                                value: next()?,
                                envelope: next()?,
                            },
                        )?;
                    } else {
                        cx.push(
                            &mut colors,
                            ColorKeypoint {
                                time,
                                color: [next()?, next()?, next()?],
                                envelope: next()?,
                            },
                        )?;
                    }
                }
                if add(points.len(), colors.len())? < 2 {
                    return Err(Error("sequence requires two keypoints"));
                }
                if local(&node.name) == "NumberSequence" {
                    Value::NumberSequence(points)
                } else {
                    Value::ColorSequence(colors)
                }
            }
        }
        "PhysicalProperties" => {
            let mut fields = Fields::new(node, nodes)?;
            let custom = boolean(leaf(fields.next("CustomPhysics")?)?.trim())?;
            let value = if custom {
                Some([
                    fields.number("Density")?,
                    fields.number("Friction")?,
                    fields.number("Elasticity")?,
                    fields.number("FrictionWeight")?,
                    fields.number("ElasticityWeight")?,
                    if fields.ids.len() != 0 {
                        fields.number("AcousticAbsorption")?
                    } else {
                        1.0
                    },
                ])
            } else {
                None
            };
            fields.done()?;
            Value::PhysicalProperties(value)
        }
        "Font" => {
            let mut fields = Fields::new(node, nodes)?;
            let font = if fields.ids.len() == 0 {
                Font {
                    family: cx.string("rbxasset://fonts/families/SourceSansPro.json")?,
                    weight: 400,
                    style: 0,
                    cached_face_id: None,
                }
            } else {
                let family = content(fields.next("Family")?, nodes, false, embedded, cx)?
                    .unwrap_or_default();
                let weight = font_weight(fields.number("Weight")?);
                let style = if leaf(fields.next("Style")?)? == "Italic" {
                    1
                } else {
                    0
                };
                let cached_face_id = if fields.ids.len() == 0 {
                    None
                } else {
                    Some(
                        content(fields.next("CachedFaceId")?, nodes, false, embedded, cx)?
                            .unwrap_or_default(),
                    )
                };
                Font {
                    family,
                    weight,
                    style,
                    cached_face_id,
                }
            };
            fields.done()?;
            Value::Font(font)
        }
        _ => return Ok(None),
    };
    Ok(Some(value))
}
