use crate::{
    Error, Limits,
    input::{Context, Input, add, at},
};

mod bits;
mod entropy;
mod xxhash;
mod zstandard;

pub fn lz4(bytes: &[u8], declared: usize, limits: &Limits) -> Result<Vec<u8>, Error> {
    check(bytes, declared, limits)?;
    lz4_block(bytes, declared, &mut Context::new(limits))
}

pub fn zstd(bytes: &[u8], declared: usize, limits: &Limits) -> Result<Vec<u8>, Error> {
    check(bytes, declared, limits)?;
    zstandard::frame(bytes, declared, &mut Context::new(limits))
}

fn check(bytes: &[u8], declared: usize, limits: &Limits) -> Result<(), Error> {
    if bytes.len() > limits.max_file_bytes {
        return Err(Error("file size limit exceeded"));
    }
    if declared > limits.max_chunk_bytes {
        return Err(Error("decoded chunk size limit exceeded"));
    }
    if declared > limits.max_total_decoded_bytes {
        return Err(Error("total decoded size limit exceeded"));
    }
    Ok(())
}

pub(crate) fn decode(
    bytes: &[u8],
    declared: usize,
    cx: &mut Context<'_>,
) -> Result<Vec<u8>, Error> {
    if bytes.starts_with(&[0x28, 0xb5, 0x2f, 0xfd])
        || (bytes.first().is_some_and(|b| (0x50..=0x5f).contains(b))
            && bytes.get(1..4) == Some(&[0x2a, 0x4d, 0x18]))
    {
        zstandard::frame(bytes, declared, cx)
    } else {
        lz4_block(bytes, declared, cx)
    }
}

fn size(out: &[u8], count: usize, limit: usize) -> Result<(), Error> {
    if add(out.len(), count)? > limit {
        Err(Error("decompressed output exceeds declared size"))
    } else {
        Ok(())
    }
}

fn append(out: &mut Vec<u8>, data: &[u8], limit: usize, cx: &mut Context<'_>) -> Result<(), Error> {
    size(out, data.len(), limit)?;
    cx.reserve(out, data.len())?;
    out.extend_from_slice(data);
    Ok(())
}

fn repeat(
    out: &mut Vec<u8>,
    byte: u8,
    count: usize,
    limit: usize,
    cx: &mut Context<'_>,
) -> Result<(), Error> {
    size(out, count, limit)?;
    cx.reserve(out, count)?;
    out.resize(add(out.len(), count)?, byte);
    Ok(())
}

fn backref(
    out: &mut Vec<u8>,
    offset: usize,
    count: usize,
    limit: usize,
    cx: &mut Context<'_>,
) -> Result<(), Error> {
    if offset == 0 || offset > out.len() {
        return Err(Error("back-reference before output start"));
    }
    size(out, count, limit)?;
    cx.reserve(out, count)?;
    for _ in 0..count {
        let pos = out
            .len()
            .checked_sub(offset)
            .ok_or(Error("invalid back-reference"))?;
        out.push(*at(out, pos)?);
    }
    Ok(())
}

fn length(input: &mut Input<'_>, base: u8) -> Result<usize, Error> {
    let mut len = usize::from(base);
    if base == 15 {
        loop {
            let byte = input.u8()?;
            len = add(len, usize::from(byte))?;
            if byte != 255 {
                break;
            }
        }
    }
    Ok(len)
}

fn lz4_block(bytes: &[u8], declared: usize, cx: &mut Context<'_>) -> Result<Vec<u8>, Error> {
    let mut input = Input::new(bytes);
    let mut out = Vec::new();
    let mut last_match = None;
    loop {
        let token = input.u8()?;
        let literals = length(&mut input, token >> 4)?;
        append(&mut out, input.take(literals)?, declared, cx)?;
        if input.bytes.is_empty() {
            if out.len() != declared {
                return Err(Error("decompressed size mismatch"));
            }
            if let Some(start) = last_match
                && (literals < 5 || out.len().saturating_sub(start) < 12)
            {
                return Err(Error("invalid LZ4 final sequence"));
            }
            return Ok(out);
        }
        let offset = usize::from(input.u16()?);
        let count = add(length(&mut input, token & 15)?, 4)?;
        last_match = Some(out.len());
        backref(&mut out, offset, count, declared, cx)?;
    }
}
