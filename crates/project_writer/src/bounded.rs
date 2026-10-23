use crate::Error;
use std::{cell::Cell, fmt};

pub(crate) type Map<K, V> = std::collections::HashMap<K, V>;

pub(crate) fn add(a: usize, b: usize) -> Result<usize, Error> {
    a.checked_add(b).ok_or(Error("size overflow"))
}

pub(crate) struct Budget {
    left: Cell<usize>,
}
impl Budget {
    pub fn new(limit: usize) -> Self {
        Self {
            left: Cell::new(limit),
        }
    }
    pub fn charge(&self, n: usize) -> Result<(), Error> {
        self.left.set(
            self.left
                .get()
                .checked_sub(n)
                .ok_or(Error("conversion size limit exceeded"))?,
        );
        Ok(())
    }
    pub fn reserve<T>(&self, v: &mut Vec<T>, n: usize) -> Result<(), Error> {
        let needed = add(v.len(), n)?;
        if needed > v.capacity() {
            let cap = needed.max(v.capacity().saturating_mul(2)).max(8);
            self.charge(
                cap.saturating_sub(v.capacity())
                    .checked_mul(std::mem::size_of::<T>())
                    .ok_or(Error("size overflow"))?,
            )?;
            v.try_reserve_exact(cap.saturating_sub(v.len()))
                .map_err(|_| Error("allocation failed"))?;
        }
        Ok(())
    }
    pub fn push<T>(&self, v: &mut Vec<T>, item: T) -> Result<(), Error> {
        self.reserve(v, 1)?;
        v.push(item);
        Ok(())
    }
    pub fn insert<K: std::hash::Hash + Eq, V>(
        &self,
        m: &mut Map<K, V>,
        k: K,
        v: V,
    ) -> Result<(), Error> {
        if !m.contains_key(&k) && m.len() == m.capacity() {
            self.charge(
                add(m.capacity(), 4)?
                    .checked_mul(add(std::mem::size_of::<(K, V)>(), 16)?)
                    .ok_or(Error("size overflow"))?,
            )?;
            m.try_reserve(1).map_err(|_| Error("allocation failed"))?;
        }
        m.insert(k, v);
        Ok(())
    }
    pub fn string(&self, text: &str) -> Result<String, Error> {
        let mut b = Buf::new(self);
        b.text(text)?;
        b.string()
    }
}

pub(crate) struct Buf<'a> {
    pub cx: &'a Budget,
    pub data: Vec<u8>,
}
impl<'a> Buf<'a> {
    pub fn new(cx: &'a Budget) -> Self {
        Self {
            cx,
            data: Vec::new(),
        }
    }
    pub fn bytes(&mut self, bytes: &[u8]) -> Result<(), Error> {
        self.cx.reserve(&mut self.data, bytes.len())?;
        self.data.extend_from_slice(bytes);
        Ok(())
    }
    pub fn text(&mut self, s: &str) -> Result<(), Error> {
        self.bytes(s.as_bytes())
    }
    pub fn string(self) -> Result<String, Error> {
        String::from_utf8(self.data).map_err(|_| Error("invalid UTF-8"))
    }
    pub fn display(&mut self, args: fmt::Arguments<'_>) -> Result<(), Error> {
        fmt::write(self, args).map_err(|_| Error("conversion size limit exceeded"))
    }
}
impl fmt::Write for Buf<'_> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.text(s).map_err(|_| fmt::Error)
    }
}

pub(crate) fn escaped(out: &mut Buf<'_>, s: &str) -> Result<(), Error> {
    for c in s.chars() {
        if c.is_control()
            || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        {
            out.display(format_args!("\\u{{{:x}}}", u32::from(c)))?;
        } else if c == '\\' {
            out.text("\\\\")?;
        } else {
            out.text(c.encode_utf8(&mut [0; 4]))?;
        }
    }
    Ok(())
}
