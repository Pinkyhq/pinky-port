use crate::{
    Error,
    bounded::{Budget, Buf},
};
use place_reader::types::{UDim, Value};
fn count(b: &mut Buf<'_>, n: usize) -> Result<(), Error> {
    b.bytes(
        &u32::try_from(n)
            .map_err(|_| Error("attribute length overflow"))?
            .to_le_bytes(),
    )
}
fn blob(b: &mut Buf<'_>, s: &[u8]) -> Result<(), Error> {
    count(b, s.len())?;
    b.bytes(s)
}
fn floats(b: &mut Buf<'_>, v: &[f32]) -> Result<(), Error> {
    for v in v {
        b.bytes(&v.to_le_bytes())?;
    }
    Ok(())
}
fn udim(b: &mut Buf<'_>, v: &UDim) -> Result<(), Error> {
    b.bytes(&v.scale.to_le_bytes())?;
    b.bytes(&v.offset.to_le_bytes())
}
pub(crate) fn encode(
    v: &[(String, Value)],
    force_count: bool,
    cx: &Budget,
) -> Result<Vec<u8>, Error> {
    let mut b = Buf::new(cx);
    if v.is_empty() && !force_count {
        return Ok(b.data);
    }
    count(&mut b, v.len())?;
    let mut sorted = Vec::new();
    cx.reserve(&mut sorted, v.len())?;
    sorted.extend(v.iter());
    sorted.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    for pair in sorted.windows(2) {
        if let [a, b] = pair
            && a.0 == b.0
        {
            return Err(Error("duplicate attribute name"));
        }
    }
    for (name, v) in sorted {
        blob(&mut b, name.as_bytes())?;
        let ty = match v {
            Value::String(_) | Value::BinaryString(_) => 2,
            Value::Bool(_) => 3,
            Value::Int32(_) => 4,
            Value::Float32(_) => 5,
            Value::Float64(_) => 6,
            Value::UDim(_) => 9,
            Value::UDim2(_) => 10,
            Value::BrickColor(_) => 14,
            Value::Color3(_) => 15,
            Value::Vector2(_) => 16,
            Value::Vector3(_) => 17,
            Value::CFrame(_) => 20,
            Value::EnumItem { .. } => 21,
            Value::NumberSequence(_) => 23,
            Value::ColorSequence(_) => 25,
            Value::NumberRange(_) => 27,
            Value::Rect(_) => 28,
            Value::Font(_) => 33,
            _ => return Err(Error("unsupported attribute value")),
        };
        b.bytes(&[ty])?;
        match v {
            Value::String(s) => blob(&mut b, s.as_bytes())?,
            Value::BinaryString(s) => blob(&mut b, s)?,
            Value::Bool(v) => b.bytes(&[u8::from(*v)])?,
            Value::Int32(v) => b.bytes(&v.to_le_bytes())?,
            Value::Float32(v) => b.bytes(&v.to_le_bytes())?,
            Value::Float64(v) => b.bytes(&v.to_le_bytes())?,
            Value::BrickColor(v) => b.bytes(&u32::from(*v).to_le_bytes())?,
            Value::UDim(v) => udim(&mut b, v)?,
            Value::UDim2(v) => {
                for v in v {
                    udim(&mut b, v)?;
                }
            }
            Value::Color3(v) | Value::Vector3(v) => floats(&mut b, v)?,
            Value::Vector2(v) | Value::NumberRange(v) => floats(&mut b, v)?,
            Value::Rect(v) => {
                for v in v {
                    floats(&mut b, v)?;
                }
            }
            Value::CFrame(v) => {
                floats(&mut b, &v.position)?;
                b.bytes(&[0])?;
                for v in &v.orientation {
                    floats(&mut b, v)?;
                }
            }
            Value::EnumItem { ty, value } => {
                blob(&mut b, ty.as_bytes())?;
                b.bytes(&value.to_le_bytes())?;
            }
            Value::NumberSequence(v) => {
                count(&mut b, v.len())?;
                for v in v {
                    floats(&mut b, &[v.envelope, v.time, v.value])?;
                }
            }
            Value::ColorSequence(v) => {
                count(&mut b, v.len())?;
                for v in v {
                    floats(&mut b, &[v.envelope, v.time])?;
                    floats(&mut b, &v.color)?;
                }
            }
            Value::Font(v) => {
                b.bytes(&v.weight.to_le_bytes())?;
                b.bytes(&[v.style])?;
                blob(&mut b, v.family.as_bytes())?;
                blob(&mut b, v.cached_face_id.as_deref().unwrap_or("").as_bytes())?;
            }
            _ => return Err(Error("unsupported attribute value")),
        }
    }
    Ok(b.data)
}
