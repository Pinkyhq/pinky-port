use crate::{
    Error,
    input::{add, at, mul},
};

pub(super) fn power(bits: u32) -> Result<usize, Error> {
    1usize.checked_shl(bits).ok_or(Error("invalid bit count"))
}

fn field(bytes: &[u8], start: usize, bits: u32) -> Result<usize, Error> {
    if bits > 32 {
        return Err(Error("invalid bit count"));
    }
    let mut value = 0usize;
    for shift in 0..bits {
        let pos = add(start, shift as usize)?;
        let bit = (*at(bytes, pos / 8)? >> (pos % 8)) & 1;
        value |= usize::from(bit)
            .checked_shl(shift)
            .ok_or(Error("invalid bit count"))?;
    }
    Ok(value)
}

pub(super) struct Forward<'a> {
    pub bytes: &'a [u8],
    pub position: usize,
}

impl Forward<'_> {
    pub fn read(&mut self, bits: u32) -> Result<usize, Error> {
        let value = field(self.bytes, self.position, bits)?;
        self.position = add(self.position, bits as usize)?;
        Ok(value)
    }
}

pub(super) struct Reverse<'a> {
    bytes: &'a [u8],
    pub remaining: usize,
}

impl<'a> Reverse<'a> {
    pub fn new(bytes: &'a [u8]) -> Result<Self, Error> {
        let last = *bytes.last().ok_or(Error("empty entropy bitstream"))?;
        if last == 0 {
            return Err(Error("missing entropy end marker"));
        }
        let remaining = add(
            mul(bytes.len().saturating_sub(1), 8)?,
            last.ilog2() as usize,
        )?;
        Ok(Self { bytes, remaining })
    }
    pub fn read(&mut self, bits: u32) -> Result<usize, Error> {
        let start = self
            .remaining
            .checked_sub(bits as usize)
            .ok_or(Error("truncated entropy bitstream"))?;
        let value = field(self.bytes, start, bits)?;
        self.remaining = start;
        Ok(value)
    }
    pub fn peek_padded(&self, bits: u32) -> Result<usize, Error> {
        let available = (bits as usize).min(self.remaining);
        let value = field(
            self.bytes,
            self.remaining.saturating_sub(available),
            available as u32,
        )?;
        value
            .checked_shl(bits.saturating_sub(available as u32))
            .ok_or(Error("invalid bit count"))
    }
    pub fn end(&self) -> Result<(), Error> {
        if self.remaining == 0 {
            Ok(())
        } else {
            Err(Error("unconsumed entropy bits"))
        }
    }
}
