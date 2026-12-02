//! Finds the `rdf:Description` elements of a packet and the properties on them,
//! resolving namespace prefixes, with the token positions needed for splicing.

use crate::NS_RDF;
use crate::tok::{Kind, Token, tokenize, unescape};
use anyhow::{Result, bail};

pub struct Doc<'a> {
    pub src: &'a str,
    pub toks: Vec<Token>,
    pub descs: Vec<Desc>,
    pub props: Vec<Prop>,
}

pub struct Desc {
    pub tok: usize,
    /// Prefix bindings in scope at the element, innermost last.
    pub scope: Vec<(String, String)>,
}

pub struct Prop {
    pub ns: String,
    pub local: String,
    pub at: Where,
}

#[derive(Clone, Copy, Debug)]
pub enum Where {
    Attr {
        tok: usize,
        attr: usize,
    },
    /// Start and end token indices (equal for a self-closing element).
    Elem {
        start: usize,
        end: usize,
    },
}

struct Frame {
    name: String,
    scope_len: usize,
    prop: Option<usize>,
    is_desc: bool,
}

pub fn lookup<'s>(scope: &'s [(String, String)], prefix: &str) -> Option<&'s str> {
    if prefix == "xml" {
        return Some("http://www.w3.org/XML/1998/namespace");
    }
    scope
        .iter()
        .rev()
        .find(|(p, _)| p == prefix)
        .map(|(_, u)| u.as_str())
}

/// Namespace URI and local name; unprefixed attributes have no namespace.
fn resolve(scope: &[(String, String)], qname: &str, attr: bool) -> (String, String) {
    let (prefix, local) = qname.split_once(':').unwrap_or(("", qname));
    let ns = if attr && prefix.is_empty() {
        ""
    } else {
        lookup(scope, prefix).unwrap_or("")
    };
    (ns.to_owned(), local.to_owned())
}

impl<'a> Doc<'a> {
    pub fn parse(src: &'a str) -> Result<Doc<'a>> {
        let toks = tokenize(src)?;
        let mut descs = Vec::new();
        let mut props = Vec::new();
        let mut scope: Vec<(String, String)> = Vec::new();
        let mut stack: Vec<Frame> = Vec::new();
        for (t, tok) in toks.iter().enumerate() {
            match &tok.kind {
                Kind::Start {
                    name,
                    attrs,
                    self_close,
                    ..
                } => {
                    let scope_len = scope.len();
                    for a in attrs {
                        let an = &src[a.name.clone()];
                        let prefix = match an.strip_prefix("xmlns") {
                            Some("") => "",
                            Some(p) if p.starts_with(':') => &p[1..],
                            _ => continue,
                        };
                        scope.push((prefix.to_owned(), unescape(&src[a.value.clone()])));
                    }
                    let qname = &src[name.clone()];
                    let (ns, local) = resolve(&scope, qname, false);
                    let prop = match stack.last() {
                        Some(f) if f.is_desc => {
                            props.push(Prop {
                                ns: ns.clone(),
                                local: local.clone(),
                                at: Where::Elem { start: t, end: t },
                            });
                            Some(props.len() - 1)
                        }
                        _ => None,
                    };
                    let is_desc = ns == NS_RDF && local == "Description";
                    if is_desc {
                        descs.push(Desc {
                            tok: t,
                            scope: scope.clone(),
                        });
                        for (i, a) in attrs.iter().enumerate() {
                            let an = &src[a.name.clone()];
                            if an == "xmlns" || an.starts_with("xmlns:") {
                                continue;
                            }
                            let (ns, local) = resolve(&scope, an, true);
                            props.push(Prop {
                                ns,
                                local,
                                at: Where::Attr { tok: t, attr: i },
                            });
                        }
                    }
                    if *self_close {
                        scope.truncate(scope_len);
                    } else {
                        stack.push(Frame {
                            name: qname.to_owned(),
                            scope_len,
                            prop,
                            is_desc,
                        });
                    }
                }
                Kind::End { name } => {
                    let Some(f) = stack.pop() else {
                        bail!("unexpected end tag at byte {}", tok.span.start);
                    };
                    if f.name != src[name.clone()] {
                        bail!("mismatched end tag at byte {}", tok.span.start);
                    }
                    scope.truncate(f.scope_len);
                    if let Some(p) = f.prop
                        && let Where::Elem { end, .. } = &mut props[p].at
                    {
                        *end = t;
                    }
                }
                _ => {}
            }
        }
        if let Some(f) = stack.last() {
            bail!("unclosed element {}", f.name);
        }
        Ok(Doc {
            src,
            toks,
            descs,
            props,
        })
    }

    pub fn find(&self, ns: &str, local: &str) -> impl Iterator<Item = &Prop> {
        self.props
            .iter()
            .filter(move |p| p.ns == ns && p.local == local)
    }

    fn text(&self, t: usize) -> Option<String> {
        let tok = &self.toks[t];
        let raw = &self.src[tok.span.clone()];
        match tok.kind {
            Kind::Text { cdata: false } => Some(unescape(raw)),
            Kind::Text { cdata: true } => Some(raw[9..raw.len() - 3].to_owned()),
            _ => None,
        }
    }

    /// A simple property's value, from either the attribute or the element form.
    pub fn value(&self, p: &Prop) -> String {
        match p.at {
            Where::Attr { tok, attr } => {
                let Kind::Start { attrs, .. } = &self.toks[tok].kind else {
                    return String::new();
                };
                unescape(&self.src[attrs[attr].value.clone()])
            }
            Where::Elem { start, end } => (start + 1..end)
                .filter_map(|t| self.text(t))
                .collect::<String>()
                .trim()
                .to_owned(),
        }
    }

    /// The `rdf:li` texts of a Bag, Seq or Alt property.
    pub fn items(&self, p: &Prop) -> Vec<String> {
        let Where::Elem { start, end } = p.at else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut cur: Option<String> = None;
        for t in start + 1..end {
            match &self.toks[t].kind {
                Kind::Start {
                    name, self_close, ..
                } => {
                    let n = &self.src[name.clone()];
                    if n == "li" || n.ends_with(":li") {
                        if *self_close {
                            out.push(String::new());
                        } else {
                            cur = Some(String::new());
                        }
                    }
                }
                Kind::End { name } => {
                    let n = &self.src[name.clone()];
                    if (n == "li" || n.ends_with(":li"))
                        && let Some(v) = cur.take()
                    {
                        out.push(v.trim().to_owned());
                    }
                }
                _ => {
                    if let (Some(c), Some(s)) = (cur.as_mut(), self.text(t)) {
                        c.push_str(&s);
                    }
                }
            }
        }
        out
    }
}
