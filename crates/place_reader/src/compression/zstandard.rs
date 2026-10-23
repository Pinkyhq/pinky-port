use super::{
    append, backref,
    bits::{Reverse, power},
    entropy::{Fse, Huffman},
    repeat, xxhash,
};
use crate::{
    Error,
    input::{Context, Input, add, at_mut, mul},
};

pub(super) fn frame(bytes: &[u8], declared: usize, cx: &mut Context<'_>) -> Result<Vec<u8>, Error> {
    let mut input = Input::new(bytes);
    let magic = input.u32()?;
    if (0x184d2a50..=0x184d2a5f).contains(&magic) {
        return Err(Error("zstd skippable frames are forbidden"));
    }
    if magic != 0xfd2fb528 {
        return Err(Error("invalid zstd magic"));
    }
    let descriptor = input.u8()?;
    if descriptor & 8 != 0 {
        return Err(Error("nonzero zstd reserved bit"));
    }
    if descriptor & 3 != 0 {
        return Err(Error("zstd dictionaries are forbidden"));
    }
    let single = descriptor & 32 != 0;
    let mut window = if single {
        0
    } else {
        let descriptor = input.u8()?;
        let exponent = u32::from(descriptor >> 3)
            .checked_add(10)
            .ok_or(Error("invalid zstd window"))?;
        let base = power(exponent)?;
        add(base, mul(base / 8, usize::from(descriptor & 7))?)?
    };
    let content_size = match descriptor >> 6 {
        0 if single => Some(u64::from(input.u8()?)),
        0 => None,
        1 => Some(
            u64::from(input.u16()?)
                .checked_add(256)
                .ok_or(Error("zstd size overflow"))?,
        ),
        2 => Some(u64::from(input.u32()?)),
        _ => Some(input.u64()?),
    };
    if single {
        window = usize::try_from(content_size.ok_or(Error("missing zstd content size"))?)
            .map_err(|_| Error("zstd window limit exceeded"))?;
    }
    if window > cx.limits.max_chunk_bytes {
        return Err(Error("zstd window limit exceeded"));
    }
    if content_size.is_some_and(|size| size != declared as u64) {
        return Err(Error("zstd content size mismatch"));
    }
    let block_maximum = window.min(131_072);
    let mut out = Vec::new();
    let mut state = State {
        huffman: Huffman::default(),
        tables: [Fse::default(), Fse::default(), Fse::default()],
        offsets: [1, 4, 8],
    };
    loop {
        let [a, b, c] = input.array::<3>()?;
        let header = u32::from_le_bytes([a, b, c, 0]);
        let count = (header >> 3) as usize;
        if count > block_maximum {
            return Err(Error("zstd block size exceeds window or block limit"));
        }
        let limit = declared.min(add(out.len(), block_maximum)?);
        match (header >> 1) & 3 {
            0 => append(&mut out, input.take(count)?, limit, cx)?,
            1 => repeat(&mut out, input.u8()?, count, limit, cx)?,
            2 => state.block(input.take(count)?, &mut out, limit, window, cx)?,
            _ => return Err(Error("reserved zstd block type")),
        }
        if header & 1 != 0 {
            break;
        }
    }
    if out.len() != declared {
        return Err(Error("decompressed size mismatch"));
    }
    if descriptor & 4 != 0 && input.u32()? != xxhash::checksum(&out)? {
        return Err(Error("zstd content checksum mismatch"));
    }
    input.end()?;
    Ok(out)
}

struct State {
    huffman: Huffman,
    tables: [Fse; 3],
    offsets: [usize; 3],
}

impl State {
    fn literals(
        &mut self,
        input: &mut Input<'_>,
        maximum: usize,
        cx: &mut Context<'_>,
    ) -> Result<Vec<u8>, Error> {
        let first = input.u8()?;
        let kind = first & 3;
        let format = (first >> 2) & 3;
        let (regenerated, compressed, streams) = if kind < 2 {
            let size = match format {
                0 | 2 => usize::from(first >> 3),
                1 => usize::from(first >> 4) | (usize::from(input.u8()?) << 4),
                _ => {
                    usize::from(first >> 4)
                        | (usize::from(input.u8()?) << 4)
                        | (usize::from(input.u8()?) << 12)
                }
            };
            (size, 0, 1)
        } else {
            let (bytes, bits) = match format {
                0 | 1 => (3usize, 10u32),
                2 => (4, 14),
                _ => (5, 18),
            };
            let mut header = u64::from(first);
            for i in 1..bytes {
                header |= u64::from(input.u8()?)
                    .checked_shl(mul(i, 8)? as u32)
                    .ok_or(Error("invalid literals header"))?;
            }
            let mask = (1u64
                .checked_shl(bits)
                .ok_or(Error("invalid literals header"))?)
            .saturating_sub(1);
            (
                ((header >> 4) & mask) as usize,
                ((header >> bits.saturating_add(4)) & mask) as usize,
                if format == 0 { 1 } else { 4 },
            )
        };
        if regenerated > maximum {
            return Err(Error("zstd literals exceed output limit"));
        }
        let mut out = Vec::new();
        match kind {
            0 => append(&mut out, input.take(regenerated)?, maximum, cx)?,
            1 => repeat(&mut out, input.u8()?, regenerated, maximum, cx)?,
            _ => {
                let mut encoded = Input::new(input.take(compressed)?);
                if kind == 2 {
                    self.huffman = Huffman::read(&mut encoded, cx)?;
                }
                if streams == 1 {
                    self.huffman
                        .decode(encoded.bytes, regenerated, &mut out, cx)?;
                } else {
                    let sizes = [
                        usize::from(encoded.u16()?),
                        usize::from(encoded.u16()?),
                        usize::from(encoded.u16()?),
                    ];
                    let each = add(regenerated, 3)? / 4;
                    let last = regenerated
                        .checked_sub(mul(each, 3)?)
                        .ok_or(Error("invalid Huffman stream lengths"))?;
                    for size in sizes {
                        self.huffman
                            .decode(encoded.take(size)?, each, &mut out, cx)?;
                    }
                    self.huffman.decode(encoded.bytes, last, &mut out, cx)?;
                }
            }
        }
        Ok(out)
    }

    fn block(
        &mut self,
        bytes: &[u8],
        out: &mut Vec<u8>,
        limit: usize,
        window: usize,
        cx: &mut Context<'_>,
    ) -> Result<(), Error> {
        let mut input = Input::new(bytes);
        let literals = self.literals(&mut input, limit.saturating_sub(out.len()), cx)?;
        let mut literals = Input::new(&literals);
        let first = input.u8()?;
        let count = match first {
            0..=127 => usize::from(first),
            128..=254 => add(
                usize::from(first).saturating_sub(128) << 8,
                usize::from(input.u8()?),
            )?,
            _ => add(usize::from(input.u16()?), 0x7f00)?,
        };
        if count == 0 {
            input.end()?;
            return append(out, literals.bytes, limit, cx);
        }
        if mul(count, 3)? > limit.saturating_sub(out.len()) {
            return Err(Error("zstd sequences exceed output limit"));
        }
        let modes = input.u8()?;
        if modes & 3 != 0 {
            return Err(Error("nonzero sequence reserved bits"));
        }
        for (i, mode, max_symbol, max_log) in [
            (0, modes >> 6, 35, 9),
            (1, (modes >> 4) & 3, 31, 8),
            (2, (modes >> 2) & 3, 52, 9),
        ] {
            let table = at_mut(&mut self.tables, i)?;
            match mode {
                0 => *table = predefined(i, cx)?,
                1 => {
                    let symbol = input.u8()?;
                    if usize::from(symbol) > max_symbol {
                        return Err(Error("invalid RLE sequence code"));
                    }
                    *table = Fse::rle(symbol, cx)?;
                }
                2 => *table = Fse::read(&mut input, max_symbol, max_log, cx)?,
                _ if table.entries.is_empty() => {
                    return Err(Error("missing FSE table for repeat mode"));
                }
                _ => {}
            }
        }
        let mut stream = Reverse::new(input.bytes)?;
        let [ll_table, of_table, ml_table] = &self.tables;
        let mut ll_state = stream.read(ll_table.log)?;
        let mut of_state = stream.read(of_table.log)?;
        let mut ml_state = stream.read(ml_table.log)?;
        for sequence in 0..count {
            let ll_code = ll_table.entry(ll_state)?.symbol;
            let of_code = of_table.entry(of_state)?.symbol;
            let ml_code = ml_table.entry(ml_state)?.symbol;
            let offset_value = add(power(u32::from(of_code))?, stream.read(u32::from(of_code))?)?;
            let match_length = decode_length(ml_code, true, &mut stream)?;
            let literal_length = decode_length(ll_code, false, &mut stream)?;
            let [r1, r2, r3] = self.offsets;
            let (offset, history) = if offset_value > 3 {
                let offset = offset_value.checked_sub(3).ok_or(Error("invalid offset"))?;
                (offset, [offset, r1, r2])
            } else {
                let code = add(offset_value, usize::from(literal_length == 0))?;
                match code {
                    1 => (r1, [r1, r2, r3]),
                    2 => (r2, [r2, r1, r3]),
                    3 => (r3, [r3, r1, r2]),
                    4 => {
                        let offset = r1.checked_sub(1).ok_or(Error("invalid repeat offset"))?;
                        (offset, [offset, r1, r2])
                    }
                    _ => return Err(Error("invalid repeat offset")),
                }
            };
            if offset > window {
                return Err(Error("zstd back-reference exceeds window"));
            }
            append(out, literals.take(literal_length)?, limit, cx)?;
            backref(out, offset, match_length, limit, cx)?;
            self.offsets = history;
            if add(sequence, 1)? != count {
                ll_state = ll_table.advance(ll_state, &mut stream)?;
                ml_state = ml_table.advance(ml_state, &mut stream)?;
                of_state = of_table.advance(of_state, &mut stream)?;
            }
        }
        stream.end()?;
        append(out, literals.bytes, limit, cx)
    }
}

fn decode_length(code: u8, is_match: bool, stream: &mut Reverse<'_>) -> Result<usize, Error> {
    let code = usize::from(code);
    let (base, bits) = if is_match {
        match code {
            0..=31 => (add(code, 3)?, 0),
            32..=35 => (add(35, mul(code.saturating_sub(32), 2)?)?, 1),
            36..=37 => (add(43, mul(code.saturating_sub(36), 4)?)?, 2),
            38..=39 => (add(51, mul(code.saturating_sub(38), 8)?)?, 3),
            40..=41 => (add(67, mul(code.saturating_sub(40), 16)?)?, 4),
            42 => (99, 5),
            43..=52 => {
                let bits = code.saturating_sub(36) as u32;
                (add(power(bits)?, 3)?, bits)
            }
            _ => return Err(Error("invalid match length code")),
        }
    } else {
        match code {
            0..=15 => (code, 0),
            16..=19 => (add(16, mul(code.saturating_sub(16), 2)?)?, 1),
            20..=21 => (add(24, mul(code.saturating_sub(20), 4)?)?, 2),
            22..=23 => (add(32, mul(code.saturating_sub(22), 8)?)?, 3),
            24 => (48, 4),
            25..=35 => {
                let bits = code.saturating_sub(19) as u32;
                (power(bits)?, bits)
            }
            _ => return Err(Error("invalid literal length code")),
        }
    };
    add(base, stream.read(bits)?)
}

fn predefined(kind: usize, cx: &mut Context<'_>) -> Result<Fse, Error> {
    let mut counts = [0i16; 53];
    let (len, log) = match kind {
        0 => (36, 6),
        1 => (29, 5),
        _ => (53, 6),
    };
    for (i, value) in counts.iter_mut().enumerate().take(len) {
        *value = match kind {
            0 => match i {
                0 => 4,
                1 | 25 => 3,
                2..=12 | 16..=24 | 26 => 2,
                32..=35 => -1,
                _ => 1,
            },
            1 => match i {
                6..=8 => 2,
                24..=28 => -1,
                _ => 1,
            },
            _ => match i {
                1 => 4,
                2 => 3,
                3..=8 => 2,
                46..=52 => -1,
                _ => 1,
            },
        };
    }
    Fse::build(
        counts.get(..len).ok_or(Error("invalid predefined table"))?,
        log,
        cx,
    )
}
