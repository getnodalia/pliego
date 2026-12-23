use pliego_doc::{ItemId, StoryId, XmlContent};

use super::*;

const NS: &str = r#"xmlns:idPkg="http://ns.adobe.com/AdobeInDesign/idml/1.0/packaging" DOMVersion="14.0""#;
const PATH: &str = r#"<Properties><PathGeometry><GeometryPathType PathOpen="false"><PathPointArray><PathPointType Anchor="0 0" LeftDirection="0 0" RightDirection="0 0"/><PathPointType Anchor="0 90" LeftDirection="0 90" RightDirection="0 90"/><PathPointType Anchor="90 90" LeftDirection="90 90" RightDirection="90 90"/><PathPointType Anchor="90 0" LeftDirection="90 0" RightDirection="90 0"/></PathPointArray></GeometryPathType></PathGeometry></Properties>"#;
const PSR: &str = r#"<ParagraphStyleRange AppliedParagraphStyle="ParagraphStyle/$ID/NormalParagraphStyle">"#;
const CSR: &str = r#"<CharacterStyleRange AppliedCharacterStyle="CharacterStyle/$ID/[No character style]">"#;

fn text(t: &str) -> String {
    format!("{CSR}{t}</CharacterStyleRange>")
}

/// A document laid out as InDesign does it: a `module` with a story of its own, in no frame,
/// that holds only the elements of the picture and the two framed stories.
fn structured() -> Vec<u8> {
    let designmap = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Document {NS} Self="d" StoryList="s1 s2 s3 bs" Name="a.indd"><idPkg:Graphic src="Resources/Graphic.xml"/><idPkg:Styles src="Resources/Styles.xml"/><idPkg:Tags src="XML/Tags.xml"/><idPkg:Mapping src="XML/Mapping.xml"/><Layer Self="L1" Name="Layer 1" Visible="true" Locked="false"/><idPkg:Spread src="Spreads/Spread_sp1.xml"/><idPkg:BackingStory src="XML/BackingStory.xml"/><idPkg:Story src="Stories/Story_s1.xml"/><idPkg:Story src="Stories/Story_s2.xml"/><idPkg:Story src="Stories/Story_s3.xml"/></Document>"#
    );
    let spread = format!(
        r#"<idPkg:Spread {NS}><Spread Self="sp1" PageCount="1" ItemTransform="1 0 0 1 0 0"><Page Self="p1" GeometricBounds="0 0 600 400" ItemTransform="1 0 0 1 0 -300"/><Rectangle Self="r1" ItemLayer="L1" ItemTransform="1 0 0 1 10 -290">{PATH}</Rectangle><TextFrame Self="f2" ParentStory="s2" ItemLayer="L1" ItemTransform="1 0 0 1 10 -190">{PATH}</TextFrame><TextFrame Self="f3" ParentStory="s3" ItemLayer="L1" ItemTransform="1 0 0 1 10 -90">{PATH}</TextFrame></Spread></idPkg:Spread>"#
    );
    let tag = |n: &str, c: &str| {
        format!(r#"<XMLTag Self="XMLTag/{n}" Name="{n}"><Properties><TagColor type="enumeration">{c}</TagColor></Properties></XMLTag>"#)
    };
    let tags =
        [("Root", "LightBlue"), ("module", "BrickRed"), ("picture", "GridOrange"), ("title", "Red"), ("body", "Charcoal"), ("article", "Blue")];
    let tags: String = tags.iter().chain(&[("bold", "OliveGreen"), ("note", "Green")]).map(|(n, c)| tag(n, c)).collect();
    let backing = format!(
        r#"<XmlStory Self="bs">{PSR}{}</ParagraphStyleRange></XmlStory>"#,
        text(
            "<Content>\u{FEFF}</Content><XMLElement Self=\"di3\" MarkupTag=\"XMLTag/Root\"><XMLElement Self=\"di3i1\" MarkupTag=\"XMLTag/module\" XMLContent=\"s1\"><XMLAttribute Self=\"a1\" Name=\"issue\" Value=\"206\"/></XMLElement><XMLAttribute Self=\"a0\" Name=\"version\" Value=\"2\"/></XMLElement><Content>\u{FEFF}</Content>"
        )
    );
    let s1 = format!(
        r#"<Story Self="s1"><XMLElement Self="di3i1" MarkupTag="XMLTag/module" XMLContent="s1">{PSR}{}</ParagraphStyleRange></XMLElement></Story>"#,
        text(
            r#"<XMLElement Self="di3i1i1" MarkupTag="XMLTag/picture" XMLContent="r1"><XMLAttribute Self="a2" Name="href" Value="a &amp; b"/><XMLAttribute Self="a3" Name="style" Value="wide"/></XMLElement><XMLElement Self="di3i1i2" MarkupTag="XMLTag/title" XMLContent="s2"/><XMLElement Self="di3i1i3" MarkupTag="XMLTag/body" XMLContent="s3"/>"#
        )
    );
    let s2 = format!(
        r#"<Story Self="s2"><XMLElement Self="di3i1i2" MarkupTag="XMLTag/title" XMLContent="s2">{PSR}{}</ParagraphStyleRange></XMLElement></Story>"#,
        text(r#"<Content>Headline</Content><XMLElement Self="di3i1i2i1" MarkupTag="XMLTag/note"/>"#)
    );
    // Two paragraphs in `article`, `bold` further in, and the returns after it outside.
    let s3 = format!(
        r#"<Story Self="s3"><XMLElement Self="di3i1i3" MarkupTag="XMLTag/body" XMLContent="s3">{PSR}{CSR}</CharacterStyleRange><XMLElement Self="di3i1i3i1" MarkupTag="XMLTag/article">{}<XMLElement Self="di3i1i3i1i1" MarkupTag="XMLTag/bold">{}</XMLElement>{}<XMLAttribute Self="a4" Name="lang" Value="es"/></XMLElement>{}<XMLElement Self="di3i1i3i2" MarkupTag="XMLTag/note">{}</XMLElement></ParagraphStyleRange></XMLElement></Story>"#,
        text("<Content>One </Content>"),
        text("<Content>two</Content>"),
        text("<Content> three</Content><Br/><Content>Four</Content>"),
        text("<Br/><Br/>"),
        text("<Content>Five</Content>"),
    );
    let part = |kind: &str, inner: &str| format!("<idPkg:{kind} {NS}>{inner}</idPkg:{kind}>");
    zip_files(&[
        ("designmap.xml", &designmap),
        ("Resources/Graphic.xml", GRAPHIC),
        ("Resources/Styles.xml", STYLES),
        ("XML/Tags.xml", &part("Tags", &tags)),
        (
            "XML/Mapping.xml",
            &part(
                "Mapping",
                r#"<XMLImportMap Self="m1" MarkupTag="XMLTag/bold" MappedStyle="CharacterStyle/Strong"/><XMLImportMap Self="m2" MarkupTag="XMLTag/title" MappedStyle="ParagraphStyle/$ID/NormalParagraphStyle"/>"#,
            ),
        ),
        ("XML/BackingStory.xml", &part("BackingStory", &backing)),
        ("Spreads/Spread_sp1.xml", &spread),
        ("Stories/Story_s1.xml", &part("Story", &s1)),
        ("Stories/Story_s2.xml", &part("Story", &s2)),
        ("Stories/Story_s3.xml", &part("Story", &s3)),
    ])
}

fn open(bytes: &[u8]) -> Document {
    import_idml_with(bytes, &|_| None).unwrap()
}

/// The elements as `tag(parent)[attributes]content`, with ids that don't change between files.
fn outline(d: &Document) -> Vec<String> {
    let name = |id: u64| d.xml.elements.iter().find(|e| e.id == id).map_or("-", |e| e.tag.as_str());
    let of = |e: &pliego_doc::XmlElement| {
        let attributes: Vec<String> = e.attributes.iter().map(|(n, v)| format!("{n}={v}")).collect();
        let content = match e.content {
            Some(XmlContent::Story(s)) => format!(" story:{}", d.story(s).unwrap().text.escape_default()),
            Some(XmlContent::Item(i)) => format!(" item:{}", d.item(i).unwrap().xml_tag),
            Some(XmlContent::Graphic(_)) => " graphic".into(),
            None => String::new(),
        };
        format!("{}({})[{}]{content}{}", e.tag, name(e.parent), attributes.join(","), if e.after_text { " after" } else { "" })
    };
    d.xml.elements.iter().map(of).collect()
}

/// A story's runs as `text:tag(element's parent)`.
fn runs(d: &Document, story: StoryId) -> Vec<String> {
    let s = d.story(story).unwrap();
    let element = |id: Option<u64>| d.xml.elements.iter().find(|e| Some(e.id) == id);
    let up = |id: Option<u64>| element(id).and_then(|e| element(Some(e.parent))).map_or("-", |e| e.tag.as_str());
    s.runs().map(|(r, f)| format!("{}:{}({})", s.text[r].escape_default(), f.over.xml_tag.as_deref().unwrap_or(""), up(f.over.xml_element))).collect()
}

fn story_with(d: &Document, text: &str) -> StoryId {
    d.stories.values().find(|s| s.text.contains(text)).unwrap().id
}

#[test]
fn an_indesign_structure_is_read_and_written_back_whole() {
    let d = open(&structured());
    let elements = [
        "module(-)[issue=206] story:",
        "picture(module)[href=a & b,style=wide] item:picture",
        "title(module)[] story:Headline",
        "note(title)[] after",
        "body(module)[] story:One two three\\nFour\\n\\nFive",
        "article(body)[lang=es]",
        "bold(article)[]",
        "note(body)[]",
    ];
    let text = ["One :article(body)", "two:bold(article)", " three\\nFour:article(body)", "\\n\\n:(-)", "Five:note(body)"];
    let tags = ["Root", "module", "picture", "title", "body", "article", "bold", "note"];
    let check = |d: &Document| {
        assert_eq!((d.xml.root.as_str(), &d.xml.root_attributes[..]), ("Root", &[("version".to_string(), "2".to_string())][..]));
        assert_eq!(d.xml.tags.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), tags);
        assert_eq!(outline(d), elements);
        assert_eq!(runs(d, story_with(d, "One")), text);
        assert_eq!(d.xml.char_style_map, [("Strong".to_string(), "bold".to_string())]);
        assert_eq!(d.xml.style_map, [("[Basic Paragraph]".to_string(), "title".to_string())]);
        // The Tags panel sees the frames tagged.
        let frame = d.story(story_with(d, "Headline")).unwrap().frames[0];
        assert_eq!(d.item(frame).unwrap().xml_tag, "title");
    };
    check(&d);
    let bytes = export_idml(&d);
    let again = open(&bytes);
    check(&again);
    assert_eq!(again.xml.tags, d.xml.tags, "the tags keep their colours");
    assert!(zip_text(&bytes, "XML/Tags").contains(">BrickRed<"));
    // Each element's `Self` is written in both of its places.
    let (backing, stories) = (zip_text(&bytes, "XML/BackingStory"), zip_text(&bytes, "Stories/"));
    assert!(
        backing.contains(r#"Self="di3i1" MarkupTag="XMLTag/module""#) && stories.contains(r#"Self="di3i1" MarkupTag="XMLTag/module""#),
        "{backing}"
    );
    assert_eq!(stories.matches(r#"MarkupTag="XMLTag/article""#).count(), 1, "one element over two paragraphs stays one: {stories}");
}

#[test]
fn edited_tags_are_the_ones_written() {
    let mut d = open(&structured());
    let sid = story_with(&d, "One");
    // "Four" becomes a new element in the article, "two" is taken out of `bold`.
    let story = d.story_mut(sid).unwrap();
    let at = story.text.find("Four").unwrap();
    story.format_chars(at..at + 4, |f| f.over.xml_tag = Some("term".into()));
    let at = story.text.find("two").unwrap();
    story.format_chars(at..at + 3, |f| f.over.xml_tag = Some(String::new()));
    // The headline's frame gets another tag and the picture loses its own.
    let headline = d.story(story_with(&d, "Headline")).unwrap().frames[0];
    d.item_mut(headline).unwrap().xml_tag = "body".into();
    let picture = d.xml.elements.iter().find_map(|e| if let Some(XmlContent::Item(i)) = e.content { Some(i) } else { None }).unwrap();
    d.item_mut(picture).unwrap().xml_tag.clear();
    let again = open(&export_idml(&d));
    let got = outline(&again);
    assert!(got.contains(&"body(module)[] story:Headline".to_string()) && !got.iter().any(|e| e.starts_with("picture")), "{got:?}");
    assert_eq!(runs(&again, story_with(&again, "One")), ["One two three\\n:article(body)", "Four:term(article)", "\\n\\n:(-)", "Five:note(body)"]);
    assert!(again.xml.tags.iter().any(|t| t.name == "term"), "a tag in use is listed");
}

#[test]
fn tags_made_here_become_elements_under_the_root() {
    let mut d = open(&structured());
    d.xml = Default::default();
    for s in d.stories.clone().into_keys() {
        let story = d.story_mut(s).unwrap();
        let all = 0..story.text.len();
        story.format_chars(all, |f| (f.over.xml_tag, f.over.xml_element) = (None, None));
    }
    let ids: Vec<ItemId> = d.all_items();
    for i in &ids {
        d.item_mut(*i).unwrap().xml_tag.clear();
    }
    assert!(!zip_text(&export_idml(&d), "").contains("XMLElement"), "nothing tagged: nothing written");
    assert!(!zip_text(&export_idml(&d), "designmap").contains("XML/"));
    // A frame, and text in a story whose frame is not tagged.
    d.item_mut(d.story(story_with(&d, "Headline")).unwrap().frames[0]).unwrap().xml_tag = "head".into();
    d.story_mut(story_with(&d, "One")).unwrap().format_chars(4..7, |f| f.over.xml_tag = Some("term".into()));
    let again = open(&export_idml(&d));
    assert_eq!(outline(&again), ["head(-)[] story:Headline", "Story(-)[] story:One two three\\nFour\\n\\nFive", "term(Story)[]"]);
    assert_eq!(runs(&again, story_with(&again, "One")), ["One :(-)", "two:term(Story)", " three\\nFour\\n\\nFive:(-)"]);
}

#[test]
fn a_broken_structure_is_written_without_a_crash() {
    let mut d = open(&structured());
    let n = d.xml.elements.len() as u64;
    // Parents that come later, that are the element itself or that are not there.
    for (i, e) in d.xml.elements.iter_mut().enumerate() {
        e.parent = [n, e.id, 999, u64::MAX][i % 4];
    }
    let again = open(&export_idml(&d));
    assert_eq!(again.story(story_with(&again, "One")).unwrap().text, "One two three\nFour\n\nFive");
    // Text pasted from a story keeps its tag in another.
    let mut d = open(&structured());
    let bold = d.xml.elements.iter().find(|e| e.tag == "bold").unwrap().id;
    d.story_mut(story_with(&d, "Headline")).unwrap().format_chars(0..4, |f| {
        f.over.xml_tag = Some("bold".into());
        f.over.xml_element = Some(bold);
    });
    let again = open(&export_idml(&d));
    assert_eq!(runs(&again, story_with(&again, "Headline")), ["Head:bold(title)", "line:(-)"]);
}
