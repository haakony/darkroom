//! Writes the owned properties into a packet by splicing its text: every byte
//! outside the properties we own stays as it was.

use crate::doc::{Doc, Where, lookup};
use crate::tok::{Kind, escape};
use crate::{Fields, NS_DC, NS_LR, NS_RDF, NS_XMP, OWNED};
use anyhow::{Result, bail};
use std::ops::Range;

/// What a fresh sidecar starts as, in the layout Lightroom and exiv2 use.
const EMPTY: &str = "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\" x:xmptk=\"Negative Room\">
 <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">
  <rdf:Description rdf:about=\"\"
    xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\"
    xmlns:dc=\"http://purl.org/dc/elements/1.1/\"
    xmlns:lr=\"http://ns.adobe.com/lightroom/1.0/\"/>
 </rdf:RDF>
</x:xmpmeta>
";

/// `src` with the rating, label and keywords replaced by `f`; a new packet when
/// `src` is `None`. Fails, rather than guessing, on text it cannot parse.
pub fn update(src: Option<&str>, f: &Fields) -> Result<String> {
    let src = src.unwrap_or(EMPTY);
    let doc = Doc::parse(src)?;
    let Some(desc) = doc.descs.first() else {
        bail!("no rdf:Description in the packet");
    };
    let nl = if src.contains("\r\n") { "\r\n" } else { "\n" };
    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    for p in &doc.props {
        if !OWNED.iter().any(|&(ns, l)| p.ns == ns && p.local == l) {
            continue;
        }
        let range = match p.at {
            Where::Attr { tok, attr } => match &doc.toks[tok].kind {
                Kind::Start { attrs, .. } => attrs[attr].span.clone(),
                _ => continue,
            },
            Where::Elem { start, end } => {
                with_line(src, doc.toks[start].span.start)..doc.toks[end].span.end
            }
        };
        edits.push((range, String::new()));
    }

    let tok = &doc.toks[desc.tok];
    let Kind::Start {
        name,
        attrs,
        attrs_end,
        self_close,
    } = &tok.kind
    else {
        bail!("bad rdf:Description");
    };
    let indent = line_indent(src, tok.span.start);
    let sep = attrs
        .iter()
        .rev()
        .map(|a| &src[a.span.start..a.name.start])
        .find(|w| w.contains('\n'))
        .unwrap_or(" ")
        .to_owned();
    let mut scope = desc.scope.clone();
    let mut head = String::new();
    let mut prefix = |ns: &str, conventional: &str, head: &mut String| -> String {
        if let Some((p, _)) = scope
            .iter()
            .rev()
            .find(|(p, u)| u == ns && lookup(&scope, p) == Some(ns) && !p.is_empty())
        {
            return p.clone();
        }
        let mut p = conventional.to_owned();
        let mut n = 1;
        while lookup(&scope, &p).is_some() {
            p = format!("{conventional}{n}");
            n += 1;
        }
        head.push_str(&format!("{sep}xmlns:{p}=\"{ns}\""));
        scope.push((p.clone(), ns.to_owned()));
        p
    };
    let mut attrs_text = String::new();
    if let Some(r) = f.rating {
        let x = prefix(NS_XMP, "xmp", &mut head);
        attrs_text.push_str(&format!("{sep}{x}:Rating=\"{r}\""));
    }
    if let Some(l) = &f.label {
        let x = prefix(NS_XMP, "xmp", &mut head);
        attrs_text.push_str(&format!("{sep}{x}:Label=\"{}\"", escape(l)));
    }
    let qname = &src[name.clone()];
    let rdf = qname.split_once(':').map_or("", |(p, _)| p);
    let rdf = if lookup(&desc.scope, rdf) == Some(NS_RDF) {
        rdf.to_owned()
    } else {
        prefix(NS_RDF, "rdf", &mut head)
    };
    let li = |p: &str| {
        if p.is_empty() {
            "li".to_owned()
        } else {
            format!("{p}:li")
        }
    };
    let bag = if rdf.is_empty() {
        "Bag".to_owned()
    } else {
        format!("{rdf}:Bag")
    };
    let ci = format!("{indent} ");
    let mut children = String::new();
    let lists = [
        (NS_DC, "dc", "subject", f.subjects()),
        (NS_LR, "lr", "hierarchicalSubject", f.hierarchical()),
    ];
    for (ns, conv, local, items) in lists {
        if items.is_empty() {
            continue;
        }
        let p = prefix(ns, conv, &mut head);
        children.push_str(&format!("{nl}{ci}<{p}:{local}>{nl}{ci} <{bag}>"));
        for it in items {
            let l = li(&rdf);
            children.push_str(&format!("{nl}{ci}  <{l}>{}</{l}>", escape(&it)));
        }
        children.push_str(&format!("{nl}{ci} </{bag}>{nl}{ci}</{p}:{local}>"));
    }
    head.push_str(&attrs_text);
    if !head.is_empty() {
        edits.push((*attrs_end..*attrs_end, head));
    }
    if !children.is_empty() {
        let end = tok.span.end;
        if *self_close {
            edits.push((end - 2..end, format!(">{children}{nl}{indent}</{qname}>")));
        } else {
            edits.push((end..end, children));
        }
    }

    edits.sort_by(|a, b| {
        (b.0.start, !b.0.is_empty())
            .cmp(&(a.0.start, !a.0.is_empty()))
            .then(b.0.end.cmp(&a.0.end))
    });
    let mut out = src.to_owned();
    for (r, text) in edits {
        out.replace_range(r, &text);
    }
    Ok(out)
}

/// `at` moved back over the indentation and line break before it, when the
/// element sits on a line of its own.
fn with_line(src: &str, at: usize) -> usize {
    let b = src.as_bytes();
    let mut i = at;
    while i > 0 && matches!(b[i - 1], b' ' | b'\t') {
        i -= 1;
    }
    if i > 0 && b[i - 1] == b'\n' {
        i -= 1;
        if i > 0 && b[i - 1] == b'\r' {
            i -= 1;
        }
        return i;
    }
    at
}

/// The whitespace that starts the line holding `at`, if only whitespace precedes it.
fn line_indent(src: &str, at: usize) -> String {
    let line_start = src[..at].rfind('\n').map_or(0, |n| n + 1);
    let lead = &src[line_start..at];
    if lead.chars().all(|c| c == ' ' || c == '\t') {
        lead.to_owned()
    } else {
        String::new()
    }
}
