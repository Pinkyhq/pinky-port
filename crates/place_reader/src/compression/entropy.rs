use super::bits::{Forward, Reverse, power};
use crate::{
    Error,
    input::{Context, Input, add, at, at_mut},
};

#[derive(Clone, Copy, Default)]
pub(super) struct Entry {
    pub symbol: u8,
    pub bits: u32,
    pub base: usize,
}

#[derive(Default)]
pub(super) struct Fse {
    pub log: u32,
    pub entries: Vec<Entry>,
}

impl Fse {
    pub fn entry(&self, state: usize) -> Result<Entry, Error> {
        Ok(*at(&self.entries, state)?)
    }
    pub fn advance(&self, state: usize, stream: &mut Reverse<'_>) -> Result<usize, Error> {
        let entry = self.entry(state)?;
        add(entry.base, stream.read(entry.bits)?)
    }
    pub fn rle(symbol: u8, cx: &mut Context<'_>) -> Result<Self, Error> {
        let mut entries = Vec::new();
        cx.push(
            &mut entries,
            Entry {
                symbol,
                bits: 0,
                base: 0,
            },
        )?;
        Ok(Self { log: 0, entries })
    }
    pub fn build(counts: &[i16], log: u32, cx: &mut Context<'_>) -> Result<Self, Error> {
        if !(5..=9).contains(&log) || counts.len() > 256 {
            return Err(Error("invalid FSE table"));
        }
        let size = power(log)?;
        let mut sum = 0usize;
        for &count in counts {
            if count < -1 {
                return Err(Error("invalid FSE probability"));
            }
            sum = add(sum, usize::from(count.unsigned_abs()))?;
        }
        if sum != size || counts.iter().filter(|&&c| c != 0).count() < 2 {
            return Err(Error("invalid FSE probability sum"));
        }
        let mut entries = Vec::new();
        cx.reserve(&mut entries, size)?;
        entries.resize(size, Entry::default());
        let mut high = size;
        let mut next = [0usize; 256];
        for (symbol, &count) in counts.iter().enumerate() {
            if count == -1 {
                high = high
                    .checked_sub(1)
                    .ok_or(Error("invalid FSE distribution"))?;
                at_mut(&mut entries, high)?.symbol = symbol as u8;
                *at_mut(&mut next, symbol)? = 1;
            } else {
                *at_mut(&mut next, symbol)? = count as usize;
            }
        }
        let step = add(add(size >> 1, size >> 3)?, 3)?;
        let mask = size.checked_sub(1).ok_or(Error("invalid FSE table"))?;
        let mut position = 0;
        for (symbol, &count) in counts.iter().enumerate() {
            for _ in 0..count.max(0) {
                at_mut(&mut entries, position)?.symbol = symbol as u8;
                position = add(position, step)? & mask;
                let mut skipped = 0usize;
                while position >= high {
                    position = add(position, step)? & mask;
                    skipped = add(skipped, 1)?;
                    if skipped > size {
                        return Err(Error("invalid FSE spread"));
                    }
                }
            }
        }
        if position != 0 {
            return Err(Error("invalid FSE spread"));
        }
        for entry in &mut entries {
            let counter = at_mut(&mut next, usize::from(entry.symbol))?;
            let log_counter = counter.checked_ilog2().ok_or(Error("invalid FSE state"))?;
            entry.bits = log
                .checked_sub(log_counter)
                .ok_or(Error("invalid FSE state"))?;
            entry.base = counter
                .checked_shl(entry.bits)
                .and_then(|v| v.checked_sub(size))
                .ok_or(Error("invalid FSE state"))?;
            *counter = add(*counter, 1)?;
        }
        Ok(Self { log, entries })
    }
    pub fn read(
        input: &mut Input<'_>,
        max_symbol: usize,
        max_log: u32,
        cx: &mut Context<'_>,
    ) -> Result<Self, Error> {
        let mut bits = Forward {
            bytes: input.bytes,
            position: 0,
        };
        let log = (bits.read(4)? as u32)
            .checked_add(5)
            .ok_or(Error("invalid FSE accuracy"))?;
        if log > max_log {
            return Err(Error("FSE accuracy limit exceeded"));
        }
        let mut remaining = power(log)?;
        let mut counts = [0i16; 256];
        let mut symbol = 0usize;
        while remaining != 0 {
            if symbol > max_symbol {
                return Err(Error("too many FSE symbols"));
            }
            let maximum = add(remaining, 1)?;
            let width = maximum
                .ilog2()
                .checked_add(1)
                .ok_or(Error("invalid FSE width"))?;
            let cutoff = power(width)?
                .checked_sub(add(maximum, 1)?)
                .ok_or(Error("invalid FSE width"))?;
            let low = bits.read(width.saturating_sub(1))?;
            let value = if low < cutoff {
                low
            } else {
                let value = low
                    | bits
                        .read(1)?
                        .checked_shl(width.saturating_sub(1))
                        .ok_or(Error("invalid FSE width"))?;
                if value >= power(width.saturating_sub(1))? {
                    value
                        .checked_sub(cutoff)
                        .ok_or(Error("invalid FSE probability"))?
                } else {
                    value
                }
            };
            let probability = i16::try_from(value)
                .map_err(|_| Error("invalid FSE probability"))?
                .checked_sub(1)
                .ok_or(Error("invalid FSE probability"))?;
            remaining = remaining
                .checked_sub(usize::from(probability.unsigned_abs()))
                .ok_or(Error("FSE probability overflow"))?;
            *at_mut(&mut counts, symbol)? = probability;
            symbol = add(symbol, 1)?;
            if probability == 0 {
                loop {
                    let repeat = bits.read(2)?;
                    symbol = add(symbol, repeat)?;
                    if symbol > add(max_symbol, 1)? {
                        return Err(Error("too many FSE zero probabilities"));
                    }
                    if repeat < 3 {
                        break;
                    }
                }
            }
        }
        input.take(add(bits.position, 7)? / 8)?;
        Self::build(
            counts
                .get(..symbol)
                .ok_or(Error("invalid FSE symbol count"))?,
            log,
            cx,
        )
    }
}

#[derive(Clone, Copy, Default)]
struct HuffEntry {
    symbol: u8,
    bits: u32,
}

#[derive(Default)]
pub(super) struct Huffman {
    log: u32,
    entries: Vec<HuffEntry>,
}

impl Huffman {
    pub fn read(input: &mut Input<'_>, cx: &mut Context<'_>) -> Result<Self, Error> {
        let header = input.u8()?;
        let mut weights = [0u8; 256];
        let mut count = 0usize;
        if header >= 128 {
            count = usize::from(header).saturating_sub(127);
            let packed = input.take(add(count, 1)? / 2)?;
            for i in 0..count {
                let byte = *at(packed, i / 2)?;
                *at_mut(&mut weights, i)? = if i % 2 == 0 { byte >> 4 } else { byte & 15 };
            }
        } else {
            let mut compressed = Input::new(input.take(usize::from(header))?);
            let table = Fse::read(&mut compressed, 11, 6, cx)?;
            let mut stream = Reverse::new(compressed.bytes)?;
            let mut states = [stream.read(table.log)?, stream.read(table.log)?];
            let mut turn = 0usize;
            loop {
                let entry = table.entry(*at(&states, turn)?)?;
                if count >= 255 {
                    return Err(Error("too many Huffman weights"));
                }
                *at_mut(&mut weights, count)? = entry.symbol;
                count = add(count, 1)?;
                if entry.bits as usize > stream.remaining {
                    if count >= 255 {
                        return Err(Error("too many Huffman weights"));
                    }
                    *at_mut(&mut weights, count)? = table.entry(*at(&states, turn ^ 1)?)?.symbol;
                    count = add(count, 1)?;
                    break;
                }
                *at_mut(&mut states, turn)? = add(entry.base, stream.read(entry.bits)?)?;
                turn ^= 1;
            }
        }
        let mut sum = 0usize;
        for &weight in weights
            .get(..count)
            .ok_or(Error("invalid Huffman weights"))?
        {
            if weight > 11 {
                return Err(Error("invalid Huffman weight"));
            }
            if weight != 0 {
                sum = add(sum, power(u32::from(weight).saturating_sub(1))?)?;
            }
        }
        let log = sum
            .checked_ilog2()
            .and_then(|v| v.checked_add(1))
            .ok_or(Error("empty Huffman tree"))?;
        if log > 11 {
            return Err(Error("Huffman depth limit exceeded"));
        }
        let size = power(log)?;
        let last = size
            .checked_sub(sum)
            .ok_or(Error("invalid Huffman weight sum"))?;
        if !last.is_power_of_two() {
            return Err(Error("invalid implicit Huffman weight"));
        }
        *at_mut(&mut weights, count)? = last
            .ilog2()
            .checked_add(1)
            .ok_or(Error("invalid Huffman weight"))? as u8;
        count = add(count, 1)?;
        let mut entries = Vec::new();
        cx.reserve(&mut entries, size)?;
        for weight in 1..=log {
            for (symbol, &w) in weights
                .get(..count)
                .ok_or(Error("invalid Huffman weights"))?
                .iter()
                .enumerate()
            {
                if u32::from(w) == weight {
                    let bits = log
                        .checked_add(1)
                        .and_then(|v| v.checked_sub(weight))
                        .ok_or(Error("invalid Huffman code"))?;
                    for _ in 0..power(weight.saturating_sub(1))? {
                        entries.push(HuffEntry {
                            symbol: symbol as u8,
                            bits,
                        });
                    }
                }
            }
        }
        if entries.len() != size {
            return Err(Error("incomplete Huffman tree"));
        }
        Ok(Self { log, entries })
    }

    pub fn decode(
        &self,
        bytes: &[u8],
        count: usize,
        out: &mut Vec<u8>,
        cx: &mut Context<'_>,
    ) -> Result<(), Error> {
        if self.entries.is_empty() {
            return Err(Error("missing Huffman tree for repeat mode"));
        }
        let mut stream = Reverse::new(bytes)?;
        for _ in 0..count {
            let entry = *at(&self.entries, stream.peek_padded(self.log)?)?;
            stream.read(entry.bits)?;
            cx.push(out, entry.symbol)?;
        }
        stream.end()
    }
}
