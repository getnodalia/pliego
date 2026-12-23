//! The XML structure: `XML/Tags.xml`, `XML/BackingStory.xml`, `XML/Mapping.xml` and the
//! `XMLElement`s around the text of the stories (see `import::xml_structure` for how the parts
//! refer to each other).

use std::collections::{HashMap, HashSet};

use pliego_doc::{CharFormat, Document, Item, ItemId, Story, StoryId, XmlContent};

use super::common::{p, pkg_root, uid, with_props};
use super::{CHAR_BUILTINS, El, Ex, NO_CHAR_ID, Node, PARA_BUILTINS, document, escape_id, names, num};

/// The root element's `Self`; the others' add `i` and their number under it, as InDesign's do.
const ROOT: &str = "di3";
/// Elements nested deeper than this are written under their story's element.
const MAX_LEVELS: usize = 64;

/// An element to write.
struct Elem {
    tag: String,
    parent: Option<usize>,
    attributes: Vec<(String, String)>,
    content: Option<XmlContent>,
    after_text: bool,
    me: String,
}

/// An element some text is in.
#[derive(Clone, PartialEq)]
pub(super) enum Key {
    /// One of [`Structure::elems`].
    Elem(usize),
    /// Text tagged with no element of its own.
    Tag(String),
}

/// A paragraph's `CharacterStyleRange` (or a source or change around one).
pub(super) struct Piece {
    pub para: usize,
    /// The elements it is in, outermost first, below the one being written.
    pub chain: Vec<Key>,
    /// Its link, an index in `Document::hyperlinks`.
    pub link: Option<usize>,
    pub el: El,
}

#[derive(Default)]
pub(super) struct Structure {
    /// There is a structure, or tags, to write.
    on: bool,
    /// Each after its parent.
    elems: Vec<Elem>,
    children: HashMap<Option<usize>, Vec<usize>>,
    /// Element id in the document → index in `elems`; one that isn't written goes by its parent.
    by_id: HashMap<u64, Option<usize>>,
    stories: HashMap<StoryId, usize>,
    /// Elements written around their text.
    in_text: HashSet<usize>,
    written: HashSet<usize>,
    /// The last number given to a child of each element.
    numbers: HashMap<String, u32>,
    /// The elements around the text being written, outermost first.
    open: Vec<usize>,
    graphics: HashMap<ItemId, String>,
    /// Tags in use that the document doesn't list.
    more_tags: Vec<String>,
    story_self: String,
}

impl Structure {
    fn child_self(&mut self, parent: &str) -> String {
        let n = self.numbers.entry(parent.to_string()).or_insert(0);
        *n += 1;
        format!("{parent}i{n}")
    }

    fn add(&mut self, mut e: Elem) -> usize {
        let parent = e.parent.and_then(|i| self.elems.get(i)).map_or_else(|| ROOT.to_string(), |p| p.me.clone());
        e.me = self.child_self(&parent);
        let i = self.elems.len();
        if let Some(XmlContent::Story(s)) = e.content {
            self.stories.insert(s, i);
        }
        self.children.entry(e.parent).or_default().push(i);
        self.elems.push(e);
        i
    }

    /// The elements from the root's child down to `i`, or none if they are nested too deep.
    fn path(&self, i: usize) -> Option<Vec<usize>> {
        let mut path = vec![i];
        let mut at = i;
        while let Some(up) = self.elems.get(at)?.parent {
            path.push(up);
            at = up;
            if path.len() > MAX_LEVELS {
                return None;
            }
        }
        path.reverse();
        Some(path)
    }

    /// The elements the document's element `id` puts text in, below those in `open`. None: it is
    /// not one of theirs (text pasted from another story).
    fn below(&self, id: u64, open: &[usize]) -> Option<Vec<usize>> {
        let i = (*self.by_id.get(&id)?)?;
        let inner = self.path(i)?.strip_prefix(open)?.to_vec();
        let other_story = |i: &usize| self.elems.get(*i).is_some_and(|e| matches!(e.content, Some(XmlContent::Story(_))));
        (!inner.iter().any(other_story)).then_some(inner)
    }

    fn chain(&self, f: &CharFormat) -> Vec<Key> {
        let tag = f.over.xml_tag.as_deref();
        let id = f.over.xml_element.unwrap_or(0);
        let mut chain = self.below(id, &self.open).unwrap_or_default();
        match tag {
            // Untagged since: out of its innermost element.
            Some("") | None => {
                if tag.is_some() {
                    chain.pop();
                }
                chain.into_iter().map(Key::Elem).collect()
            }
            Some(t) => {
                let same = chain.last().and_then(|i| self.elems.get(*i)).is_some_and(|e| e.tag == t);
                let new = (!same).then(|| Key::Tag(t.to_string()));
                chain.into_iter().map(Key::Elem).chain(new).collect()
            }
        }
    }
}

/// Every run's format in a story and the cells of its tables.
fn formats<'a>(s: &'a Story, out: &mut Vec<&'a CharFormat>, level: usize) {
    out.extend(s.runs().map(|(_, f)| f));
    if level < 16 {
        s.tables.values().flat_map(|t| t.cells.iter()).for_each(|c| formats(&c.text, out, level + 1));
    }
}

/// The document's objects in reading order: by spread and page, then down and across.
fn objects(d: &Document) -> Vec<&Item> {
    let mut keyed: Vec<((usize, i64, i64), &Item)> = Vec::new();
    for (si, sp) in d.spreads.iter().enumerate() {
        let first = d.first_page_of_spread(si);
        for top in &sp.items {
            top.walk(&mut |it| {
                let b = it.bounds();
                keyed.push(((first + sp.page_at_x(b.center().x).unwrap_or(0), (b.y0 * 10.0) as i64, (b.x0 * 10.0) as i64), it));
            });
        }
    }
    keyed.sort_by_key(|(k, _)| *k);
    let mut out: Vec<&Item> = keyed.into_iter().map(|(_, i)| i).collect();
    d.parents.iter().flat_map(|s| s.items.iter()).for_each(|top| top.walk(&mut |it| out.push(it)));
    out.extend(d.anchored_items().into_iter().map(|(_, i)| i));
    out
}

impl Ex<'_> {
    /// Work out the elements to write: the document's, with the tags their frames have now, and
    /// one for each tagged frame or story that has none.
    pub(super) fn xml_prepare(&mut self) {
        let d = self.d;
        let objects = objects(d);
        let mut texts: HashMap<StoryId, Vec<&CharFormat>> = HashMap::new();
        for s in d.stories.values() {
            let mut v = Vec::new();
            formats(s, &mut v, 0);
            v.retain(|f| f.over.xml_tag.as_deref().is_some_and(|t| !t.is_empty()) || f.over.xml_element.is_some_and(|i| i != 0));
            if !v.is_empty() {
                texts.insert(s.id, v);
            }
        }
        if d.xml.is_empty() && texts.is_empty() && objects.iter().all(|i| i.xml_tag.is_empty()) {
            return;
        }
        self.xml.on = true;
        self.xml.story_self = self.fresh();
        self.xml_elements(&objects);
        for i in objects.iter().filter(|i| !i.xml_tag.is_empty()) {
            let content = i.text_frame().map_or(XmlContent::Item(i.id), |t| XmlContent::Story(t.story));
            let there = |e: &Elem| e.content == Some(content) || e.content == Some(XmlContent::Graphic(i.id));
            if !self.xml.elems.iter().any(there) {
                self.xml.add(new_element(&i.xml_tag, content));
            }
        }
        for id in d.stories.keys().filter(|id| texts.contains_key(id)) {
            // InDesign tags a story with `Story` when only text in it is tagged.
            if !self.xml.stories.contains_key(id) {
                self.xml.add(new_element("Story", XmlContent::Story(*id)));
            }
        }
        for (id, formats) in &texts {
            let open = self.xml.stories.get(id).and_then(|i| self.xml.path(*i)).unwrap_or_default();
            let inner: Vec<usize> = formats.iter().filter_map(|f| self.xml.below(f.over.xml_element?, &open)).flatten().collect();
            self.xml.in_text.extend(inner);
        }
        let graphics: Vec<ItemId> =
            self.xml.elems.iter().filter_map(|e| if let Some(XmlContent::Graphic(i)) = e.content { Some(i) } else { None }).collect();
        for i in graphics {
            let me = self.fresh();
            self.xml.graphics.insert(i, me);
        }
        let used = self.xml.elems.iter().map(|e| e.tag.clone()).chain([self.xml_root()]);
        let used = used.chain(texts.values().flatten().filter_map(|f| f.over.xml_tag.clone()));
        let used = used.chain(d.xml.style_map.iter().chain(&d.xml.char_style_map).map(|(_, t)| t.clone()));
        let mut more: Vec<String> = used.filter(|t| !t.is_empty() && !d.xml.tags.iter().any(|x| x.name == *t)).collect();
        more.sort();
        more.dedup();
        self.xml.more_tags = more;
    }

    /// The document's own elements, leaving out those whose story or object is gone or untagged.
    fn xml_elements(&mut self, objects: &[&Item]) {
        let d = self.d;
        let tag_of: HashMap<ItemId, &str> = objects.iter().map(|i| (i.id, i.xml_tag.as_str())).collect();
        let mut frames: HashMap<StoryId, Vec<&str>> = HashMap::new();
        for i in objects {
            if let Some(t) = i.text_frame() {
                frames.entry(t.story).or_default().push(&i.xml_tag);
            }
        }
        let mut taken = HashSet::new();
        for e in &d.xml.elements {
            let parent = self.xml.by_id.get(&e.parent).copied().flatten();
            let tag = match e.content {
                None => Some(e.tag.as_str()),
                Some(XmlContent::Item(i) | XmlContent::Graphic(i)) => tag_of.get(&i).copied(),
                Some(XmlContent::Story(s)) => match frames.get(&s) {
                    Some(tags) => tags.iter().copied().find(|t| !t.is_empty()),
                    // A story in no frame keeps the tag it had.
                    None => d.story(s).map(|_| e.tag.as_str()),
                },
            };
            let tag = tag.filter(|t| !t.is_empty()).filter(|_| e.content.is_none_or(|c| taken.insert(c)));
            let i = match tag {
                Some(tag) => Some(self.xml.add(Elem {
                    tag: tag.to_string(),
                    parent,
                    attributes: e.attributes.clone(),
                    content: e.content,
                    after_text: e.after_text,
                    me: String::new(),
                })),
                None => parent,
            };
            self.xml.by_id.insert(e.id, i);
        }
    }

    fn xml_root(&self) -> String {
        if self.d.xml.root.is_empty() { "Root".into() } else { self.d.xml.root.clone() }
    }

    pub(super) fn xml_graphic_self(&self, frame: ItemId) -> Option<String> {
        self.xml.graphics.get(&frame).cloned()
    }

    /// The backing story's `Self`.
    pub(super) fn xml_story_self(&self) -> Option<String> {
        self.xml.on.then(|| self.xml.story_self.clone())
    }

    pub(super) fn xml_chain(&self, f: &CharFormat) -> Vec<Key> {
        if self.xml_off || !self.xml.on { Vec::new() } else { self.xml.chain(f) }
    }

    /// Text further in (a table's cells) is inside `chain` too. Returns what [`Self::xml_leave`] takes.
    pub(super) fn xml_enter(&mut self, chain: &[Key]) -> Vec<usize> {
        let outer = self.xml.open.clone();
        self.xml.open.extend(chain.iter().filter_map(|k| if let Key::Elem(i) = k { Some(*i) } else { None }));
        outer
    }

    pub(super) fn xml_leave(&mut self, outer: Vec<usize>) {
        self.xml.open = outer;
    }

    /// A document story's paragraphs, inside the story's own element if it has one.
    pub(super) fn story_blocks(&mut self, s: &Story) -> Vec<El> {
        let Some(i) = self.xml.stories.get(&s.id).copied() else { return self.story_paras(s) };
        self.xml.open = self.xml.path(i).unwrap_or_default();
        let paras = self.story_paras(s);
        self.xml.open.clear();
        let mut el = self.xml_open(&Key::Elem(i), "");
        el.children.splice(0..0, paras.into_iter().map(Node::El));
        self.xml_add_empty(&mut el, i, true);
        vec![el]
    }

    /// An `XMLElement` for `key` with its attributes, inside the element whose `Self` is `parent`.
    fn xml_open(&mut self, key: &Key, parent: &str) -> El {
        let (me, tag, content, attributes) = match key {
            Key::Tag(t) => (self.xml.child_self(parent), t.clone(), None, Vec::new()),
            Key::Elem(i) => {
                // Text of one element that is no longer in one piece is written as several.
                let again = !self.xml.written.insert(*i);
                let new = again.then(|| self.xml.child_self(parent));
                match self.xml.elems.get(*i) {
                    Some(e) => (new.unwrap_or_else(|| e.me.clone()), e.tag.clone(), e.content, e.attributes.clone()),
                    None => (new.unwrap_or_default(), String::new(), None, Vec::new()),
                }
            }
        };
        let mut el = El::new("XMLElement").attr("Self", &me).attr("MarkupTag", tag_self(&tag));
        match content {
            Some(XmlContent::Story(s)) => el.set("XMLContent", uid(s.0)),
            Some(XmlContent::Item(i)) => el.set("XMLContent", uid(i.0)),
            Some(XmlContent::Graphic(i)) => el.set("XMLContent", self.xml_graphic_self(i).unwrap_or_else(|| uid(i.0))),
            None => {}
        }
        push_attributes(&mut el, &me, &attributes);
        el
    }

    /// Put the elements in `i` that hold none of its text into `el`: before the text or after it.
    /// `block`: `el` holds whole paragraphs.
    fn xml_add_empty(&mut self, el: &mut El, i: usize, block: bool) {
        let kids: Vec<usize> = self.xml.children.get(&Some(i)).cloned().unwrap_or_default();
        let (after, before): (Vec<usize>, Vec<usize>) =
            kids.into_iter().filter(|k| !self.xml.in_text.contains(k)).partition(|k| self.xml.elems.get(*k).is_some_and(|e| e.after_text));
        for (kids, at_end) in [(before, false), (after, true)] {
            let els: Vec<Node> = kids.into_iter().map(|k| Node::El(self.xml_empty(k, 0))).collect();
            if !els.is_empty() {
                self.put_in_range(el, els, at_end, block);
            }
        }
    }

    /// The element `i` where it stands in its parent: named, with no text of its own.
    fn xml_empty(&mut self, i: usize, level: usize) -> El {
        let Some(e) = self.xml.elems.get(i) else { return El::new("XMLElement") };
        let is_story = matches!(e.content, Some(XmlContent::Story(_)));
        let mut el = El::new("XMLElement").attr("Self", &e.me).attr("MarkupTag", tag_self(&e.tag));
        match e.content {
            Some(XmlContent::Story(s)) => el.set("XMLContent", uid(s.0)),
            Some(XmlContent::Item(i)) => el.set("XMLContent", uid(i.0)),
            Some(XmlContent::Graphic(i)) => el.set("XMLContent", self.xml_graphic_self(i).unwrap_or_else(|| uid(i.0))),
            None => {}
        }
        push_attributes(&mut el, &e.me, &e.attributes);
        // What is in a story's element is written in that story.
        if !is_story && level < MAX_LEVELS {
            for k in self.xml.children.get(&Some(i)).cloned().unwrap_or_default() {
                let kid = self.xml_empty(k, level + 1);
                el.push(kid);
            }
        }
        el
    }

    /// Put `els` in the first or last character range directly in `el`, or in one of their own.
    fn put_in_range(&mut self, el: &mut El, els: Vec<Node>, at_end: bool, block: bool) {
        let mut target = &mut *el;
        for name in ["ParagraphStyleRange", "CharacterStyleRange"].into_iter().skip(usize::from(!block)) {
            let own = |n: &Node| matches!(n, Node::El(e) if e.name != "XMLAttribute");
            let at = if at_end { target.children.iter().rposition(own) } else { target.children.iter().position(own) };
            let found = at.filter(|i| matches!(target.children.get(*i), Some(Node::El(e)) if e.name == name));
            let i = found.unwrap_or_else(|| {
                let new = if name == "ParagraphStyleRange" {
                    El::new(name)
                        .attr("AppliedParagraphStyle", names::style_self("ParagraphStyle", PARA_BUILTINS, pliego_doc::story::BASIC_PARAGRAPH))
                } else {
                    El::new(name).attr("AppliedCharacterStyle", NO_CHAR_ID)
                };
                let i = at.map_or(0, |i| i + usize::from(at_end));
                target.children.insert(i, Node::El(new));
                i
            });
            let Some(Node::El(next)) = target.children.get_mut(i) else { return };
            target = next;
        }
        let i = if at_end {
            target.children.len()
        } else {
            target.children.iter().position(|n| !matches!(n, Node::El(e) if e.name == "Properties")).unwrap_or(target.children.len())
        };
        target.children.splice(i..i, els);
    }

    /// `pieces` in their paragraphs' `ParagraphStyleRange`s (`shells`, empty), inside the elements
    /// from `depth` down. An element over several paragraphs goes around them, one within a
    /// paragraph inside it; `parent` is the `Self` of the element these are in.
    pub(super) fn xml_blocks(&mut self, shells: &[El], pieces: Vec<Piece>, depth: usize, parent: &str) -> Vec<El> {
        let parent = if parent.is_empty() { self.xml_open_self() } else { parent.to_string() };
        let mut out: Vec<El> = Vec::new();
        let mut para: Option<usize> = None;
        for (key, group) in groups(pieces, depth) {
            let first = group.first().map(|p| p.para);
            let whole = key.is_some() && first != group.last().map(|p| p.para);
            if let Some(key) = key.filter(|_| whole) {
                let mut el = self.xml_open(&key, &parent);
                let me = el.get("Self").unwrap_or("").to_string();
                let kids = self.xml_blocks(shells, group, depth + 1, &me);
                el.children.splice(0..0, kids.into_iter().map(Node::El));
                if let Key::Elem(i) = key {
                    self.xml_add_empty_once(&mut el, i, true);
                }
                out.push(el);
                para = None;
                continue;
            }
            // Within paragraphs: each one's part goes in its own range.
            for (p, part) in by_para(group) {
                if para != Some(p) {
                    out.extend(shells.get(p).cloned());
                    para = Some(p);
                }
                let mut inside = El::new("");
                self.xml_inline(&mut inside, part, depth, &parent);
                if let Some(psr) = out.last_mut() {
                    psr.children.append(&mut inside.children);
                }
            }
        }
        out
    }

    /// Put one paragraph's `pieces` in `into`, inside the elements from `depth` down.
    fn xml_inline(&mut self, into: &mut El, pieces: Vec<Piece>, depth: usize, parent: &str) {
        for (key, group) in groups(pieces, depth) {
            let Some(key) = key else {
                self.wrap_link_sources(into, group.into_iter().map(|p| (p.link, p.el)).collect());
                continue;
            };
            let mut el = self.xml_open(&key, parent);
            let me = el.get("Self").unwrap_or("").to_string();
            let mut inside = El::new("");
            self.xml_inline(&mut inside, group, depth + 1, &me);
            el.children.splice(0..0, inside.children);
            if let Key::Elem(i) = key {
                self.xml_add_empty_once(&mut el, i, false);
            }
            into.push(el);
        }
    }

    /// [`Self::xml_add_empty`], the first time the element is written.
    fn xml_add_empty_once(&mut self, el: &mut El, i: usize, block: bool) {
        if self.xml.elems.get(i).is_some_and(|e| el.get("Self") == Some(e.me.as_str())) {
            self.xml_add_empty(el, i, block);
        }
    }

    fn xml_open_self(&self) -> String {
        self.xml.open.last().and_then(|i| self.xml.elems.get(*i)).map_or_else(|| ROOT.to_string(), |e| e.me.clone())
    }

    /// The `idPkg:` element and the path of each part [`Self::xml_parts`] gives.
    pub(super) fn xml_part_names(&self) -> Vec<(&'static str, &'static str)> {
        let mut v = Vec::new();
        if self.xml.on {
            v.push(("Tags", "XML/Tags.xml"));
            if !self.d.xml.style_map.is_empty() || !self.d.xml.char_style_map.is_empty() {
                v.push(("Mapping", "XML/Mapping.xml"));
            }
            v.push(("BackingStory", "XML/BackingStory.xml"));
        }
        v
    }

    pub(super) fn xml_parts(&mut self) -> Vec<(String, Vec<u8>)> {
        let mut parts = Vec::new();
        for (kind, name) in self.xml_part_names() {
            let mut root = pkg_root(kind);
            match kind {
                "Tags" => self.xml_tags(&mut root),
                "Mapping" => self.xml_mapping(&mut root),
                _ => root.push(self.backing_story()),
            }
            parts.push((name.to_string(), document(&root)));
        }
        parts
    }

    fn xml_tags(&self, root: &mut El) {
        let more = self.xml.more_tags.iter().map(|t| (t.as_str(), pliego_doc::LAYER_COLORS[0].1));
        for (name, color) in self.d.xml.tags.iter().map(|t| (t.name.as_str(), t.color)).chain(more) {
            let color = match names::tag_color_out(color) {
                Some(n) => p("TagColor", "enumeration", n),
                None => {
                    let mut e = El::new("TagColor").attr("type", "list");
                    color.iter().for_each(|c| e.push(p("ListItem", "double", num(f64::from(*c)))));
                    e
                }
            };
            root.push(with_props(El::new("XMLTag").attr("Self", tag_self(name)).attr("Name", name), vec![color]));
        }
    }

    /// Each style and its tag, both ways: InDesign keeps a map for importing and one for exporting.
    fn xml_mapping(&mut self, root: &mut El) {
        let d = self.d;
        let paras = d.xml.style_map.iter().map(|(s, t)| (names::style_self("ParagraphStyle", PARA_BUILTINS, s), t));
        let chars = d.xml.char_style_map.iter().map(|(s, t)| (names::style_self("CharacterStyle", CHAR_BUILTINS, s), t));
        for (style, tag) in paras.chain(chars) {
            for kind in ["XMLImportMap", "XMLExportMap"] {
                root.push(El::new(kind).attr("Self", self.fresh()).attr("MarkupTag", tag_self(tag)).attr("MappedStyle", &style));
            }
        }
    }

    fn backing_story(&mut self) -> El {
        let mut root = El::new("XMLElement").attr("Self", ROOT).attr("MarkupTag", tag_self(&self.xml_root()));
        push_attributes(&mut root, ROOT, &self.d.xml.root_attributes);
        for i in self.xml.children.get(&None).cloned().unwrap_or_default() {
            let el = self.xml_empty(i, 0);
            root.push(el);
        }
        // InDesign marks the root's edges in the text with zero-width characters.
        let mark = || El::new("Content").text("\u{FEFF}");
        let csr = El::new("CharacterStyleRange").attr("AppliedCharacterStyle", NO_CHAR_ID).child(mark()).child(root).child(mark());
        let style = names::style_self("ParagraphStyle", PARA_BUILTINS, pliego_doc::story::BASIC_PARAGRAPH);
        let psr = El::new("ParagraphStyleRange").attr("AppliedParagraphStyle", style).child(csr);
        El::new("XmlStory")
            .attr("Self", &self.xml.story_self)
            .attr("AppliedTOCStyle", "n")
            .attr("TrackChanges", "false")
            .attr("StoryTitle", "$ID/")
            .child(psr)
    }
}

fn new_element(tag: &str, content: XmlContent) -> Elem {
    Elem { tag: tag.to_string(), parent: None, attributes: Vec::new(), content: Some(content), after_text: false, me: String::new() }
}

fn tag_self(name: &str) -> String {
    format!("XMLTag/{}", escape_id(name))
}

fn push_attributes(el: &mut El, me: &str, attributes: &[(String, String)]) {
    for (name, value) in attributes {
        el.push(El::new("XMLAttribute").attr("Self", format!("{me}XMLAttributen{name}")).attr("Name", name).attr("Value", value));
    }
}

/// `pieces` cut where the element at `depth` in their chains changes.
fn groups(pieces: Vec<Piece>, depth: usize) -> Vec<(Option<Key>, Vec<Piece>)> {
    let mut out: Vec<(Option<Key>, Vec<Piece>)> = Vec::new();
    for p in pieces {
        let key = p.chain.get(depth).cloned();
        match out.last_mut() {
            Some((k, v)) if *k == key => v.push(p),
            _ => out.push((key, vec![p])),
        }
    }
    out
}

fn by_para(pieces: Vec<Piece>) -> Vec<(usize, Vec<Piece>)> {
    let mut out: Vec<(usize, Vec<Piece>)> = Vec::new();
    for p in pieces {
        match out.last_mut() {
            Some((n, v)) if *n == p.para => v.push(p),
            _ => out.push((p.para, vec![p])),
        }
    }
    out
}
