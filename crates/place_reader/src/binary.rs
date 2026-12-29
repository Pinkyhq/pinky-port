use crate::{
    Error, compression,
    input::{Context, Input, Map, add, at, at_mut, mul},
    tree::{Tree, Warning},
    types::*,
};

#[derive(Copy, Clone)]
struct Interleaved<'a> {
    bytes: &'a [u8],
    count: usize,
}

impl<'a> Interleaved<'a> {
    fn read(input: &mut Input<'a>, count: usize, width: usize) -> Result<Self, Error> {
        Ok(Self {
            bytes: input.take(mul(count, width)?)?,
            count,
        })
    }
    fn word<const N: usize>(&self, i: usize) -> Result<[u8; N], Error> {
        if i >= self.count {
            return Err(Error("invalid interleaved index"));
        }
        let mut out = [0; N];
        for (j, b) in out.iter_mut().enumerate() {
            *b = *at(self.bytes, add(i, mul(j, self.count)?)?)?;
        }
        Ok(out)
    }
    fn u32(&self, i: usize) -> Result<u32, Error> {
        Ok(u32::from_be_bytes(self.word(i)?))
    }
    fn i32(&self, i: usize) -> Result<i32, Error> {
        let n = self.u32(i)?;
        Ok(((n >> 1) as i32) ^ (0i32.wrapping_sub((n & 1) as i32)))
    }
    fn f32(&self, i: usize) -> Result<f32, Error> {
        Ok(f32::from_bits(self.u32(i)?.rotate_right(1)))
    }
    fn i64(&self, i: usize) -> Result<i64, Error> {
        let n = u64::from_be_bytes(self.word(i)?);
        Ok(((n >> 1) as i64) ^ (0i64.wrapping_sub((n & 1) as i64)))
    }
}

fn columns<'a, const N: usize>(
    input: &mut Input<'a>,
    count: usize,
) -> Result<[Interleaved<'a>; N], Error> {
    let mut result = [Interleaved {
        bytes: &[],
        count: 0,
    }; N];
    for column in &mut result {
        *column = Interleaved::read(input, count, 4)?;
    }
    Ok(result)
}

fn refs(input: &mut Input<'_>, count: usize, cx: &mut Context<'_>) -> Result<Vec<i32>, Error> {
    let array = Interleaved::read(input, count, 4)?;
    let mut result = Vec::new();
    let mut last = 0i32;
    for i in 0..count {
        last = last
            .checked_add(array.i32(i)?)
            .ok_or(Error("referent delta overflow"))?;
        cx.push(&mut result, last)?;
    }
    Ok(result)
}

pub(crate) fn decode(bytes: &[u8], cx: &mut Context<'_>) -> Result<Tree, Error> {
    let mut input = Input::new(bytes);
    if input.take(14)? != b"<roblox!\x89\xff\r\n\x1a\n" || input.u16()? != 0 {
        return Err(Error("invalid binary header"));
    }
    let classes = input.len()?;
    let instances = input.len()?;
    if classes > cx.limits.max_classes {
        return Err(Error("class limit exceeded"));
    }
    if instances > cx.limits.max_instances {
        return Err(Error("instance limit exceeded"));
    }
    if input.take(8)? != [0; 8] {
        return Err(Error("nonzero file reserved bytes"));
    }
    let mut tree = Tree::new(cx)?;
    let mut class_map = Map::default();
    let mut referents = Map::default();
    let mut shared = Vec::new();
    let mut total = 0usize;
    loop {
        let tag = input.array::<4>()?;
        let compressed_len = input.len()?;
        let decoded_len = input.len()?;
        if input.u32()? != 0 {
            return Err(Error("nonzero chunk reserved word"));
        }
        if decoded_len > cx.limits.max_chunk_bytes {
            return Err(Error("decoded chunk size limit exceeded"));
        }
        total = add(total, decoded_len)?;
        if total > cx.limits.max_total_decoded_bytes {
            return Err(Error("total decoded size limit exceeded"));
        }
        let decoded;
        let chunk = if compressed_len == 0 {
            input.take(decoded_len)?
        } else {
            if compressed_len < 4 {
                return Err(Error("compressed chunk shorter than four bytes"));
            }
            let compressed = input.take(compressed_len)?;
            decoded = compression::decode(compressed, decoded_len, cx)?;
            &decoded
        };
        let mut chunk = Input::new(chunk);
        match &tag {
            b"META" => {
                let count = chunk.len()?;
                chunk.count(count, 8)?;
                for _ in 0..count {
                    let key = chunk.string(cx)?;
                    let value = chunk.string(cx)?;
                    cx.insert(&mut tree.metadata, key, value)?;
                }
            }
            b"SSTR" => {
                if chunk.u32()? != 0 {
                    return Err(Error("unknown SSTR version"));
                }
                let count = chunk.len()?;
                chunk.count(count, 20)?;
                for _ in 0..count {
                    chunk.take(16)?;
                    let value = cx.copy(chunk.blob(cx)?)?;
                    cx.push(&mut shared, value)?;
                }
            }
            b"INST" => {
                let class_id = chunk.u32()?;
                if class_map.contains_key(&class_id) {
                    return Err(Error("duplicate class ID"));
                }
                if class_map.len() >= cx.limits.max_classes {
                    return Err(Error("class limit exceeded"));
                }
                let class = chunk.string(cx)?;
                let format = chunk.u8()?;
                if format > 1 {
                    return Err(Error("invalid instance format"));
                }
                let count = chunk.len()?;
                if add(tree.instances.len().saturating_sub(1), count)? > cx.limits.max_instances {
                    return Err(Error("instance limit exceeded"));
                }
                let ids = refs(&mut chunk, count, cx)?;
                if format == 1 {
                    chunk.take(count)?;
                }
                let start = tree.instances.len();
                for referent in ids {
                    if referent == -1 || referents.contains_key(&referent) {
                        return Err(Error("duplicate or reserved referent"));
                    }
                    let id = tree.add(&class, cx)?;
                    cx.insert(&mut referents, referent, id)?;
                }
                cx.insert(
                    &mut class_map,
                    class_id,
                    (class, start..tree.instances.len()),
                )?;
            }
            b"PROP" => {
                let class_id = chunk.u32()?;
                let name = chunk.string(cx)?;
                let (class, range) = class_map
                    .get(&class_id)
                    .ok_or(Error("unknown property class"))?;
                if chunk.bytes.is_empty() {
                    continue;
                }
                let ty = chunk.u8()?;
                if !matches!(ty, 1..=28 | 30..=34) {
                    let class = cx.string(class)?;
                    cx.push(
                        &mut tree.warnings,
                        Warning::SkippedColumn {
                            class,
                            property: name,
                            ty,
                        },
                    )?;
                    continue;
                }
                if name == "Name" && ty != 1 {
                    return Err(Error("Name must be a string"));
                }
                let values = values(&mut chunk, ty, range.len(), &referents, &shared, cx)?;
                for (id, value) in range.clone().zip(values) {
                    let instance = at_mut(&mut tree.instances, id)?;
                    if name == "Name" {
                        if let Value::BinaryString(bytes) = value {
                            instance.name = lossy(&bytes, cx)?;
                        } else {
                            return Err(Error("Name must be a string"));
                        }
                    } else {
                        let key = cx.string(&name)?;
                        cx.insert(&mut instance.properties, key, value)?;
                    }
                }
            }
            b"PRNT" => {
                if chunk.u8()? != 0 {
                    return Err(Error("unknown PRNT version"));
                }
                let count = chunk.len()?;
                chunk.count(count, 8)?;
                let children = refs(&mut chunk, count, cx)?;
                let parents = refs(&mut chunk, count, cx)?;
                for (child, parent) in children.into_iter().zip(parents) {
                    let child = *referents.get(&child).ok_or(Error("unknown child"))?;
                    let parent = if parent == -1 {
                        0
                    } else {
                        *referents.get(&parent).ok_or(Error("unknown parent"))?
                    };
                    tree.link(child, parent, cx)?;
                }
            }
            b"END\0" => break,
            _ => continue,
        }
    }
    tree.finish(cx)?;
    if class_map.len() != classes || tree.instances.len().saturating_sub(1) != instances {
        return Err(Error("binary header count mismatch"));
    }
    Ok(tree)
}

fn lossy(mut bytes: &[u8], cx: &mut Context<'_>) -> Result<String, Error> {
    let mut out = Vec::new();
    while !bytes.is_empty() {
        match std::str::from_utf8(bytes) {
            Ok(text) => {
                cx.reserve(&mut out, text.len())?;
                out.extend_from_slice(text.as_bytes());
                break;
            }
            Err(error) => {
                let mut input = Input::new(bytes);
                let valid = input.take(error.valid_up_to())?;
                cx.reserve(&mut out, add(valid.len(), 3)?)?;
                out.extend_from_slice(valid);
                out.extend_from_slice("\u{fffd}".as_bytes());
                input.take(error.error_len().unwrap_or(input.bytes.len()))?;
                bytes = input.bytes;
            }
        }
        cx.string_len(out.len())?;
    }
    cx.string_len(out.len())?;
    String::from_utf8(out).map_err(|_| Error("invalid UTF-8"))
}

fn quaternion(input: &mut Input<'_>) -> Result<Matrix3, Error> {
    let [x, y, z] = vector3(input)?;
    let w = input.f32()?;
    let (xx, yy, zz) = (x + x, y + y, z + z);
    Ok([
        [1.0 - (z * zz + y * yy), x * yy - w * zz, w * yy + x * zz],
        [w * zz + x * yy, 1.0 - (z * zz + x * xx), y * zz - w * xx],
        [x * zz - w * yy, y * zz + w * xx, 1.0 - (y * yy + x * xx)],
    ])
}

fn values(
    input: &mut Input<'_>,
    ty: u8,
    count: usize,
    referents: &Map<i32, usize>,
    shared: &[Vec<u8>],
    cx: &mut Context<'_>,
) -> Result<Vec<Value>, Error> {
    let mut out = Vec::new();
    match ty {
        3 | 4 | 11 | 18 | 28 => {
            let data = Interleaved::read(input, count, 4)?;
            for i in 0..count {
                let value = match ty {
                    3 => Value::Int32(data.i32(i)?),
                    4 => Value::Float32(data.f32(i)?),
                    11 => Value::BrickColor(brick_color(data.u32(i)?)?),
                    18 => Value::Enum(data.u32(i)?),
                    _ => Value::SharedString(cx.copy(at(shared, data.u32(i)? as usize)?)?),
                };
                cx.push(&mut out, value)?;
            }
        }
        27 | 33 => {
            let data = Interleaved::read(input, count, 8)?;
            for i in 0..count {
                let value = data.i64(i)?;
                cx.push(
                    &mut out,
                    if ty == 27 {
                        Value::Int64(value)
                    } else {
                        Value::SecurityCapabilities(value as u64)
                    },
                )?;
            }
        }
        6 => {
            let [scale, offset] = columns(input, count)?;
            for i in 0..count {
                cx.push(
                    &mut out,
                    Value::UDim(UDim {
                        scale: scale.f32(i)?,
                        offset: offset.i32(i)?,
                    }),
                )?;
            }
        }
        7 => {
            let [sx, sy, ox, oy] = columns(input, count)?;
            for i in 0..count {
                cx.push(
                    &mut out,
                    Value::UDim2([
                        UDim {
                            scale: sx.f32(i)?,
                            offset: ox.i32(i)?,
                        },
                        UDim {
                            scale: sy.f32(i)?,
                            offset: oy.i32(i)?,
                        },
                    ]),
                )?;
            }
        }
        12 | 14 => {
            let [x, y, z] = columns(input, count)?;
            for i in 0..count {
                let v = [x.f32(i)?, y.f32(i)?, z.f32(i)?];
                cx.push(
                    &mut out,
                    if ty == 12 {
                        Value::Color3(v)
                    } else {
                        Value::Vector3(v)
                    },
                )?;
            }
        }
        13 => {
            let [x, y] = columns(input, count)?;
            for i in 0..count {
                cx.push(&mut out, Value::Vector2([x.f32(i)?, y.f32(i)?]))?;
            }
        }
        24 => {
            let [x, y, z, w] = columns(input, count)?;
            for i in 0..count {
                cx.push(
                    &mut out,
                    Value::Rect([[x.f32(i)?, y.f32(i)?], [z.f32(i)?, w.f32(i)?]]),
                )?;
            }
        }
        16 | 17 | 30 => {
            if ty == 30 && input.u8()? != 16 {
                return Err(Error("invalid optional CFrame marker"));
            }
            input.count(count, 13)?;
            let mut rotations = Vec::new();
            for _ in 0..count {
                let id = input.u8()?;
                let matrix = if id == 0 && ty == 17 {
                    quaternion(input)?
                } else if id == 0 {
                    [vector3(input)?, vector3(input)?, vector3(input)?]
                } else {
                    rotation(id)?
                };
                cx.push(&mut rotations, matrix)?;
            }
            let [x, y, z] = columns(input, count)?;
            if ty == 30 && input.u8()? != 2 {
                return Err(Error("invalid optional CFrame presence marker"));
            }
            for (i, orientation) in rotations.into_iter().enumerate() {
                let frame = CFrame {
                    position: [x.f32(i)?, y.f32(i)?, z.f32(i)?],
                    orientation,
                };
                let value = if ty == 30 {
                    Value::OptionalCFrame(if input.u8()? == 0 { None } else { Some(frame) })
                } else {
                    Value::CFrame(frame)
                };
                cx.push(&mut out, value)?;
            }
        }
        19 => {
            for id in refs(input, count, cx)? {
                cx.push(&mut out, Value::Ref(referents.get(&id).copied()))?;
            }
        }
        26 => {
            let data = Interleaved::read(input, count, 3)?;
            for i in 0..count {
                cx.push(&mut out, Value::Color3uint8(data.word(i)?))?;
            }
        }
        31 => {
            let data = Interleaved::read(input, count, 16)?;
            for i in 0..count {
                let word = data.word::<16>(i)?;
                let mut item = Input::new(&word);
                let index = u32::from_be_bytes(item.array()?);
                let time = u32::from_be_bytes(item.array()?);
                let random = i64::from_be_bytes(item.array()?).rotate_right(1);
                cx.push(
                    &mut out,
                    Value::UniqueId(UniqueId {
                        index,
                        time,
                        random,
                    }),
                )?;
            }
        }
        34 => {
            let data = Interleaved::read(input, count, 4)?;
            let uri_count = input.len()?;
            input.count(uri_count, 4)?;
            let mut uris = Vec::new();
            for _ in 0..uri_count {
                let uri = input.string(cx)?;
                cx.push(&mut uris, uri)?;
            }
            let object_count = input.len()?;
            let mut objects = refs(input, object_count, cx)?;
            let external_count = input.len()?;
            input.take(mul(external_count, 4)?)?;
            let mut uris = uris.into_iter();
            for i in 0..count {
                let value = match data.i32(i)? {
                    0 => Content::None,
                    1 => Content::Uri(uris.next().ok_or(Error("Content URI count mismatch"))?),
                    2 => {
                        let id = objects
                            .pop()
                            .ok_or(Error("Content object count mismatch"))?;
                        referents
                            .get(&id)
                            .map_or(Content::None, |id| Content::Object(*id))
                    }
                    _ => return Err(Error("invalid Content type")),
                };
                cx.push(&mut out, Value::Content(value))?;
            }
        }
        _ => {
            input.count(count, 1)?;
            for _ in 0..count {
                let value = match ty {
                    1 => Value::BinaryString(cx.copy(input.blob(cx)?)?),
                    2 => Value::Bool(input.u8()? != 0),
                    5 => Value::Float64(input.f64()?),
                    8 => Value::Ray {
                        origin: vector3(input)?,
                        direction: vector3(input)?,
                    },
                    9 => {
                        let v = input.u8()?;
                        if v > 63 {
                            return Err(Error("invalid Faces"));
                        }
                        Value::Faces(v)
                    }
                    10 => {
                        let v = input.u8()?;
                        if v > 7 {
                            return Err(Error("invalid Axes"));
                        }
                        Value::Axes(v)
                    }
                    15 => Value::Vector2int16([input.i16()?, input.i16()?]),
                    20 => Value::Vector3int16([input.i16()?, input.i16()?, input.i16()?]),
                    21 => {
                        let count = input.len()?;
                        input.count(count, 12)?;
                        let mut values = Vec::new();
                        for _ in 0..count {
                            cx.push(
                                &mut values,
                                NumberKeypoint {
                                    time: input.f32()?,
                                    value: input.f32()?,
                                    envelope: input.f32()?,
                                },
                            )?;
                        }
                        Value::NumberSequence(values)
                    }
                    22 => {
                        let count = input.len()?;
                        input.count(count, 20)?;
                        let mut values = Vec::new();
                        for _ in 0..count {
                            cx.push(
                                &mut values,
                                ColorKeypoint {
                                    time: input.f32()?,
                                    color: vector3(input)?,
                                    envelope: input.f32()?,
                                },
                            )?;
                        }
                        Value::ColorSequence(values)
                    }
                    23 => Value::NumberRange([input.f32()?, input.f32()?]),
                    25 => {
                        let discriminator = input.u8()?;
                        Value::PhysicalProperties(match discriminator {
                            0 | 2 => None,
                            1 | 3 => Some([
                                input.f32()?,
                                input.f32()?,
                                input.f32()?,
                                input.f32()?,
                                input.f32()?,
                                if discriminator == 3 {
                                    input.f32()?
                                } else {
                                    1.0
                                },
                            ]),
                            _ => return Err(Error("invalid physical properties discriminator")),
                        })
                    }
                    32 => {
                        let family = input.string(cx)?;
                        let weight = font_weight(input.u16()?);
                        let style = if input.u8()? == 1 { 1 } else { 0 };
                        let cache = input.string(cx)?;
                        Value::Font(Font {
                            family,
                            weight,
                            style,
                            cached_face_id: if cache.is_empty() { None } else { Some(cache) },
                        })
                    }
                    _ => return Err(Error("unknown binary value type")),
                };
                cx.push(&mut out, value)?;
            }
        }
    }
    Ok(out)
}
