use crate::{
    Error, Limits,
    input::{Context, Input, at, at_mut},
};

mod attributes;
pub use attributes::read_attributes;

pub type Ref = usize;
pub type Vector2 = [f32; 2];
pub type Vector3 = [f32; 3];
pub type Color3 = [f32; 3];
pub type Matrix3 = [[f32; 3]; 3];

#[derive(Debug, Copy, Clone, PartialEq)]
pub struct UDim {
    pub scale: f32,
    pub offset: i32,
}

#[derive(Debug, Copy, Clone, PartialEq)]
pub struct CFrame {
    pub position: Vector3,
    pub orientation: Matrix3,
}

#[derive(Debug, Copy, Clone, PartialEq)]
pub struct NumberKeypoint {
    pub time: f32,
    pub value: f32,
    pub envelope: f32,
}

#[derive(Debug, Copy, Clone, PartialEq)]
pub struct ColorKeypoint {
    pub time: f32,
    pub color: Color3,
    pub envelope: f32,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct UniqueId {
    pub index: u32,
    pub time: u32,
    pub random: i64,
}

impl UniqueId {
    pub fn parse(text: &str) -> Result<Self, Error> {
        if text.len() != 32 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(Error("invalid UniqueId"));
        }
        let mut input = Input::new(text.as_bytes());
        let mut hex = |n| -> Result<u64, Error> {
            let mut value = 0u64;
            for b in input.take(n)? {
                let digit = char::from(*b)
                    .to_digit(16)
                    .ok_or(Error("invalid UniqueId"))?;
                value = value
                    .checked_mul(16)
                    .and_then(|v| v.checked_add(u64::from(digit)))
                    .ok_or(Error("invalid UniqueId"))?;
            }
            Ok(value)
        };
        Ok(Self {
            random: hex(16)? as i64,
            time: hex(8)? as u32,
            index: hex(8)? as u32,
        })
    }
}

#[derive(Debug, PartialEq)]
pub struct Font {
    pub family: String,
    pub weight: u16,
    pub style: u8,
    pub cached_face_id: Option<String>,
}

pub(crate) fn font_weight(value: u16) -> u16 {
    match value {
        100 | 200 | 300 | 400 | 500 | 600 | 700 | 800 | 900 => value,
        _ => 400,
    }
}

#[derive(Debug, PartialEq)]
pub enum Content {
    None,
    Uri(String),
    Object(Ref),
}

#[derive(Debug, PartialEq)]
pub enum Value {
    BinaryString(Vec<u8>),
    String(String),
    ContentId(String),
    Bool(bool),
    Int32(i32),
    Int64(i64),
    Float32(f32),
    Float64(f64),
    UDim(UDim),
    UDim2([UDim; 2]),
    Ray { origin: Vector3, direction: Vector3 },
    Faces(u8),
    Axes(u8),
    BrickColor(u16),
    Color3(Color3),
    Color3uint8([u8; 3]),
    Vector2(Vector2),
    Vector3(Vector3),
    Vector2int16([i16; 2]),
    Vector3int16([i16; 3]),
    CFrame(CFrame),
    Enum(u32),
    EnumName(String),
    EnumItem { ty: String, value: u32 },
    Ref(Option<Ref>),
    NumberSequence(Vec<NumberKeypoint>),
    ColorSequence(Vec<ColorKeypoint>),
    NumberRange([f32; 2]),
    Rect([Vector2; 2]),
    PhysicalProperties(Option<[f32; 6]>),
    SharedString(Vec<u8>),
    OptionalCFrame(Option<CFrame>),
    UniqueId(UniqueId),
    Font(Font),
    SecurityCapabilities(u64),
    Content(Content),
    NetAssetRef(Vec<u8>),
    Tags(Vec<String>),
    Attributes(Vec<(String, Value)>),
    MaterialColors([[u8; 3]; 21]),
}

pub fn read_tags(bytes: &[u8], limits: &Limits) -> Result<Vec<String>, Error> {
    let mut cx = Context::new(limits);
    cx.string_len(bytes.len())?;
    let text = std::str::from_utf8(bytes).map_err(|_| Error("invalid tag UTF-8"))?;
    let mut result = Vec::new();
    for tag in text.split('\0').filter(|s| !s.is_empty()) {
        let tag = cx.string(tag)?;
        cx.push(&mut result, tag)?;
    }
    Ok(result)
}

pub fn read_material_colors(bytes: &[u8]) -> Result<[[u8; 3]; 21], Error> {
    if bytes.len() != 69 {
        return Err(Error("invalid MaterialColors length"));
    }
    let mut input = Input::new(bytes);
    input.take(6)?;
    let mut result = [[0; 3]; 21];
    for color in &mut result {
        *color = input.array()?;
    }
    Ok(result)
}

pub(crate) fn vector3(input: &mut Input<'_>) -> Result<Vector3, Error> {
    Ok([input.f32()?, input.f32()?, input.f32()?])
}

pub(crate) fn rotation(id: u8) -> Result<Matrix3, Error> {
    let n = id.checked_sub(1).ok_or(Error("invalid rotation ID"))?;
    let a = n / 6;
    let b = n % 6;
    if a >= 6 || a % 3 == b % 3 {
        return Err(Error("invalid rotation ID"));
    }
    let mut x = [0i32; 3];
    let mut y = [0i32; 3];
    *at_mut(&mut x, usize::from(a % 3))? = if a < 3 { 1 } else { -1 };
    *at_mut(&mut y, usize::from(b % 3))? = if b < 3 { 1 } else { -1 };
    let mut result = [[0.0; 3]; 3];
    for (i, j, k) in [(0, 1, 2), (1, 2, 0), (2, 0, 1)] {
        let left = at(&x, j)?
            .checked_mul(*at(&y, k)?)
            .ok_or(Error("invalid rotation"))?;
        let right = at(&x, k)?
            .checked_mul(*at(&y, j)?)
            .ok_or(Error("invalid rotation"))?;
        *at_mut(&mut result, i)? = [
            *at(&x, i)? as f32,
            *at(&y, i)? as f32,
            left.checked_sub(right).ok_or(Error("invalid rotation"))? as f32,
        ];
    }
    Ok(result)
}

pub(crate) fn brick_color(value: u32) -> Result<u16, Error> {
    match value {
        1 | 2 | 3 | 5 | 6 | 9 | 11 | 12 | 18 | 21 | 22 | 23 | 24 | 25 | 26 | 27 | 28 | 29 | 36
        | 37 | 38 | 39 | 40 | 41 | 42 | 43 | 44 | 45 | 47 | 48 | 49 | 50 | 100 | 101 | 102
        | 103 | 104 | 105 | 106 | 107 | 108 | 110 | 111 | 112 | 113 | 115 | 116 | 118 | 119
        | 120 | 121 | 123 | 124 | 125 | 126 | 127 | 128 | 131 | 133 | 134 | 135 | 136 | 137
        | 138 | 140 | 141 | 143 | 145 | 146 | 147 | 148 | 149 | 150 | 151 | 153 | 154 | 157
        | 158 | 168 | 176 | 178 | 179 | 180 | 190 | 191 | 192 | 193 | 194 | 195 | 196 | 198
        | 199 | 200 | 208 | 209 | 210 | 211 | 212 | 213 | 216 | 217 | 218 | 219 | 220 | 221
        | 222 | 223 | 224 | 225 | 226 | 232 | 268 | 301 | 302 | 303 | 304 | 305 | 306 | 307
        | 308 | 309 | 310 | 311 | 312 | 313 | 314 | 315 | 316 | 317 | 318 | 319 | 320 | 321
        | 322 | 323 | 324 | 325 | 327 | 328 | 329 | 330 | 331 | 332 | 333 | 334 | 335 | 336
        | 337 | 338 | 339 | 340 | 341 | 342 | 343 | 344 | 345 | 346 | 347 | 348 | 349 | 350
        | 351 | 352 | 353 | 354 | 355 | 356 | 357 | 358 | 359 | 360 | 361 | 362 | 363 | 364
        | 365 | 1001 | 1002 | 1003 | 1004 | 1005 | 1006 | 1007 | 1008 | 1009 | 1010 | 1011
        | 1012 | 1013 | 1014 | 1015 | 1016 | 1017 | 1018 | 1019 | 1020 | 1021 | 1022 | 1023
        | 1024 | 1025 | 1026 | 1027 | 1028 | 1029 | 1030 | 1031 | 1032 => Ok(value as u16),
        _ => Err(Error("invalid BrickColor")),
    }
}
