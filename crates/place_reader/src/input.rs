use crate::{Error, Limits};

pub(crate) type Map<K, V> =
    std::collections::HashMap<K, V, std::hash::BuildHasherDefault<std::hash::DefaultHasher>>;

pub(crate) fn add(a: usize, b: usize) -> Result<usize, Error> {
    a.checked_add(b).ok_or(Error("length overflow"))
}

pub(crate) fn mul(a: usize, b: usize) -> Result<usize, Error> {
    a.checked_mul(b).ok_or(Error("length overflow"))
}

pub(crate) fn at<T>(values: &[T], i: usize) -> Result<&T, Error> {
    values.get(i).ok_or(Error("invalid index"))
}

pub(crate) fn at_mut<T>(values: &mut [T], i: usize) -> Result<&mut T, Error> {
    values.get_mut(i).ok_or(Error("invalid index"))
}

pub(crate) struct Context<'a> {
    pub limits: &'a Limits,
    pub decimal_bytes: bool,
    allocation_left: usize,
}

impl<'a> Context<'a> {
    pub fn new(limits: &'a Limits) -> Self {
        Self {
            limits,
            decimal_bytes: false,
            allocation_left: limits.max_total_decoded_bytes,
        }
    }

    // Cumulative allocation also bounds expansion from repeated strings and names.
    pub fn charge(&mut self, bytes: usize) -> Result<(), Error> {
        self.allocation_left = self
            .allocation_left
            .checked_sub(bytes)
            .ok_or(Error("allocation budget exceeded"))?;
        Ok(())
    }

    pub fn insert<K: std::hash::Hash + Eq, V>(
        &mut self,
        map: &mut Map<K, V>,
        key: K,
        value: V,
    ) -> Result<Option<V>, Error> {
        if !map.contains_key(&key) && map.len() == map.capacity() {
            self.charge(mul(
                add(map.capacity(), 4)?,
                add(std::mem::size_of::<(K, V)>(), 16)?,
            )?)?;
            map.try_reserve(1).map_err(|_| Error("allocation failed"))?;
        }
        Ok(map.insert(key, value))
    }

    pub fn reserve<T>(&mut self, v: &mut Vec<T>, additional: usize) -> Result<(), Error> {
        let needed = add(v.len(), additional)?;
        if needed > v.capacity() {
            let capacity = needed.max(v.capacity().saturating_mul(2)).max(4);
            self.charge(mul(
                capacity.saturating_sub(v.capacity()),
                std::mem::size_of::<T>(),
            )?)?;
            v.try_reserve_exact(capacity.saturating_sub(v.len()))
                .map_err(|_| Error("allocation failed"))?;
        }
        Ok(())
    }

    pub fn push<T>(&mut self, v: &mut Vec<T>, item: T) -> Result<(), Error> {
        self.reserve(v, 1)?;
        v.push(item);
        Ok(())
    }

    pub fn copy(&mut self, bytes: &[u8]) -> Result<Vec<u8>, Error> {
        let mut out = Vec::new();
        self.reserve(&mut out, bytes.len())?;
        out.extend_from_slice(bytes);
        Ok(out)
    }

    pub fn string(&mut self, value: &str) -> Result<String, Error> {
        self.string_len(value.len())?;
        String::from_utf8(self.copy(value.as_bytes())?).map_err(|_| Error("invalid UTF-8"))
    }

    pub fn string_len(&self, len: usize) -> Result<(), Error> {
        if len > self.limits.max_string_bytes {
            Err(Error("string size limit exceeded"))
        } else {
            Ok(())
        }
    }
}

pub(crate) struct Input<'a> {
    pub bytes: &'a [u8],
}

impl<'a> Input<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { bytes }
    }
    pub fn take(&mut self, n: usize) -> Result<&'a [u8], Error> {
        let (head, tail) = self
            .bytes
            .split_at_checked(n)
            .ok_or(Error("truncated input"))?;
        self.bytes = tail;
        Ok(head)
    }
    pub fn count(&self, n: usize, width: usize) -> Result<(), Error> {
        if mul(n, width)? > self.bytes.len() {
            Err(Error("count exceeds remaining bytes"))
        } else {
            Ok(())
        }
    }
    pub fn array<const N: usize>(&mut self) -> Result<[u8; N], Error> {
        self.take(N)?
            .try_into()
            .map_err(|_| Error("truncated input"))
    }
    pub fn u8(&mut self) -> Result<u8, Error> {
        Ok(u8::from_le_bytes(self.array()?))
    }
    pub fn u16(&mut self) -> Result<u16, Error> {
        Ok(u16::from_le_bytes(self.array()?))
    }
    pub fn i16(&mut self) -> Result<i16, Error> {
        Ok(i16::from_le_bytes(self.array()?))
    }
    pub fn u32(&mut self) -> Result<u32, Error> {
        Ok(u32::from_le_bytes(self.array()?))
    }
    pub fn i32(&mut self) -> Result<i32, Error> {
        Ok(i32::from_le_bytes(self.array()?))
    }
    pub fn u64(&mut self) -> Result<u64, Error> {
        Ok(u64::from_le_bytes(self.array()?))
    }
    pub fn f32(&mut self) -> Result<f32, Error> {
        Ok(f32::from_le_bytes(self.array()?))
    }
    pub fn f64(&mut self) -> Result<f64, Error> {
        Ok(f64::from_le_bytes(self.array()?))
    }
    pub fn len(&mut self) -> Result<usize, Error> {
        usize::try_from(self.u32()?).map_err(|_| Error("length overflow"))
    }
    pub fn blob(&mut self, cx: &Context<'_>) -> Result<&'a [u8], Error> {
        let len = self.len()?;
        cx.string_len(len)?;
        self.take(len)
    }
    pub fn string(&mut self, cx: &mut Context<'_>) -> Result<String, Error> {
        let s = std::str::from_utf8(self.blob(cx)?).map_err(|_| Error("invalid UTF-8"))?;
        cx.string(s)
    }
    pub fn end(&self) -> Result<(), Error> {
        if self.bytes.is_empty() {
            Ok(())
        } else {
            Err(Error("unexpected trailing bytes"))
        }
    }
}
