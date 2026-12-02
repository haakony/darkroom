//! Just enough Lua to read smart collection rules: `s = { { criteria = "rating", ... },
//! combine = "intersect" }` with strings, numbers, booleans and nested tables.

use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq)]
pub enum Lua {
    Nil,
    Bool(bool),
    Num(f64),
    Str(String),
    Table {
        list: Vec<Lua>,
        map: BTreeMap<String, Lua>,
    },
}

impl Lua {
    pub fn get(&self, key: &str) -> Option<&Lua> {
        match self {
            Lua::Table { map, .. } => map.get(key),
            _ => None,
        }
    }

    pub fn str(&self, key: &str) -> Option<&str> {
        match self.get(key)? {
            Lua::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn list(&self) -> &[Lua] {
        match self {
            Lua::Table { list, .. } => list,
            _ => &[],
        }
    }
}

/// Parses the text after an optional `name =` assignment.
pub fn parse(src: &str) -> Option<Lua> {
    let mut p = Parser {
        s: src.as_bytes(),
        i: 0,
    };
    p.ws();
    let save = p.i;
    if p.ident().is_some() && {
        p.ws();
        p.eat(b'=')
    } {
        p.ws();
    } else {
        p.i = save;
    }
    let v = p.value()?;
    p.ws();
    (p.i == p.s.len()).then_some(v)
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.s.get(self.i).copied()
    }

    fn eat(&mut self, c: u8) -> bool {
        let hit = self.peek() == Some(c);
        self.i += hit as usize;
        hit
    }

    fn ws(&mut self) {
        loop {
            while self.peek().is_some_and(|c| c.is_ascii_whitespace()) {
                self.i += 1;
            }
            if !self.s[self.i..].starts_with(b"--") {
                return;
            }
            while self.peek().is_some_and(|c| c != b'\n') {
                self.i += 1;
            }
        }
    }

    fn ident(&mut self) -> Option<String> {
        let start = self.i;
        while self
            .peek()
            .is_some_and(|c| c == b'_' || c.is_ascii_alphanumeric())
        {
            self.i += 1;
        }
        let id = std::str::from_utf8(&self.s[start..self.i]).ok()?;
        (!id.is_empty() && !id.as_bytes()[0].is_ascii_digit()).then(|| id.to_owned())
    }

    fn value(&mut self) -> Option<Lua> {
        match self.peek()? {
            b'{' => self.table(),
            b'"' | b'\'' => self.string().map(Lua::Str),
            b'-' | b'0'..=b'9' | b'.' => self.number(),
            _ => match self.ident()?.as_str() {
                "true" => Some(Lua::Bool(true)),
                "false" => Some(Lua::Bool(false)),
                "nil" => Some(Lua::Nil),
                _ => None,
            },
        }
    }

    fn number(&mut self) -> Option<Lua> {
        let start = self.i;
        self.eat(b'-');
        while self
            .peek()
            .is_some_and(|c| c.is_ascii_digit() || matches!(c, b'.' | b'e' | b'E' | b'+' | b'-'))
        {
            self.i += 1;
        }
        let t = std::str::from_utf8(&self.s[start..self.i]).ok()?;
        t.parse().ok().map(Lua::Num)
    }

    fn string(&mut self) -> Option<String> {
        let q = self.peek()?;
        self.i += 1;
        let mut out = Vec::new();
        loop {
            let c = self.peek()?;
            self.i += 1;
            match c {
                c if c == q => break,
                b'\\' => {
                    let e = self.peek()?;
                    self.i += 1;
                    out.push(match e {
                        b'n' => b'\n',
                        b't' => b'\t',
                        b'r' => b'\r',
                        other => other,
                    });
                }
                c => out.push(c),
            }
        }
        String::from_utf8(out).ok()
    }

    fn table(&mut self) -> Option<Lua> {
        self.i += 1;
        let (mut list, mut map) = (Vec::new(), BTreeMap::new());
        loop {
            self.ws();
            if self.eat(b'}') {
                return Some(Lua::Table { list, map });
            }
            let key = if self.eat(b'[') {
                self.ws();
                let k = match self.value()? {
                    Lua::Str(s) => Some(s),
                    Lua::Num(n) => Some(format!("{n}")),
                    _ => return None,
                };
                self.ws();
                (self.eat(b']') && {
                    self.ws();
                    self.eat(b'=')
                })
                .then_some(k)?
            } else {
                let save = self.i;
                match self.ident() {
                    Some(id)
                        if !matches!(id.as_str(), "true" | "false" | "nil") && {
                            self.ws();
                            self.eat(b'=')
                        } =>
                    {
                        Some(id)
                    }
                    _ => {
                        self.i = save;
                        None
                    }
                }
            };
            self.ws();
            let v = self.value()?;
            match key {
                // Numeric keys `[1] = ...` are list entries in Lightroom's output.
                Some(k) if k.parse::<usize>().is_ok() => list.push(v),
                Some(k) => {
                    map.insert(k, v);
                }
                None => list.push(v),
            }
            self.ws();
            if !self.eat(b',') && !self.eat(b';') {
                self.ws();
                if !self.eat(b'}') {
                    return None;
                }
                return Some(Lua::Table { list, map });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_smart_collection_rules() {
        let src = r#"s = {
            {
                criteria = "rating",
                operation = ">=",
                value = 3,
                value2 = 0,
            },
            { criteria = "labelText", operation = "==", value = "Red \"x\"", },
            combine = "intersect", -- comment
        }"#;
        let v = parse(src).unwrap();
        assert_eq!(v.str("combine"), Some("intersect"));
        assert_eq!(v.list().len(), 2);
        assert_eq!(v.list()[0].get("value"), Some(&Lua::Num(3.0)));
        assert_eq!(v.list()[1].str("value"), Some("Red \"x\""));
        assert_eq!(
            parse("{ [1] = true, [\"k\"] = -2.5 }").unwrap().list(),
            [Lua::Bool(true)]
        );
        assert!(parse("s = { criteria = }").is_none());
    }
}
