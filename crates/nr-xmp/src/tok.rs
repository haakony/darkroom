//! A small XML tokenizer that keeps byte offsets, so edits can splice the original
//! text and leave everything they do not own untouched.

use anyhow::{Result, bail};
use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Start {
        name: Range<usize>,
        attrs: Vec<Attr>,
        /// Where a new attribute goes: after the last one, or after the name.
        attrs_end: usize,
        self_close: bool,
    },
    End {
        name: Range<usize>,
    },
    Text {
        cdata: bool,
    },
    /// Comments, processing instructions and declarations.
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attr {
    pub name: Range<usize>,
    /// The value between the quotes, still escaped.
    pub value: Range<usize>,
    /// The whole attribute including the whitespace before it.
    pub span: Range<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub kind: Kind,
    pub span: Range<usize>,
}

fn find(s: &str, from: usize, pat: &str) -> Result<usize> {
    match s[from..].find(pat) {
        Some(i) => Ok(from + i + pat.len()),
        None => bail!("unterminated markup at byte {from}"),
    }
}

fn is_name_end(c: u8) -> bool {
    c.is_ascii_whitespace() || matches!(c, b'=' | b'>' | b'/')
}

pub fn tokenize(s: &str) -> Result<Vec<Token>> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let start = i;
        if b[i] != b'<' {
            i = s[i..].find('<').map_or(b.len(), |n| i + n);
            out.push(Token {
                kind: Kind::Text { cdata: false },
                span: start..i,
            });
            continue;
        }
        let rest = &s[i..];
        let kind = if rest.starts_with("<!--") {
            i = find(s, i + 4, "-->")?;
            Kind::Other
        } else if rest.starts_with("<![CDATA[") {
            i = find(s, i + 9, "]]>")?;
            Kind::Text { cdata: true }
        } else if rest.starts_with("<?") {
            i = find(s, i + 2, "?>")?;
            Kind::Other
        } else if rest.starts_with("<!") {
            i = find(s, i + 2, ">")?;
            Kind::Other
        } else if rest.starts_with("</") {
            let n0 = i + 2;
            let mut n1 = n0;
            while n1 < b.len() && !is_name_end(b[n1]) {
                n1 += 1;
            }
            i = find(s, n1, ">")?;
            Kind::End { name: n0..n1 }
        } else {
            let (kind, end) = start_tag(s, i)?;
            i = end;
            kind
        };
        out.push(Token {
            kind,
            span: start..i,
        });
    }
    Ok(out)
}

fn start_tag(s: &str, at: usize) -> Result<(Kind, usize)> {
    let b = s.as_bytes();
    let n0 = at + 1;
    let mut i = n0;
    while i < b.len() && !is_name_end(b[i]) {
        i += 1;
    }
    if i == n0 {
        bail!("bad tag at byte {at}");
    }
    let name = n0..i;
    let mut attrs = Vec::new();
    let mut attrs_end = i;
    loop {
        let ws = i;
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        match b.get(i) {
            None => bail!("unterminated tag at byte {at}"),
            Some(b'>') => {
                let kind = Kind::Start {
                    name,
                    attrs,
                    attrs_end,
                    self_close: false,
                };
                return Ok((kind, i + 1));
            }
            Some(b'/') if b.get(i + 1) == Some(&b'>') => {
                let kind = Kind::Start {
                    name,
                    attrs,
                    attrs_end,
                    self_close: true,
                };
                return Ok((kind, i + 2));
            }
            _ => {}
        }
        let a0 = i;
        while i < b.len() && !is_name_end(b[i]) {
            i += 1;
        }
        let a1 = i;
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if a0 == a1 || b.get(i) != Some(&b'=') {
            bail!("bad attribute at byte {a0}");
        }
        i += 1;
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        let q = match b.get(i) {
            Some(&q @ (b'"' | b'\'')) => q,
            _ => bail!("unquoted attribute at byte {i}"),
        };
        let v0 = i + 1;
        let v1 = match b[v0..].iter().position(|&c| c == q) {
            Some(n) => v0 + n,
            None => bail!("unterminated attribute at byte {v0}"),
        };
        i = v1 + 1;
        attrs_end = i;
        attrs.push(Attr {
            name: a0..a1,
            value: v0..v1,
            span: ws..i,
        });
    }
}

/// Decodes the five XML entities and character references.
pub fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(p) = rest.find('&') {
        out.push_str(&rest[..p]);
        rest = &rest[p..];
        let Some(semi) = rest.find(';').filter(|&n| n <= 12) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let ent = &rest[1..semi];
        let ch = match ent {
            "lt" => Some('<'),
            "gt" => Some('>'),
            "amp" => Some('&'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => ent
                .strip_prefix("#x")
                .or_else(|| ent.strip_prefix("#X"))
                .map(|h| u32::from_str_radix(h, 16))
                .or_else(|| ent.strip_prefix('#').map(str::parse::<u32>))
                .and_then(|r| r.ok())
                .and_then(char::from_u32),
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &rest[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
    out
}
