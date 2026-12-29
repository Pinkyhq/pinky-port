use crate::{
    Error, Limits,
    input::{Context, Input, Map},
    types::*,
};

pub fn read_attributes(bytes: &[u8], limits: &Limits) -> Result<Vec<(String, Value)>, Error> {
    let mut cx = Context::new(limits);
    cx.string_len(bytes.len())?;
    let mut input = Input::new(bytes);
    let mut map = Map::default();
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    let count = input.len()?;
    input.count(count, 5)?;
    for _ in 0..count {
        let key = input.string(&mut cx)?;
        let ty = input.u8()?;
        let value = match ty {
            2 => Value::BinaryString(cx.copy(input.blob(&cx)?)?),
            3 => Value::Bool(input.u8()? != 0),
            4 => Value::Int32(input.i32()?),
            5 => Value::Float32(input.f32()?),
            6 => Value::Float64(input.f64()?),
            9 => Value::UDim(udim(&mut input)?),
            10 => Value::UDim2([udim(&mut input)?, udim(&mut input)?]),
            14 => Value::BrickColor(brick_color(input.u32()? & 0xffff)?),
            15 => Value::Color3(vector3(&mut input)?),
            16 => Value::Vector2([input.f32()?, input.f32()?]),
            17 => Value::Vector3(vector3(&mut input)?),
            20 => {
                let position = vector3(&mut input)?;
                let id = input.u8()?;
                let orientation = if id == 0 {
                    [
                        vector3(&mut input)?,
                        vector3(&mut input)?,
                        vector3(&mut input)?,
                    ]
                } else {
                    rotation(id)?
                };
                Value::CFrame(CFrame {
                    position,
                    orientation,
                })
            }
            21 => Value::EnumItem {
                ty: input.string(&mut cx)?,
                value: input.u32()?,
            },
            23 => {
                let count = input.len()?;
                input.count(count, 12)?;
                let mut values = Vec::new();
                for _ in 0..count {
                    let envelope = input.f32()?;
                    cx.push(
                        &mut values,
                        NumberKeypoint {
                            envelope,
                            time: input.f32()?,
                            value: input.f32()?,
                        },
                    )?;
                }
                Value::NumberSequence(values)
            }
            25 => {
                let count = input.len()?;
                input.count(count, 20)?;
                let mut values = Vec::new();
                for _ in 0..count {
                    cx.push(
                        &mut values,
                        ColorKeypoint {
                            envelope: input.f32()?,
                            time: input.f32()?,
                            color: vector3(&mut input)?,
                        },
                    )?;
                }
                Value::ColorSequence(values)
            }
            27 => Value::NumberRange([input.f32()?, input.f32()?]),
            28 => Value::Rect([[input.f32()?, input.f32()?], [input.f32()?, input.f32()?]]),
            33 => {
                let weight = font_weight(input.u16()?);
                let style = if input.u8()? == 1 { 1 } else { 0 };
                let family = input.string(&mut cx)?;
                let cache = input.string(&mut cx)?;
                Value::Font(Font {
                    family,
                    weight,
                    style,
                    cached_face_id: if cache.is_empty() { None } else { Some(cache) },
                })
            }
            _ => return Err(Error("unknown attribute type")),
        };
        cx.insert(&mut map, key, value)?;
    }
    input.end()?;
    let mut result = Vec::new();
    cx.reserve(&mut result, map.len())?;
    result.extend(map);
    result.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    Ok(result)
}

fn udim(input: &mut Input<'_>) -> Result<UDim, Error> {
    Ok(UDim {
        scale: input.f32()?,
        offset: input.i32()?,
    })
}
