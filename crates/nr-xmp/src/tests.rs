use super::*;

/// Shaped like a Lightroom Classic sidecar: attributes on new lines, Bags as elements.
const LIGHTROOM: &str = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/" x:xmptk="Adobe XMP Core 7.0-c000 1.000000, 0000/00/00-00:00:00        ">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:xmp="http://ns.adobe.com/xap/1.0/"
    xmlns:tiff="http://ns.adobe.com/tiff/1.0/"
    xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/"
    xmlns:dc="http://purl.org/dc/elements/1.1/"
    xmlns:lr="http://ns.adobe.com/lightroom/1.0/"
   xmp:Rating="3"
   xmp:Label="Red"
   tiff:Make="SONY"
   crs:Exposure2012="+0.35">
   <dc:subject>
    <rdf:Bag>
     <rdf:li>Lofoten</rdf:li>
     <rdf:li>Norway</rdf:li>
     <rdf:li>places</rdf:li>
     <rdf:li>sunset</rdf:li>
    </rdf:Bag>
   </dc:subject>
   <lr:hierarchicalSubject>
    <rdf:Bag>
     <rdf:li>places|Norway|Lofoten</rdf:li>
    </rdf:Bag>
   </lr:hierarchicalSubject>
   <crs:ToneCurvePV2012>
    <rdf:Seq>
     <rdf:li>0, 0</rdf:li>
     <rdf:li>255, 255</rdf:li>
    </rdf:Seq>
   </crs:ToneCurvePV2012>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>
"#;

/// Shaped like a darktable sidecar written through exiv2.
const DARKTABLE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/" x:xmptk="XMP Core 4.4.0-Exiv2">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:xmp="http://ns.adobe.com/xap/1.0/"
    xmlns:xmpMM="http://ns.adobe.com/xap/1.0/mm/"
    xmlns:darktable="http://darktable.sf.net/"
    xmlns:dc="http://purl.org/dc/elements/1.1/"
    xmlns:lr="http://ns.adobe.com/lightroom/1.0/"
   xmp:Rating="-1"
   xmpMM:DerivedFrom="IMG_1.ARW"
   darktable:history_end="2">
   <darktable:history>
    <rdf:Seq>
     <rdf:li darktable:operation="exposure" darktable:enabled="1" darktable:params="0000c03f"/>
     <rdf:li darktable:operation="colorin" darktable:enabled="1"/>
    </rdf:Seq>
   </darktable:history>
   <dc:subject>
    <rdf:Bag>
     <rdf:li>cat</rdf:li>
     <rdf:li>animals</rdf:li>
     <rdf:li>tabby</rdf:li>
    </rdf:Bag>
   </dc:subject>
   <lr:hierarchicalSubject>
    <rdf:Bag>
     <rdf:li>animals|cat</rdf:li>
    </rdf:Bag>
   </lr:hierarchicalSubject>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>
"#;

fn kw(paths: &[&str]) -> BTreeSet<Vec<String>> {
    paths
        .iter()
        .map(|p| p.split('|').map(String::from).collect())
        .collect()
}

fn fields(rating: Option<i8>, label: Option<&str>, paths: &[&str]) -> Fields {
    Fields {
        rating,
        label: label.map(String::from),
        keywords: kw(paths),
    }
}

#[test]
fn reads_lightroom_fields() {
    let f = read(LIGHTROOM).unwrap();
    assert_eq!(
        f,
        fields(Some(3), Some("Red"), &["places|Norway|Lofoten", "sunset"])
    );
    assert_eq!(label_number(f.label.as_deref().unwrap()), Some(1));
    assert_eq!(label_name(5), Some("Purple"));
    assert_eq!((label_name(0), label_number("Second")), (None, None));
}

#[test]
fn lightroom_update_keeps_unknown_content() {
    let f = fields(Some(5), None, &["places|Norway|Lofoten", "people|Ann"]);
    let out = update(Some(LIGHTROOM), &f).unwrap();
    assert_eq!(read(&out).unwrap(), f);
    for kept in [
        "x:xmptk=\"Adobe XMP Core 7.0-c000 1.000000, 0000/00/00-00:00:00        \"",
        "\n   tiff:Make=\"SONY\"\n   crs:Exposure2012=\"+0.35\"\n   xmp:Rating=\"5\">",
        "   <crs:ToneCurvePV2012>\n    <rdf:Seq>\n     <rdf:li>0, 0</rdf:li>\n     <rdf:li>255, 255</rdf:li>\n    </rdf:Seq>\n   </crs:ToneCurvePV2012>\n  </rdf:Description>",
    ] {
        assert!(out.contains(kept), "lost {kept:?} in\n{out}");
    }
    assert!(!out.contains("Label") && !out.contains("sunset"));
    assert_eq!(
        update(Some(&out), &f).unwrap(),
        out,
        "a second update is a no-op"
    );
}

#[test]
fn rewriting_the_same_fields_changes_no_byte() {
    let f = fields(Some(2), Some("Green"), &["a|b", "c"]);
    let ours = update(None, &f).unwrap();
    let theirs = ours.replace("x:xmptk=\"Negative Room\"", "x:xmptk=\"Other\"");
    assert_eq!(
        update(Some(&theirs), &read(&theirs).unwrap()).unwrap(),
        theirs
    );
}

#[test]
fn darktable_reject_and_tags() {
    let f = read(DARKTABLE).unwrap();
    assert_eq!(f.rating, Some(-1));
    assert_eq!(f.keywords, kw(&["animals|cat", "tabby"]));
    let mut next = f.clone();
    next.rating = Some(4);
    next.keywords.insert(vec!["Oslo".into()]);
    let out = update(Some(DARKTABLE), &next).unwrap();
    assert!(out.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<x:xmpmeta"));
    assert!(out.contains(
        "     <rdf:li darktable:operation=\"exposure\" darktable:enabled=\"1\" darktable:params=\"0000c03f\"/>\n"
    ));
    assert!(out.contains("xmpMM:DerivedFrom=\"IMG_1.ARW\""));
    assert_eq!(read(&out).unwrap(), next);
}

#[test]
fn element_form_and_other_prefixes() {
    let src = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><r:RDF xmlns:r="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
<r:Description r:about="" xmlns:ns1="http://ns.adobe.com/xap/1.0/" xmlns:dc="urn:not-dublin-core">
<ns1:Rating>2</ns1:Rating>
<ns1:Label><![CDATA[Blue]]></ns1:Label>
<dc:subject>keep me</dc:subject>
</r:Description></r:RDF></x:xmpmeta>"#;
    assert_eq!(read(src).unwrap(), fields(Some(2), Some("Blue"), &[]));
    let f = fields(Some(1), None, &["Rock & Roll"]);
    let out = update(Some(src), &f).unwrap();
    assert!(out.contains(" ns1:Rating=\"1\""), "{out}");
    assert!(out.contains("<dc:subject>keep me</dc:subject>"));
    assert!(out.contains("xmlns:dc1=\"http://purl.org/dc/elements/1.1/\""));
    assert!(out.contains("<r:li>Rock &amp; Roll</r:li>"));
    assert!(!out.contains("<ns1:Rating>"));
    assert_eq!(read(&out).unwrap(), f);
}

#[test]
fn fresh_packets_and_clearing() {
    let f = fields(Some(-1), Some("Yellow"), &["a|b|c"]);
    let out = update(None, &f).unwrap();
    assert_eq!(read(&out).unwrap(), f);
    assert!(out.contains("<dc:subject>") && out.contains("<lr:hierarchicalSubject>"));
    let cleared = update(Some(&out), &Fields::default()).unwrap();
    assert_eq!(read(&cleared).unwrap(), Fields::default());
    assert!(cleared.contains("</rdf:Description>"));
    let plain = update(Some(LIGHTROOM), &Fields::default()).unwrap();
    assert!(plain.contains("<crs:ToneCurvePV2012>") && !plain.contains("rdf:Bag"));
}

#[test]
fn fresh_packet_layout() {
    let f = fields(Some(3), Some("Red"), &["places|Norway"]);
    let expected = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/" x:xmptk="Negative Room">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:xmp="http://ns.adobe.com/xap/1.0/"
    xmlns:dc="http://purl.org/dc/elements/1.1/"
    xmlns:lr="http://ns.adobe.com/lightroom/1.0/"
    xmp:Rating="3"
    xmp:Label="Red">
   <dc:subject>
    <rdf:Bag>
     <rdf:li>Norway</rdf:li>
     <rdf:li>places</rdf:li>
    </rdf:Bag>
   </dc:subject>
   <lr:hierarchicalSubject>
    <rdf:Bag>
     <rdf:li>places|Norway</rdf:li>
    </rdf:Bag>
   </lr:hierarchicalSubject>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>
"#;
    assert_eq!(update(None, &f).unwrap(), expected);
}

#[test]
fn self_closing_description_gains_children() {
    let src = "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"><rdf:Description/></rdf:RDF></x:xmpmeta>";
    let f = fields(None, None, &["x"]);
    let out = update(Some(src), &f).unwrap();
    assert_eq!(read(&out).unwrap(), f);
    assert!(
        out.ends_with("</rdf:Description></rdf:RDF></x:xmpmeta>"),
        "{out}"
    );
}

#[test]
fn refuses_what_it_cannot_parse() {
    for bad in [
        "<x:xmpmeta><rdf:RDF>",
        "<a></b>",
        "not xml at all",
        "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"/>",
    ] {
        assert!(update(Some(bad), &Fields::default()).is_err(), "{bad}");
        assert!(read(bad).is_err(), "{bad}");
    }
}

#[test]
fn merge_takes_each_sides_changes() {
    let base = fields(Some(2), Some("Red"), &["a", "b"]);
    let ours = fields(Some(4), Some("Red"), &["a", "b", "mine"]);
    let theirs = fields(Some(2), Some("Blue"), &["b", "theirs"]);
    let m = merge(&base, &ours, &theirs, true);
    assert_eq!(m, fields(Some(4), Some("Blue"), &["b", "mine", "theirs"]));
    let both = fields(Some(1), Some("Blue"), &[]);
    assert_eq!(merge(&base, &ours, &both, true).rating, Some(4));
    assert_eq!(merge(&base, &ours, &both, false).rating, Some(1));
    let import = merge(&Fields::default(), &Fields::default(), &theirs, false);
    assert_eq!(import, theirs);
}
