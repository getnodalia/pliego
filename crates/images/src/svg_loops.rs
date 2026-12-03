//! References in an SVG that come back to where they started, found in the XML before usvg runs.
//!
//! usvg 0.47 follows clip paths, masks, filters, patterns and gradient `href` chains by recursion.
//! It checks one link back only, so it copes with an element that links to itself and with two
//! that link to each other, but a loop of three or more, a chain of `href`s that runs into a loop
//! not holding its start, and a pattern whose shapes take their paint from the group that paints
//! with the pattern make it overflow the stack (an abort, not an error) or run for ever. Such a
//! file is refused here. Loops that usvg leaves out (`<use>`, markers) and the short ones it
//! handles keep loading.
//!
//! Only references written in attributes and `style` attributes are read: a rule in a `<style>`
//! element that sets `fill: url(#x)` is not seen.

use std::collections::HashMap;

use resvg::usvg::roxmltree::{Document, Node, NodeId};

/// Properties whose value an element's descendants use too.
const INHERITED: [&str; 6] = ["fill", "stroke", "marker", "marker-start", "marker-mid", "marker-end"];

/// The ids of the `url(#id)` references in a property value.
fn urls(value: &str) -> impl Iterator<Item = &str> {
    value.split("url(").skip(1).filter_map(|rest| {
        let id = rest.trim_start().trim_start_matches(['"', '\'']).strip_prefix('#')?;
        id.split([')', '"', '\'']).next().map(str::trim).filter(|id| !id.is_empty())
    })
}

/// The `name: value` declarations of a `style` attribute.
fn declarations(style: &str) -> impl Iterator<Item = (&str, &str)> {
    style.split(';').filter_map(|d| d.split_once(':')).map(|(k, v)| (k.trim(), v.trim()))
}

type Ids<'a, 'i> = HashMap<&'a str, Node<'a, 'i>>;

/// The elements `n` refers to, each with the name of the property (or `href`) that makes the link
/// and whether `n`'s descendants use the property too.
fn references<'a, 'i>(n: Node<'a, 'i>, ids: &Ids<'a, 'i>, out: &mut dyn FnMut(&str, Node<'a, 'i>, bool)) {
    let add = |out: &mut dyn FnMut(&str, Node<'a, 'i>, bool), name: &str, value: &str| {
        let inherited = INHERITED.contains(&name);
        urls(value).filter_map(|id| ids.get(id)).for_each(|t| out(name, *t, inherited));
    };
    for a in n.attributes() {
        match a.name() {
            "href" => {
                if let Some(t) = a.value().trim().strip_prefix('#').and_then(|id| ids.get(id)) {
                    out("href", *t, false);
                }
            }
            "style" => declarations(a.value()).for_each(|(k, v)| add(out, k, v)),
            name => add(out, name, a.value()),
        }
    }
}

/// A link usvg leaves out when it loops: `<use>` and markers.
fn is_followed(name: &str) -> bool {
    !(name.starts_with("marker") || name == "use")
}

/// Why usvg could not read the references in `svg`, when it can't. Without recursion.
pub(crate) fn reference_loop(svg: &str) -> Option<String> {
    let xml = Document::parse(svg).ok()?;
    let elements = || xml.descendants().filter(|n| n.is_element());
    let mut ids: Ids = HashMap::new();
    for n in elements() {
        if let Some(id) = n.attribute("id") {
            ids.entry(id).or_insert(n);
        }
    }
    type Edge<'a, 'i> = (Option<String>, Node<'a, 'i>);
    fn edges_of<'a, 'i>(n: Node<'a, 'i>, ids: &Ids<'a, 'i>) -> Vec<Edge<'a, 'i>> {
        let mut edges: Vec<Edge> = n.children().filter(|c| c.is_element()).map(|c| (None, c)).collect();
        references(n, ids, &mut |name, t, _| {
            let name = if name == "href" && n.tag_name().name() == "use" { "use" } else { name };
            edges.push((Some(name.to_string()), t));
        });
        edges
    }
    // The inherited paint a pattern inside its own user gives its shapes.
    for n in elements() {
        let mut found = None;
        references(n, &ids, &mut |name, t, inherited| {
            if inherited && (name == "fill" || name == "stroke") && t.tag_name().name() == "pattern" && t.ancestors().skip(1).any(|a| a == n) {
                let bare = t
                    .descendants()
                    .skip(1)
                    .any(|d| d.is_element() && d.attribute(name).is_none() && d.attribute("style").is_none_or(|v| !v.contains(name)));
                if bare {
                    found = Some((name.to_string(), t.attribute("id").unwrap_or_default().to_string()));
                }
            }
        });
        if let Some((name, id)) = found {
            return Some(format!("the pattern `{id}` takes its `{name}` from the element around it, which paints with the pattern"));
        }
    }
    // A chain of `href`s that runs into a loop not holding where it started. Each element is
    // worked out once: its chain ends (`false`) or is a loop of its own (`true`).
    let mut chains: HashMap<NodeId, bool> = HashMap::new();
    for n in elements() {
        if chains.contains_key(&n.id()) {
            continue;
        }
        let mut walked = vec![n];
        let mut loops = false;
        let mut at = n;
        loop {
            let link = if at.tag_name().name() == "use" { None } else { at.attribute("href") };
            let Some(next) = link.and_then(|h| h.trim().strip_prefix('#')).and_then(|id| ids.get(id)) else { break };
            match chains.get(&next.id()) {
                Some(true) => return Some(chain_loop(n)),
                Some(false) => break,
                None => {}
            }
            if *next == n {
                loops = true;
                break;
            }
            if walked.contains(next) {
                return Some(chain_loop(n));
            }
            walked.push(*next);
            at = *next;
        }
        for w in walked {
            chains.insert(w.id(), loops);
        }
    }
    // 1: on the path, 2: done; absent: not seen.
    let mut seen: HashMap<NodeId, u8> = HashMap::new();
    for root in elements() {
        if seen.contains_key(&root.id()) {
            continue;
        }
        // The path: each element with the edges left to follow from it and the link it was reached by.
        let mut path: Vec<(Node, std::vec::IntoIter<Edge>, Option<String>)> = vec![(root, edges_of(root, &ids).into_iter(), None)];
        seen.insert(root.id(), 1);
        while let Some((_, rest, _)) = path.last_mut() {
            let Some((kind, t)) = rest.next() else {
                if let Some((done, _, _)) = path.pop() {
                    seen.insert(done.id(), 2);
                }
                continue;
            };
            match seen.get(&t.id()) {
                Some(2) => {}
                Some(1) => {
                    let start = path.iter().position(|(p, _, _)| p.id() == t.id()).unwrap_or(0);
                    let links: Vec<&str> = path.iter().skip(start + 1).filter_map(|(_, _, via)| via.as_deref()).chain(kind.as_deref()).collect();
                    if links.len() >= 3 && links.iter().all(|l| is_followed(l)) && !links.iter().all(|l| *l == "href") {
                        let id = t.attribute("id").unwrap_or_default();
                        return Some(format!("`{id}` links back to itself through {} others", links.len() - 1));
                    }
                }
                _ => {
                    seen.insert(t.id(), 1);
                    let edges = edges_of(t, &ids).into_iter();
                    path.push((t, edges, kind));
                }
            }
        }
    }
    None
}

fn chain_loop(n: Node) -> String {
    format!("`{}` links to a chain of links that loops", n.attribute("id").unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::reference_loop;

    fn loops(body: &str) -> bool {
        reference_loop(&format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="10" height="10">{body}</svg>"#
        ))
        .is_some()
    }

    #[test]
    fn three_clip_paths_masks_filters_or_patterns_in_a_loop_are_refused() {
        let ring = |tag: &str, prop: &str| {
            format!(
                r##"<defs><{tag} id="a"><rect {prop}="url(#b)" width="5" height="5"/></{tag}><{tag} id="b"><rect {prop}="url(#c)" width="5" height="5"/></{tag}><{tag} id="c"><rect {prop}="url(#a)" width="5" height="5"/></{tag}></defs><rect {prop}="url(#a)" width="9" height="9"/>"##
            )
        };
        assert!(loops(&ring("clipPath", "clip-path")));
        assert!(loops(&ring("mask", "mask")));
        assert!(loops(&ring("filter", "filter")));
    }

    #[test]
    fn a_gradient_chain_that_runs_into_a_loop_is_refused() {
        assert!(loops(
            r##"<defs><linearGradient id="a" xlink:href="#b"/><linearGradient id="b" xlink:href="#c"/><linearGradient id="c" xlink:href="#b"/></defs><rect fill="url(#a)" width="9" height="9"/>"##
        ));
    }

    #[test]
    fn a_pattern_painting_its_own_shapes_through_the_group_around_it_is_refused() {
        assert!(loops(
            r##"<g fill="url(#p)"><pattern id="p" width="4" height="4" patternUnits="userSpaceOnUse"><rect width="2" height="2"/></pattern><rect width="9" height="9"/></g>"##
        ));
    }

    #[test]
    fn what_usvg_handles_or_leaves_out_is_not_refused() {
        // A link to its own element, and a loop of two.
        assert!(!loops(
            r##"<defs><clipPath id="a"><rect clip-path="url(#a)" width="5" height="5"/></clipPath></defs><rect clip-path="url(#a)" width="9" height="9"/>"##
        ));
        assert!(!loops(
            r##"<defs><linearGradient id="a" xlink:href="#b"/><linearGradient id="b" xlink:href="#a"/></defs><rect fill="url(#a)" width="9" height="9"/>"##
        ));
        // A chain that ends, and a pattern whose shapes paint themselves.
        assert!(!loops(
            r##"<defs><linearGradient id="a" xlink:href="#b"/><linearGradient id="b" xlink:href="#c"/><linearGradient id="c"><stop offset="0"/></linearGradient></defs><rect fill="url(#a)" width="9" height="9"/>"##
        ));
        assert!(!loops(
            r##"<defs><pattern id="p" width="4" height="4" patternUnits="userSpaceOnUse"><rect fill="red" width="2" height="2"/></pattern></defs><g fill="url(#p)"><rect width="9" height="9"/></g>"##
        ));
    }
}
