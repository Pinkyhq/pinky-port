use crate::{
    Error, Script,
    bounded::{Budget, Buf, add},
};

#[derive(Debug)]
pub(crate) struct Finding {
    pub script: usize,
    pub line: usize,
    pub reason: &'static str,
    pub syntax: bool,
}
/// A player-side script setting a character's walk speed or jump power; `value` is the number when it is a
/// plain number.
pub(crate) struct Movement<'a> {
    pub script: usize,
    pub line: usize,
    pub property: &'static str,
    pub value: Option<&'a str>,
}
pub(crate) struct Analysis<'a> {
    pub findings: Vec<Finding>,
    pub ids: Vec<(usize, &'a str)>,
    pub movement: Vec<Movement<'a>>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Word,
    Number,
    String,
    Symbol,
    Backtick,
}
#[derive(Clone, Copy)]
struct Token<'a> {
    text: &'a [u8],
    line: usize,
    kind: Kind,
}

fn long_open(s: &[u8]) -> Option<(usize, usize)> {
    if s.first() != Some(&b'[') {
        return None;
    }
    let n = s.iter().skip(1).take_while(|&&c| c == b'=').count();
    if s.get(n.saturating_add(1)) == Some(&b'[') {
        Some((n, n.saturating_add(2)))
    } else {
        None
    }
}
fn long_len(s: &[u8], equals: usize, start: usize) -> usize {
    let mut pos = start;
    while let Some(rest) = s.get(pos..) {
        if rest.is_empty() {
            break;
        }
        if rest.first() == Some(&b']')
            && rest.iter().skip(1).take(equals).all(|&b| b == b'=')
            && rest.get(equals.saturating_add(1)) == Some(&b']')
        {
            return pos.saturating_add(equals).saturating_add(2);
        }
        pos = pos.saturating_add(1);
    }
    s.len()
}
fn lines(s: &[u8]) -> usize {
    s.iter()
        .enumerate()
        .filter(|&(i, b)| {
            *b == b'\n' || (*b == b'\r' && s.get(i.saturating_add(1)) != Some(&b'\n'))
        })
        .count()
}
/// Also writes the source to `code` with comments removed and their line breaks kept.
fn lex<'a>(source: &'a [u8], cx: &Budget, code: &mut Buf<'_>) -> Result<Vec<Token<'a>>, Error> {
    let mut out = Vec::new();
    let mut rest = source;
    let mut line = 1usize;
    while let Some(&first) = rest.first() {
        let (len, kind) = if first.is_ascii_whitespace() {
            (1, None)
        } else if rest.starts_with(b"--") {
            let tail = rest.get(2..).ok_or(Error("invalid token"))?;
            let n = if let Some((eq, start)) = long_open(tail) {
                add(2, long_len(tail, eq, start))?
            } else {
                rest.iter()
                    .position(|b| matches!(b, b'\r' | b'\n'))
                    .unwrap_or(rest.len())
            };
            (n, None)
        } else if let Some((eq, start)) = long_open(rest) {
            (long_len(rest, eq, start), Some(Kind::String))
        } else if matches!(first, b'\'' | b'"' | b'`') {
            let mut n = 1usize;
            while let Some(&b) = rest.get(n) {
                n = add(n, 1)?;
                if b == b'\\' {
                    n = add(n, usize::from(rest.get(n).is_some()))?;
                } else if b == first {
                    break;
                }
            }
            (
                n,
                Some(if first == b'`' {
                    Kind::Backtick
                } else {
                    Kind::String
                }),
            )
        } else if first.is_ascii_alphabetic() || first == b'_' {
            (
                rest.iter()
                    .take_while(|&&b| b.is_ascii_alphanumeric() || b == b'_')
                    .count(),
                Some(Kind::Word),
            )
        } else if first.is_ascii_digit() {
            (
                rest.iter()
                    .take_while(|&&b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_')
                    .count(),
                Some(Kind::Number),
            )
        } else {
            let n = [
                b"..=".as_slice(),
                b"+=",
                b"-=",
                b"*=",
                b"/=",
                b"%=",
                b"^=",
                b"==",
                b"~=",
                b"<=",
                b">=",
                b"::",
                b"..",
            ]
            .iter()
            .find(|s| rest.starts_with(s))
            .map_or(1, |s| s.len());
            (n, Some(Kind::Symbol))
        };
        let (text, tail) = rest
            .split_at_checked(len)
            .ok_or(Error("invalid token length"))?;
        if let Some(kind) = kind {
            cx.push(&mut out, Token { text, line, kind })?;
        }
        if kind.is_none() && rest.starts_with(b"--") {
            for &b in text.iter().filter(|b| matches!(b, b'\r' | b'\n')) {
                code.bytes(&[b])?;
            }
        } else {
            code.bytes(text)?;
        }
        // CRLF counts once even when whitespace is consumed one byte at a time.
        let extra = lines(text).saturating_sub(usize::from(
            text.last() == Some(&b'\r') && tail.first() == Some(&b'\n'),
        ));
        line = add(line, extra)?;
        rest = tail;
    }
    Ok(out)
}
fn text<'a>(tokens: &[Token<'a>], n: usize) -> &'a [u8] {
    tokens.get(n).map_or(b"", |t| t.text)
}
fn literal<'a>(token: &Token<'a>) -> Option<&'a [u8]> {
    if !matches!(token.kind, Kind::String | Kind::Backtick) {
        return None;
    }
    if let Some((equals, start)) = long_open(token.text) {
        let end = token.text.len().checked_sub(start)?;
        let closing = token.text.get(end..)?;
        if closing.first() != Some(&b']')
            || closing.last() != Some(&b']')
            || !closing.iter().skip(1).take(equals).all(|&b| b == b'=')
        {
            return None;
        }
        let body = token.text.get(start..end)?;
        Some(
            body.strip_prefix(b"\r\n")
                .or_else(|| body.strip_prefix(b"\n"))
                .or_else(|| body.strip_prefix(b"\r"))
                .unwrap_or(body),
        )
    } else {
        token.text.get(1..token.text.len().checked_sub(1)?)
    }
}
fn review_reason(text: &[u8]) -> Option<&'static str> {
    match text {
        b"loadstring" => Some("loadstring"),
        b"getfenv" => Some("getfenv"),
        b"setfenv" => Some("setfenv"),
        b"HttpService" => Some("HttpService"),
        b"InsertService" => Some("InsertService"),
        b"TeleportService" => Some("TeleportService"),
        b"MarketplaceService" => Some("MarketplaceService"),
        _ => None,
    }
}
fn movement_property(text: &[u8]) -> Option<&'static str> {
    match text {
        b"WalkSpeed" => Some("WalkSpeed"),
        b"JumpPower" => Some("JumpPower"),
        _ => None,
    }
}
/// The property set and the index of the token after `=`, for `x.WalkSpeed = ` and `x["WalkSpeed"] = `.
fn movement_assignment(tokens: &[Token<'_>], n: usize) -> Option<(&'static str, usize)> {
    let t = tokens.get(n)?;
    let prev = text(tokens, n.checked_sub(1)?);
    let (property, equals) = if t.kind == Kind::Word && prev == b"." {
        (movement_property(t.text)?, n.checked_add(1)?)
    } else if prev == b"[" && text(tokens, n.checked_add(1)?) == b"]" {
        (movement_property(literal(t)?)?, n.checked_add(2)?)
    } else {
        return None;
    };
    (text(tokens, equals) == b"=").then_some((property, equals.checked_add(1)?))
}
fn identifier(t: Option<&Token<'_>>) -> bool {
    t.is_some_and(|t| t.kind == Kind::Word)
}
fn push(
    out: &mut Analysis<'_>,
    cx: &Budget,
    script: usize,
    line: usize,
    reason: &'static str,
    syntax: bool,
) -> Result<(), Error> {
    cx.push(
        &mut out.findings,
        Finding {
            script,
            line,
            reason,
            syntax,
        },
    )
}

pub(crate) fn analyze<'a>(scripts: &[Script<'a>], cx: &Budget) -> Result<Analysis<'a>, Error> {
    let mut out = Analysis {
        findings: Vec::new(),
        ids: Vec::new(),
        movement: Vec::new(),
    };
    for (script, s) in scripts.iter().enumerate() {
        let mut code = Buf::new(cx);
        let tokens = lex(s.source, cx, &mut code)?;
        let player_side = !s.file.ends_with(".server.lua");
        for (line, raw) in code.data.split(|&b| b == b'\n').enumerate() {
            let chars = std::str::from_utf8(raw).map_or(raw.len(), |s| s.chars().count());
            if chars > 2000 {
                push(
                    &mut out,
                    cx,
                    script,
                    add(line, 1)?,
                    "line over 2,000 characters",
                    false,
                )?;
            }
            if raw.iter().filter(|&&b| b == b'\\').count() > 20 {
                push(
                    &mut out,
                    cx,
                    script,
                    add(line, 1)?,
                    "more than 20 backslash escapes",
                    false,
                )?;
            }
        }
        let mut char_line = 0usize;
        let mut char_count = 0usize;
        for (n, t) in tokens.iter().enumerate() {
            let next = text(&tokens, n.saturating_add(1));
            let prev = n
                .checked_sub(1)
                .map_or(b"".as_slice(), |n| text(&tokens, n));
            let member = matches!(prev, b"." | b":");
            if player_side && let Some((property, v)) = movement_assignment(&tokens, n) {
                let value = tokens
                    .get(v)
                    .filter(|v| v.kind == Kind::Number)
                    .filter(|_| {
                        !matches!(
                            text(&tokens, v.saturating_add(1)),
                            b"+" | b"-"
                                | b"*"
                                | b"/"
                                | b"%"
                                | b"^"
                                | b".."
                                | b"("
                                | b"["
                                | b"."
                                | b":"
                        )
                    })
                    .and_then(|v| std::str::from_utf8(v.text).ok())
                    .filter(|v| v.parse::<f64>().is_ok_and(f64::is_finite));
                cx.push(
                    &mut out.movement,
                    Movement {
                        script,
                        line: t.line,
                        property,
                        value,
                    },
                )?;
            }
            if t.kind == Kind::Backtick {
                push(&mut out, cx, script, t.line, "backtick string", true)?;
            }
            if t.kind == Kind::Symbol
                && matches!(
                    t.text,
                    b"+=" | b"-=" | b"*=" | b"/=" | b"%=" | b"^=" | b"..="
                )
            {
                push(&mut out, cx, script, t.line, "compound assignment", true)?;
            }
            if t.kind == Kind::Word {
                let boundary = n == 0
                    || tokens
                        .get(n.saturating_sub(1))
                        .is_some_and(|p| p.line < t.line)
                    || matches!(prev, b";" | b"then" | b"do" | b"else" | b"repeat");
                if t.text == b"continue"
                    && boundary
                    && !matches!(prev, b"=" | b"(" | b"," | b"[" | b"." | b":" | b"return")
                    && !matches!(
                        next,
                        b"=" | b"("
                            | b"."
                            | b":"
                            | b","
                            | b"["
                            | b")"
                            | b"]"
                            | b"}"
                            | b"+"
                            | b"-"
                            | b"*"
                            | b"/"
                            | b"and"
                            | b"or"
                    )
                {
                    push(&mut out, cx, script, t.line, "continue statement", true)?;
                }
                if !member
                    && ((t.text == b"export" && next == b"type")
                        || (t.text == b"type"
                            && identifier(tokens.get(n.saturating_add(1)))
                            && matches!(text(&tokens, n.saturating_add(2)), b"=" | b"<")))
                {
                    push(&mut out, cx, script, t.line, "type declaration", true)?;
                }
                if t.text == b"if"
                    && matches!(
                        prev,
                        b"=" | b"return"
                            | b"("
                            | b","
                            | b"["
                            | b"and"
                            | b"or"
                            | b"+"
                            | b"-"
                            | b"*"
                            | b"/"
                            | b".."
                    )
                {
                    push(&mut out, cx, script, t.line, "if expression", true)?;
                }
                if t.text == b"local" && next != b"function" {
                    let mut p = n.saturating_add(1);
                    while identifier(tokens.get(p))
                        && !matches!(text(&tokens, p), b"local" | b"function")
                    {
                        p = p.saturating_add(1);
                        if text(&tokens, p) == b":" {
                            push(
                                &mut out,
                                cx,
                                script,
                                tokens.get(p).map_or(t.line, |t| t.line),
                                "local type annotation",
                                true,
                            )?;
                            break;
                        }
                        if text(&tokens, p) != b"," {
                            break;
                        }
                        p = p.saturating_add(1);
                    }
                }
                if t.text == b"function" && !member {
                    let mut p = n.saturating_add(1);
                    if identifier(tokens.get(p)) {
                        p = p.saturating_add(1);
                    }
                    while matches!(text(&tokens, p), b"." | b":")
                        && identifier(tokens.get(p.saturating_add(1)))
                    {
                        p = p.saturating_add(2);
                    }
                    if text(&tokens, p) == b"(" {
                        p = p.saturating_add(1);
                        let mut depth = 1usize;
                        while let Some(v) = tokens.get(p) {
                            if matches!(v.text, b"function" | b"end") {
                                break;
                            }
                            if v.text == b"(" {
                                depth = add(depth, 1)?;
                            }
                            if v.text == b")" {
                                depth = depth.saturating_sub(1);
                                if depth == 0 {
                                    break;
                                }
                            }
                            if v.text == b":" && depth == 1 {
                                push(
                                    &mut out,
                                    cx,
                                    script,
                                    v.line,
                                    "parameter type annotation",
                                    true,
                                )?;
                            }
                            p = p.saturating_add(1);
                        }
                    }
                }
                let reason = if t.text == b"require"
                    && next == b"("
                    && tokens
                        .get(n.saturating_add(2))
                        .is_some_and(|t| t.kind == Kind::Number)
                {
                    Some("numeric require")
                } else {
                    review_reason(t.text)
                };
                if let Some(reason) = reason {
                    push(&mut out, cx, script, t.line, reason, false)?;
                }
                if t.text == b"string"
                    && next == b"."
                    && text(&tokens, n.saturating_add(2)) == b"char"
                {
                    if char_line != t.line {
                        char_line = t.line;
                        char_count = 0;
                    }
                    char_count = add(char_count, 1)?;
                    if char_count == 21 {
                        push(
                            &mut out,
                            cx,
                            script,
                            t.line,
                            "more than 20 string.char uses",
                            false,
                        )?;
                    }
                }
            }
            if let Some(body) = literal(t) {
                if let Some(reason) = review_reason(body) {
                    push(&mut out, cx, script, t.line, reason, false)?;
                }
                if let Ok(body) = std::str::from_utf8(body)
                    && let Some(id) = crate::assets::address(body).and_then(crate::assets::numeric)
                {
                    cx.push(&mut out.ids, (script, id))?;
                }
            }
            if matches!(t.kind, Kind::String | Kind::Backtick)
                || (t.kind == Kind::Number && t.text.iter().all(u8::is_ascii_digit))
            {
                let numeric_require = t.kind == Kind::Number
                    && prev == b"("
                    && n.checked_sub(2)
                        .is_some_and(|p| text(&tokens, p) == b"require");
                for digits in t
                    .text
                    .split(|b| !b.is_ascii_digit())
                    .filter(|s| s.len() >= 6 || (numeric_require && !s.is_empty()))
                {
                    if let Ok(id) = std::str::from_utf8(digits) {
                        cx.push(&mut out.ids, (script, id))?;
                    }
                }
            }
        }
    }
    out.findings
        .sort_unstable_by_key(|f| (f.syntax, f.script, f.line, f.reason));
    out.findings.dedup_by(|a, b| {
        a.script == b.script && a.line == b.line && a.reason == b.reason && a.syntax == b.syntax
    });
    Ok(out)
}
