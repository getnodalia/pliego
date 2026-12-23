//! Object › Generate QR Code: a vector QR code (a compound path) as a new object, inside the
//! selected frame, or replacing a selected code (Edit QR Code).

use pliego_doc::{Content, Document, Fill, Item, ItemId, QrCode, Selection, Shape};
use pliego_geom::Rect;
use serde_json::{Value, json};

use super::{CommandSpec, bad, cmd, has_doc, rect_param, spread_param, str_param};
use crate::{Result, Session};

/// Alt text prefix that marks a generated code (and carries its content for editing).
const MARK: &str = "QR code: ";

pub fn specs() -> Vec<CommandSpec> {
    vec![cmd!(
        "object.qrCode",
        "Generate QR Code…",
        ["Object"],
        None,
        "{type?: url|text|sms|email|vcard (default url), content (url/text), number?, message?, to?, subject?, body?, name?, phone?, email?, org?, url?, color? (swatch, [Black]), rect? (new object; else into the selected frame, or re-encode a selected code), spread?} → {id, content}",
        has_doc,
        qr_code
    )]
}

/// The string a scanner reads, per InDesign's QR types.
fn encode(p: &Value) -> std::result::Result<String, String> {
    let g = |k: &str| str_param(p, k).unwrap_or("").trim().to_string();
    let esc = |s: String| s.replace('\\', r"\\").replace(';', r"\;").replace(':', r"\:").replace(',', r"\,");
    let out = match str_param(p, "type").unwrap_or("url") {
        "url" | "text" => g("content"),
        "sms" => format!("SMSTO:{}:{}", g("number"), g("message")),
        "email" => format!("MATMSG:TO:{};SUB:{};BODY:{};;", esc(g("to")), esc(g("subject")), esc(g("body"))),
        "vcard" => {
            let mut v = format!("MECARD:N:{};", esc(g("name")));
            for (k, tag) in [("org", "ORG"), ("phone", "TEL"), ("email", "EMAIL"), ("url", "URL")] {
                if !g(k).is_empty() {
                    v.push_str(&format!("{tag}:{};", esc(g(k))));
                }
            }
            v + ";"
        }
        t => return Err(format!("unknown type `{t}` (url, text, sms, email, vcard)")),
    };
    if out.is_empty() { Err("nothing to encode".into()) } else { Ok(out) }
}

/// The code `it` is or holds: one generated here, or one placed by InDesign.
pub fn code_of(d: &Document, it: &Item) -> Option<QrCode> {
    if let Some(text) = it.alt_text.strip_prefix(MARK) {
        return Some(QrCode { text: text.into(), swatch: it.fill.swatch.clone() });
    }
    match &it.content {
        Content::Graphic(g) => d.assets.get(&g.asset)?.qr.clone(),
        Content::Group { items } if it.shape != Shape::Group => match items.as_slice() {
            [code] => code_of(d, code),
            _ => None,
        },
        _ => None,
    }
}

fn qr_item(id: ItemId, layer: pliego_doc::LayerId, text: &str, r: Rect, color: &str) -> std::result::Result<Item, String> {
    let path = pliego_geom::qr::qr_path(text, r).ok_or("too much content for a QR code")?;
    let mut it = Item::new(id, layer, Shape::Path, path);
    it.fill = Fill::swatch(color);
    it.alt_text = format!("{MARK}{text}");
    Ok(it)
}

fn qr_code(s: &mut Session, p: &Value) -> Result<Value> {
    const ID: &str = "object.qrCode";
    let text = encode(p).map_err(|e| bad(ID, e))?;
    let color = str_param(p, "color").unwrap_or(pliego_color::swatch::BLACK).to_string();
    let rect = rect_param(p, "rect");
    let sr = spread_param(p, ID)?;
    let st = s.doc()?;
    let lid = st.active_layer;
    let sel = st.selection.items.clone();
    s.edit(|d, selection| {
        if d.swatch(&color).is_none() {
            return Err(bad(ID, format!("no swatch `{color}`")));
        }
        let target = if rect.is_some() { None } else { sel.first().copied() };
        let id = match (rect, target) {
            (Some(r), _) => {
                let id = ItemId(d.alloc());
                d.insert_item(sr, qr_item(id, lid, &text, r, &color).map_err(|e| bad(ID, e))?, None)?;
                id
            }
            (None, Some(t)) => {
                let it = d.item(t).ok_or_else(|| bad(ID, "no such object"))?.clone();
                if it.alt_text.starts_with(MARK) {
                    // Edit QR Code: same place and size.
                    let b = it.path.bounds().unwrap_or(Rect::ZERO);
                    let side = b.width().max(b.height());
                    let n = pliego_geom::qr::qr_size(it.alt_text.strip_prefix(MARK).unwrap_or_default()).unwrap_or(21);
                    let quiet = side / (n + 4) as f64 * 2.0;
                    let r = Rect::from_center_size(b.center(), (side + 2.0 * quiet, side + 2.0 * quiet));
                    let fresh = qr_item(t, it.layer, &text, r, &color).map_err(|e| bad(ID, e))?;
                    let it = d.item_mut(t).ok_or(pliego_doc::DocError::NoItem(t))?;
                    it.path = fresh.path;
                    it.fill = fresh.fill;
                    it.alt_text = fresh.alt_text;
                    t
                } else {
                    // Into the frame: the code fills it, as content.
                    // A code InDesign placed there is replaced.
                    let code = matches!(it.content, Content::Graphic(_)) && code_of(d, &it).is_some();
                    if !(code || matches!(it.content, Content::Unassigned | Content::Group { .. })) || it.shape == Shape::Group {
                        return Err(bad(ID, "select an empty frame, a QR code, or give `rect`"));
                    }
                    let id = ItemId(d.alloc());
                    let code = qr_item(id, it.layer, &text, it.inner_bounds(), &color).map_err(|e| bad(ID, e))?;
                    let f = d.item_mut(t).ok_or(pliego_doc::DocError::NoItem(t))?;
                    f.content = Content::Group { items: vec![std::sync::Arc::new(code)] };
                    t
                }
            }
            (None, None) => return Err(bad(ID, "give `rect` or select a frame")),
        };
        *selection = Selection::items(vec![id]);
        Ok(json!({"id": id.0, "content": text}))
    })
}

#[cfg(test)]
mod tests {
    use pliego_doc::{Asset, AssetId, Content, Document, ItemId, QrCode};
    use serde_json::json;

    use crate::Session;

    /// A code placed by InDesign is artwork with its content beside it: Edit QR Code replaces it
    /// in its frame, and an ordinary picture is still refused.
    #[test]
    fn a_code_placed_by_indesign_is_edited_in_its_frame() {
        let mut s = Session::new();
        s.execute("file.new", &json!({})).unwrap();
        let f = s.execute("frame.create", &json!({"rect": [100, 100, 200, 200], "content": "unassigned"})).unwrap()["id"].as_u64().unwrap();
        let place = |s: &mut Session, qr: Option<QrCode>| {
            s.edit(|d: &mut Document, _| {
                let id = AssetId(d.alloc());
                d.assets.insert(id, std::sync::Arc::new(Asset { id, qr, ..Default::default() }));
                let it = d.item_mut(ItemId(f)).unwrap();
                it.content = Content::Graphic(
                    serde_json::from_value(json!({"asset": id, "size": [10.0, 10.0], "xf": [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]})).unwrap(),
                );
                Ok(())
            })
            .unwrap();
        };
        place(&mut s, None);
        assert!(s.execute("object.qrCode", &json!({"content": "new"})).is_err());
        place(&mut s, Some(QrCode { text: "https://old.example".into(), swatch: "[Black]".into() }));
        let code = |s: &Session| {
            let d = &s.doc().unwrap().doc;
            super::code_of(d, d.item(ItemId(f)).unwrap()).map(|c| c.text)
        };
        assert_eq!(code(&s).as_deref(), Some("https://old.example"));
        s.execute("object.qrCode", &json!({"content": "https://new.example"})).unwrap();
        assert_eq!(code(&s).as_deref(), Some("https://new.example"));
        assert!(s.doc().unwrap().doc.item(ItemId(f)).unwrap().has_nested_items());
    }

    #[test]
    fn generate_and_edit_qr_codes() {
        let mut s = Session::new();
        s.execute("file.new", &json!({})).unwrap();
        let r = s.execute("object.qrCode", &json!({"content": "https://example.com", "rect": [72, 72, 216, 216]})).unwrap();
        let id = pliego_doc::ItemId(r["id"].as_u64().unwrap());
        let item = |s: &Session| s.doc().unwrap().doc.item(id).unwrap().clone();
        let a = item(&s);
        assert!(a.path.subpaths.len() > 20 && a.alt_text.contains("example.com"));
        let b0 = a.bounds();
        assert!(b0.x0 >= 72.0 && b0.x1 <= 216.0);
        // Edit QR Code: new content, same place.
        let r = s.execute("object.qrCode", &json!({"type": "email", "to": "a@b.c", "subject": "Hi"})).unwrap();
        assert_eq!(r["content"], "MATMSG:TO:a@b.c;SUB:Hi;BODY:;;");
        let b1 = item(&s).bounds();
        assert!((b1.center() - b0.center()).hypot() < 1.0, "{b0:?} → {b1:?}");
        assert!((b1.width() - b0.width()).abs() < 4.0);
        // Into an empty frame.
        let f = s.execute("frame.create", &json!({"rect": [300, 300, 400, 400], "content": "unassigned"})).unwrap()["id"].as_u64().unwrap();
        s.execute("object.qrCode", &json!({"type": "vcard", "name": "Ada", "phone": "+44 1"})).unwrap();
        let fr = s.doc().unwrap().doc.item(pliego_doc::ItemId(f)).unwrap().clone();
        assert!(fr.has_nested_items());
        let doc = &s.doc().unwrap().doc;
        assert_eq!(super::code_of(doc, &fr).unwrap().text, "MECARD:N:Ada;TEL:+44 1;;");
        assert!(s.execute("object.qrCode", &json!({"type": "fax", "content": "x", "rect": [0, 0, 9, 9]})).is_err());
    }
}
