use crate::{Error, Limits, input::Context};

pub fn decode(bytes: &[u8], limits: &Limits) -> Result<Vec<u8>, Error> {
    decode_with(bytes, &mut Context::new(limits))
}

pub(crate) fn decode_with(bytes: &[u8], cx: &mut Context<'_>) -> Result<Vec<u8>, Error> {
    let mut result = Vec::new();
    let mut word = 0u32;
    let mut count = 0u8;
    let mut padding = 0u8;
    let mut ended = false;
    let text = std::str::from_utf8(bytes).map_err(|_| Error("invalid base64 character"))?;
    for ch in text.chars() {
        if ch.is_whitespace() {
            continue;
        }
        let byte = u8::try_from(ch).map_err(|_| Error("invalid base64 character"))?;
        if ended {
            return Err(Error("data after base64 padding"));
        }
        let digit = match byte {
            b'A'..=b'Z' => byte.wrapping_sub(b'A'),
            b'a'..=b'z' => byte.wrapping_sub(b'a').wrapping_add(26),
            b'0'..=b'9' => byte.wrapping_sub(b'0').wrapping_add(52),
            b'+' => 62,
            b'/' => 63,
            b'=' if count >= 2 => {
                padding = padding
                    .checked_add(1)
                    .ok_or(Error("invalid base64 padding"))?;
                0
            }
            _ => return Err(Error("invalid base64 character")),
        };
        if padding != 0 && byte != b'=' {
            return Err(Error("invalid base64 padding"));
        }
        word = (word << 6) | u32::from(digit);
        count = count.checked_add(1).ok_or(Error("invalid base64"))?;
        if count == 4 {
            if padding > 2
                || (padding == 2 && word & 0xffff != 0)
                || (padding == 1 && word & 0xff != 0)
            {
                return Err(Error("noncanonical base64 padding"));
            }
            let n = 3usize.saturating_sub(usize::from(padding));
            cx.string_len(crate::input::add(result.len(), n)?)?;
            cx.push(&mut result, (word >> 16) as u8)?;
            if padding < 2 {
                cx.push(&mut result, (word >> 8) as u8)?;
            }
            if padding == 0 {
                cx.push(&mut result, word as u8)?;
            }
            ended = padding != 0;
            count = 0;
            word = 0;
        }
    }
    if count != 0 {
        return Err(Error("truncated base64"));
    }
    Ok(result)
}
