//! XML structure and tags (`XML/Tags.xml`, `XML/BackingStory.xml`, `XML/Mapping.xml` and the
//! `XMLElement`s in the stories).
//!
//! The backing story holds the root and the elements under it. An element that stands for a story
//! or an object appears there (or in its parent's story) empty, naming it in `XMLContent`; a
//! story's element appears again around the text in that story's own part, under the same `Self`.
//! So the structure is read first, following those references, and the stories then look their
//! elements up by `Self` as their text is read.

use std::collections::{HashMap, HashSet};

use pliego_doc::{CharFormat, Document, Item, ItemId, XmlContent, XmlElement, XmlSettings, XmlTag};

use super::story::StoryBuilder;
use super::{El, Importer};
use crate::names;

/// References are followed from story to story this deep; an element further in goes under the root.
const MAX_LEVELS: usize = 128;

#[derive(Default)]
pub(super) struct XmlImport {
    settings: XmlSettings,
    /// Element `Self` → its id (the root's is 0).
    ids: HashMap<String, u64>,
    /// Element id → the `Self` its `XMLContent` names.
    contents: Vec<(u64, String)>,
}

/// The tag a `MarkupTag` (or a tag's `Self`) names.
fn tag_name(reference: &str) -> String {
    names::unescape_id(reference.strip_prefix("XMLTag/").unwrap_or(reference))
}

/// `XMLContent`, unless it names nothing.
fn content_of(e: &El) -> Option<&str> {
    e.get("XMLContent").filter(|c| !c.is_empty() && *c != "n")
}

/// The `XMLElement`s in `e` that are in no other one, in order.
fn nested<'a>(e: &'a El, out: &mut Vec<&'a El>) {
    for c in e.elements() {
        if c.local() == "XMLElement" { out.push(c) } else { nested(c, out) }
    }
}

/// Every element's own text, by `Self`: the outermost elements of each story.
type StoryElements<'a> = HashMap<&'a str, &'a El>;

impl Importer<'_> {
    pub(super) fn xml_structure(&mut self, top: &[El]) {
        for t in top.iter().filter(|e| e.local() == "XMLTag") {
            let name = t.get("Name").map_or_else(|| tag_name(t.get("Self").unwrap_or("")), str::to_string);
            let color = match t.prop_el("TagColor") {
                Some(c) if c.get("type") == Some("list") => {
                    let v: Vec<f64> = c.find_all("ListItem").filter_map(|i| i.text_content().trim().parse().ok()).collect();
                    if let [r, g, b] = v[..] { Some([r as u8, g as u8, b as u8]) } else { None }
                }
                Some(c) => names::tag_color_in(c.text_content().trim()),
                None => None,
            };
            self.xml.settings.tags.push(XmlTag { name, color: color.unwrap_or(pliego_doc::LAYER_COLORS[0].1) });
        }
        self.xml_maps(top);
        let mut texts = StoryElements::new();
        let stories: Vec<&El> = top.iter().filter(|e| e.local() == "Story").collect();
        for s in &stories {
            for e in s.elements().filter(|e| e.local() == "XMLElement") {
                if let Some(me) = e.get("Self") {
                    texts.entry(me).or_insert(e);
                }
            }
        }
        let mut roots = Vec::new();
        top.iter().filter(|e| e.local() == "XmlStory").for_each(|s| nested(s, &mut roots));
        if let Some(root) = roots.first() {
            self.xml.settings.root = tag_name(root.get("MarkupTag").unwrap_or(""));
            self.xml.settings.root_attributes = self.xml_attributes(root);
            if let Some(me) = root.get("Self") {
                self.xml.ids.insert(me.to_string(), 0);
            }
            self.xml_children(root, 0, &texts, 0);
        }
        // Elements the backing story doesn't lead to: files cut out of a larger one have them.
        for s in stories {
            self.xml_children(s, 0, &texts, 0);
        }
    }

    fn xml_maps(&mut self, top: &[El]) {
        for m in top.iter().filter(|e| matches!(e.local(), "XMLImportMap" | "XMLExportMap")) {
            let (Some(tag), Some(style)) = (m.get("MarkupTag").map(tag_name), m.get("MappedStyle")) else { continue };
            let (style, map) = if style.starts_with("CharacterStyle/") {
                (self.char_style_ref(style), &mut self.xml.settings.char_style_map)
            } else if style.starts_with("ParagraphStyle/") {
                (self.para_style_ref(style), &mut self.xml.settings.style_map)
            } else {
                continue;
            };
            if !map.iter().any(|(s, t)| *s == style && *t == tag) {
                map.push((style, tag));
            }
        }
    }

    fn xml_attributes(&self, e: &El) -> Vec<(String, String)> {
        e.find_all("XMLAttribute").filter_map(|a| Some((a.get("Name")?.to_string(), a.get("Value").unwrap_or("").to_string()))).collect()
    }

    /// List the elements in `e` (one of the element `parent`'s two places, or a story) under it.
    fn xml_children(&mut self, e: &El, parent: u64, texts: &StoryElements, level: usize) {
        if level > MAX_LEVELS {
            return;
        }
        let mut found = Vec::new();
        nested(e, &mut found);
        for c in found {
            let Some(me) = c.get("Self") else { continue };
            if self.xml.ids.contains_key(me) {
                continue;
            }
            let id = self.xml.settings.elements.len() as u64 + 1;
            self.xml.ids.insert(me.to_string(), id);
            let text = texts.get(me).copied().filter(|t| !std::ptr::eq(*t, c));
            let mut attributes = self.xml_attributes(c);
            for a in text.map(|t| self.xml_attributes(t)).unwrap_or_default() {
                if !attributes.iter().any(|(n, _)| *n == a.0) {
                    attributes.push(a);
                }
            }
            if let Some(content) = content_of(c) {
                self.xml.contents.push((id, content.to_string()));
            }
            let tag = tag_name(c.get("MarkupTag").unwrap_or(""));
            self.xml.settings.elements.push(XmlElement { id, tag, parent, attributes, ..Default::default() });
            self.xml_children(c, id, texts, level + 1);
            if let Some(t) = text {
                self.xml_children(t, id, texts, level + 1);
            }
        }
    }

    /// The format of the text in the `XMLElement` `c`: `cf`, tagged, unless the element is the
    /// story's own.
    pub(super) fn xml_element_start(&self, c: &El, b: &mut StoryBuilder, cf: &CharFormat) -> CharFormat {
        b.xml_starts.push(b.text.len());
        let mut f = cf.clone();
        if content_of(c).and_then(|s| self.story_ids.get(s)) != Some(&b.id) {
            f.over.xml_tag = Some(tag_name(c.get("MarkupTag").unwrap_or("")));
            f.over.xml_element = c.get("Self").and_then(|s| self.xml.ids.get(s)).copied().filter(|id| *id != 0);
        }
        f
    }

    pub(super) fn xml_element_end(&mut self, c: &El, b: &mut StoryBuilder) {
        b.last.over.xml_tag = None;
        b.last.over.xml_element = None;
        let start = b.xml_starts.pop().unwrap_or(0);
        // An element with no text here that follows some of its parent's.
        let follows = b.text.len() == start && b.xml_starts.last().is_some_and(|parent| *parent < start);
        if follows && let Some(id) = c.get("Self").and_then(|s| self.xml.ids.get(s)) {
            let at = (*id as usize).checked_sub(1);
            if let Some(e) = at.and_then(|i| self.xml.settings.elements.get_mut(i)) {
                e.after_text = true;
            }
        }
    }

    /// Join the elements to the stories and objects they name, and tag those.
    pub(super) fn place_xml(&mut self, d: &mut Document) {
        let mut xml = std::mem::take(&mut self.xml.settings);
        let mut tags: HashMap<ItemId, String> = HashMap::new();
        let mut taken: HashSet<XmlContent> = HashSet::new();
        let mut unknown = 0;
        for (id, content) in std::mem::take(&mut self.xml.contents) {
            let Some(e) = (id as usize).checked_sub(1).and_then(|i| xml.elements.get_mut(i)) else { continue };
            let content = self.xml_content(&content, d).filter(|c| taken.insert(*c));
            let Some(content) = content else {
                unknown += 1;
                continue;
            };
            e.content = Some(content);
            let item = match content {
                XmlContent::Item(i) | XmlContent::Graphic(i) => Some(i),
                XmlContent::Story(s) => d.story(s).and_then(|s| s.frames.first().copied()),
            };
            if let Some(i) = item {
                tags.entry(i).or_insert_with(|| e.tag.clone());
            }
        }
        if unknown > 0 {
            self.warnings
                .push(format!("{unknown} XML element(s) name a table or an object that is not kept by itself; the elements were kept without it"));
        }
        if !tags.is_empty() {
            d.update_items(|i: &Item| tags.contains_key(&i.id), |i| i.xml_tag = tags.get(&i.id).cloned().unwrap_or_default());
        }
        d.xml = xml;
    }

    fn xml_content(&self, me: &str, d: &Document) -> Option<XmlContent> {
        if let Some(id) = self.story_ids.get(me) {
            return d.story(*id).map(|s| XmlContent::Story(s.id));
        }
        if let Some(id) = self.graphic_items.get(me) {
            return Some(XmlContent::Graphic(*id));
        }
        self.item_ids.get(me).map(|id| XmlContent::Item(*id))
    }
}
