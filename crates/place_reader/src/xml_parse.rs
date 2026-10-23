use crate::{
    Error,
    input::{Context, Map, add, at_mut},
};

#[derive(Debug)]
pub(crate) struct Element {
    pub name: String,
    pub attributes: Vec<(String, String)>,
    pub text: String,
    pub children: Vec<usize>,
}

impl Element {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(key, _)| local(key) == name)
            .map(|(_, value)| value.as_str())
    }
}

pub(crate) fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

fn xml_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}')
}

fn name_start(c: char) -> bool {
    matches!(c, ':' | '_' | 'A'..='Z' | 'a'..='z' | '\u{c0}'..='\u{d6}' | '\u{d8}'..='\u{f6}'
        | '\u{f8}'..='\u{2ff}' | '\u{370}'..='\u{37d}' | '\u{37f}'..='\u{1fff}'
        | '\u{200c}'..='\u{200d}' | '\u{2070}'..='\u{218f}' | '\u{2c00}'..='\u{2fef}'
        | '\u{3001}'..='\u{d7ff}' | '\u{f900}'..='\u{fdcf}' | '\u{fdf0}'..='\u{fffd}'
        | '\u{10000}'..='\u{effff}')
}

fn name_char(c: char) -> bool {
    name_start(c)
        || matches!(c, '-' | '.' | '0'..='9' | '\u{b7}' | '\u{300}'..='\u{36f}' | '\u{203f}'..='\u{2040}')
}

fn append(out: &mut Vec<u8>, text: &str, cx: &mut Context<'_>) -> Result<(), Error> {
    cx.string_len(add(out.len(), text.len())?)?;
    cx.reserve(out, text.len())?;
    out.extend_from_slice(text.as_bytes());
    Ok(())
}

fn decoded(
    text: &str,
    entities: bool,
    attribute: bool,
    cx: &mut Context<'_>,
) -> Result<String, Error> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(mut ch) = chars.next() {
        if ch == '&' && entities {
            let mut entity = [0u8; 32];
            let mut len = 0;
            loop {
                let next = chars.next().ok_or(Error("unterminated XML entity"))?;
                if next == ';' {
                    break;
                }
                if !next.is_ascii() {
                    return Err(Error("invalid XML entity"));
                }
                *entity.get_mut(len).ok_or(Error("invalid XML entity"))? = next as u8;
                len = add(len, 1)?;
            }
            let token = std::str::from_utf8(entity.get(..len).ok_or(Error("invalid XML entity"))?)
                .map_err(|_| Error("invalid XML entity"))?;
            ch = match token {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                _ => {
                    let (digits, radix) = if let Some(hex) = token.strip_prefix("#x") {
                        (hex, 16)
                    } else if let Some(dec) = token.strip_prefix('#') {
                        (dec, 10)
                    } else {
                        return Err(Error("unknown XML entity"));
                    };
                    if digits.is_empty() || !digits.chars().all(|c| c.is_digit(radix)) {
                        return Err(Error("invalid XML character reference"));
                    }
                    char::from_u32(
                        u32::from_str_radix(digits, radix)
                            .map_err(|_| Error("invalid XML character reference"))?,
                    )
                    .ok_or(Error("invalid XML character reference"))?
                }
            };
        } else if ch == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            ch = if attribute { ' ' } else { '\n' };
        } else if attribute && matches!(ch, '\n' | '\t') {
            ch = ' ';
        }
        if !xml_char(ch) {
            return Err(Error("invalid XML character"));
        }
        let mut buf = [0; 4];
        append(&mut out, ch.encode_utf8(&mut buf), cx)?;
    }
    String::from_utf8(out).map_err(|_| Error("invalid XML UTF-8"))
}

struct Source<'a> {
    text: &'a str,
}

impl<'a> Source<'a> {
    fn consume(&mut self, n: usize) -> Result<&'a str, Error> {
        let (head, tail) = self
            .text
            .split_at_checked(n)
            .ok_or(Error("invalid XML boundary"))?;
        self.text = tail;
        Ok(head)
    }
    fn space(&mut self) -> bool {
        let before = self.text.len();
        self.text = self.text.trim_start_matches([' ', '\t', '\r', '\n']);
        before != self.text.len()
    }
    fn name(&mut self) -> Result<&'a str, Error> {
        let end = self
            .text
            .find(|c: char| !name_char(c))
            .unwrap_or(self.text.len());
        let name = self.consume(end)?;
        if !name.starts_with(name_start) {
            return Err(Error("invalid XML name"));
        }
        Ok(name)
    }
    fn until(&mut self, end: &str) -> Result<&'a str, Error> {
        let n = self
            .text
            .find(end)
            .ok_or(Error("unterminated XML construct"))?;
        let value = self.consume(n)?;
        self.consume(end.len())?;
        Ok(value)
    }
}

pub(crate) fn parse(bytes: &[u8], cx: &mut Context<'_>) -> Result<Vec<Element>, Error> {
    let utf16 = if bytes.starts_with(&[255, 254]) || bytes.starts_with(&[b'<', 0]) {
        Some(true)
    } else if bytes.starts_with(&[254, 255]) || bytes.starts_with(&[0, b'<']) {
        Some(false)
    } else {
        None
    };
    let normalized;
    let bytes = if let Some(little) = utf16 {
        let (units, remainder) = bytes.as_chunks::<2>();
        if !remainder.is_empty() {
            return Err(Error("truncated XML UTF-16"));
        }
        let units = units.iter().map(|pair| {
            if little {
                u16::from_le_bytes(*pair)
            } else {
                u16::from_be_bytes(*pair)
            }
        });
        let mut output = Vec::new();
        for ch in char::decode_utf16(units) {
            let ch = ch.map_err(|_| Error("invalid XML UTF-16"))?;
            let mut buf = [0; 4];
            let text = ch.encode_utf8(&mut buf);
            cx.reserve(&mut output, text.len())?;
            output.extend_from_slice(text.as_bytes());
        }
        normalized = output;
        normalized.as_slice()
    } else {
        bytes
    };
    let text = std::str::from_utf8(bytes).map_err(|_| Error("invalid XML UTF-8"))?;
    if !text.chars().all(xml_char) {
        return Err(Error("invalid XML character"));
    }
    let mut src = Source {
        text: text.strip_prefix('\u{feff}').unwrap_or(text),
    };
    let mut elements: Vec<Element> = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    let mut declaration_allowed = true;
    while !src.text.is_empty() {
        if src.text.starts_with("<!--") {
            src.consume(4)?;
            let body = src.until("-->")?;
            if body.contains("--") || body.ends_with('-') {
                return Err(Error("invalid XML comment"));
            }
        } else if src.text.starts_with("<?") {
            src.consume(2)?;
            let target = src.name()?;
            if target.eq_ignore_ascii_case("xml") {
                if target != "xml" || !declaration_allowed {
                    return Err(Error("misplaced XML declaration"));
                }
                let attrs = attributes(&mut src, true, cx)?;
                if !attrs
                    .first()
                    .is_some_and(|(k, v)| k == "version" && v == "1.0")
                {
                    return Err(Error("invalid XML declaration"));
                }
                let mut standalone = false;
                for (key, value) in attrs.iter().skip(1) {
                    match key.as_str() {
                        "encoding" if !standalone => {}
                        "standalone" if value == "yes" || value == "no" => standalone = true,
                        _ => return Err(Error("invalid XML declaration")),
                    }
                }
                let encoding_matches = |value: &str| match utf16 {
                    Some(little) => {
                        value.eq_ignore_ascii_case("utf-16")
                            || value.eq_ignore_ascii_case(if little {
                                "utf-16le"
                            } else {
                                "utf-16be"
                            })
                    }
                    None => value.eq_ignore_ascii_case("utf-8"),
                };
                if attrs
                    .iter()
                    .any(|(k, v)| k == "encoding" && !encoding_matches(v))
                {
                    return Err(Error("unsupported XML encoding"));
                }
                src.consume(2)?;
            } else {
                if !src.text.starts_with("?>") && !src.space() {
                    return Err(Error("invalid processing instruction"));
                }
                src.until("?>")?;
            }
        } else if src.text.starts_with("<![CDATA[") {
            src.consume(9)?;
            let raw = src.until("]]>")?;
            let id = *stack.last().ok_or(Error("CDATA outside XML root"))?;
            add_text(at_mut(&mut elements, id)?, raw, false, cx)?;
        } else if src.text.starts_with("<!") {
            return Err(Error("DOCTYPE and markup declarations are forbidden"));
        } else if src.text.starts_with("</") {
            src.consume(2)?;
            let name = src.name()?;
            src.space();
            if src.consume(1)? != ">" {
                return Err(Error("invalid XML closing element"));
            }
            let id = stack.pop().ok_or(Error("unexpected XML closing element"))?;
            if at_mut(&mut elements, id)?.name != name {
                return Err(Error("mismatched XML element"));
            }
        } else if src.text.starts_with('<') {
            if stack.is_empty() && !elements.is_empty() {
                return Err(Error("multiple XML roots"));
            }
            if stack.len() >= cx.limits.max_depth {
                return Err(Error("nesting depth limit exceeded"));
            }
            src.consume(1)?;
            let name = cx.string(src.name()?)?;
            let attrs = attributes(&mut src, false, cx)?;
            let empty = src.text.starts_with("/>");
            src.consume(if empty { 2 } else { 1 })?;
            let id = elements.len();
            if let Some(parent) = stack.last() {
                cx.push(&mut at_mut(&mut elements, *parent)?.children, id)?;
            }
            cx.push(
                &mut elements,
                Element {
                    name,
                    attributes: attrs,
                    text: String::new(),
                    children: Vec::new(),
                },
            )?;
            if !empty {
                cx.push(&mut stack, id)?;
            }
        } else {
            let n = src.text.find('<').unwrap_or(src.text.len());
            let raw = src.consume(n)?;
            if raw.contains("]]>") {
                return Err(Error("CDATA terminator in XML text"));
            }
            if let Some(id) = stack.last() {
                add_text(at_mut(&mut elements, *id)?, raw, true, cx)?;
            } else if !raw.trim_matches([' ', '\t', '\r', '\n']).is_empty() {
                return Err(Error("text outside XML root"));
            }
        }
        declaration_allowed = false;
    }
    if !stack.is_empty() || elements.is_empty() {
        return Err(Error("truncated XML document"));
    }
    Ok(elements)
}

fn attributes(
    src: &mut Source<'_>,
    declaration: bool,
    cx: &mut Context<'_>,
) -> Result<Vec<(String, String)>, Error> {
    let mut attrs = Vec::new();
    let mut names = Map::default();
    loop {
        let separated = src.space();
        if (declaration && src.text.starts_with("?>"))
            || (!declaration && (src.text.starts_with('>') || src.text.starts_with("/>")))
        {
            break;
        }
        if !separated {
            return Err(Error("XML attributes must be separated"));
        }
        let raw_key = src.name()?;
        if cx.insert(&mut names, raw_key, ())?.is_some() {
            return Err(Error("duplicate XML attribute"));
        }
        let key = cx.string(raw_key)?;
        src.space();
        if src.consume(1)? != "=" {
            return Err(Error("invalid XML attribute"));
        }
        src.space();
        let quote = src.consume(1)?;
        if quote != "'" && quote != "\"" {
            return Err(Error("unquoted XML attribute"));
        }
        let raw = src.until(quote)?;
        if declaration && raw.contains('&') {
            return Err(Error("entity in XML declaration"));
        }
        if raw.contains('<') {
            return Err(Error("less-than in XML attribute"));
        }
        let value = decoded(raw, true, true, cx)?;
        cx.push(&mut attrs, (key, value))?;
    }
    Ok(attrs)
}

fn add_text(
    element: &mut Element,
    raw: &str,
    entities: bool,
    cx: &mut Context<'_>,
) -> Result<(), Error> {
    let text = decoded(raw, entities, false, cx)?;
    if entities && text.chars().all(|c| matches!(c, ' ' | '\t' | '\r' | '\n')) {
        return Ok(());
    }
    let mut bytes = std::mem::take(&mut element.text).into_bytes();
    append(&mut bytes, &text, cx)?;
    element.text = String::from_utf8(bytes).map_err(|_| Error("invalid XML UTF-8"))?;
    Ok(())
}
