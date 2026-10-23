use crate::{
    Error,
    bounded::{Budget, Buf, Map},
};

pub(crate) fn sanitize(name: &str, cx: &Budget) -> Result<String, Error> {
    let mut b = Buf::new(cx);
    for c in name.chars() {
        let c = if c.is_control() || "<>:\"/\\|?*".contains(c) {
            '_'
        } else {
            c
        };
        if b.data.len().saturating_add(c.len_utf8()) > 100 {
            break;
        }
        b.text(c.encode_utf8(&mut [0; 4]))?;
    }
    let mut s = b.string()?;
    while s.ends_with(['.', ' ']) {
        s.pop();
        s.push('_');
        // Replace all trailing dots and spaces, including those before an underscore.
        let mut bytes = s.into_bytes();
        for byte in bytes.iter_mut().rev().skip(1) {
            if matches!(*byte, b'.' | b' ') {
                *byte = b'_';
            } else {
                break;
            }
        }
        s = String::from_utf8(bytes).map_err(|_| Error("invalid name"))?;
    }
    if s.is_empty() {
        s = cx.string("_")?;
    }
    let stem = s.split('.').next().unwrap_or("").trim_end_matches(' ');
    let device = ["CON", "PRN", "AUX", "NUL", "CLOCK$", "CONIN$", "CONOUT$"]
        .iter()
        .any(|n| stem.eq_ignore_ascii_case(n))
        || ["COM", "LPT"].iter().any(|p| {
            stem.get(..3).is_some_and(|s| s.eq_ignore_ascii_case(p))
                && stem.get(3..).is_some_and(|s| {
                    matches!(
                        s,
                        "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                    )
                })
        });
    if device {
        s = cx.string("_")?;
    }
    Ok(s)
}

pub(crate) fn folded(s: &str, cx: &Budget) -> Result<String, Error> {
    let mut b = Buf::new(cx);
    for c in s.chars().flat_map(char::to_lowercase) {
        b.text(c.encode_utf8(&mut [0; 4]))?;
    }
    b.string()
}

pub(crate) fn unique(
    parent: &str,
    name: &str,
    extension: &str,
    used: &mut Map<String, usize>,
    cx: &Budget,
) -> Result<String, Error> {
    let base = sanitize(name, cx)?;
    let mut count = 1usize;
    loop {
        let mut b = Buf::new(cx);
        b.text(parent)?;
        b.text("/")?;
        b.text(&base)?;
        if count > 1 {
            b.display(format_args!(" ({count})"))?;
        }
        b.text(extension)?;
        let path = b.string()?;
        let key = folded(&path, cx)?;
        if !used.contains_key(&key) {
            cx.insert(used, key, 1)?;
            return Ok(path);
        }
        // Remember the next suffix to avoid quadratic work for duplicate siblings.
        let next = used
            .get(&key)
            .copied()
            .unwrap_or(1)
            .max(count)
            .saturating_add(1);
        cx.insert(used, key, next)?;
        count = next;
    }
}
