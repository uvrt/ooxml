//! Owns: a slide's timing (`p:timing`) without what targets shapes no longer on it: a
//! behaviour or media node whose target is gone, a time node a gone shape triggers, the time
//! nodes left with no child, a build entry of a gone shape, and the timing itself once nothing
//! is left in it -- as PowerPoint leaves it when it deletes an animated or playing shape
//! (`crates/ooxml-oracle/powerpoint/observations/media-fill.json`, `delete-video`: the video's
//! media node and the emptied timing gone). PowerPoint opens a deck whose timing still targets
//! a deleted shape only with a repair (`dangling-timing`: rejected). And which shapes it brings in or takes
//! away ([`staged`]).
//!
//! Must not: change a node that targets a shape still there, or read the shape tree.

use ooxml_xml::view::{attr, child, local};
use ooxml_xml::{Children, Element, Node};
use std::collections::BTreeSet;
use std::sync::Arc;

/// The time nodes of a time node list (`p:childTnLst`, `p:subTnLst`).
const TIME_NODES: [&str; 13] = [
    "par",
    "seq",
    "excl",
    "set",
    "anim",
    "animClr",
    "animEffect",
    "animMotion",
    "animRot",
    "animScale",
    "cmd",
    "audio",
    "video",
];
/// The containers among them: gone once their list is emptied.
const CONTAINERS: [&str; 3] = ["par", "seq", "excl"];
/// A build list's entries, each naming its shape by `spid`.
const BUILDS: [&str; 4] = ["bldP", "bldDgm", "bldOleChart", "bldGraphic"];

/// The shapes of a slide that do not stand on it all along, by `cNvPr@id`: those an entrance effect brings
/// in, and those an exit effect takes away; one whose effect is on a paragraph of its text counts too.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Staged {
    entering: BTreeSet<String>,
    leaving: BTreeSet<String>,
}

impl Staged {
    /// Whether there are none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entering.is_empty() && self.leaving.is_empty()
    }

    /// Whether the shape `id` has an entrance effect.
    #[must_use]
    pub fn enters(&self, id: &str) -> bool {
        self.entering.contains(id)
    }

    /// Whether the shape `id` has an exit effect.
    #[must_use]
    pub fn leaves(&self, id: &str) -> bool {
        self.leaving.contains(id)
    }
}

/// The shapes the slide `root` (`p:sld`) has entrance and exit effects of; none where its timing says
/// nothing this reads.
#[must_use]
pub fn staged(root: &Element) -> Staged {
    let mut out = Staged::default();
    if let Some(timing) = child(root, "timing") {
        effects(timing, None, &mut out);
    }
    out
}

/// The targets of the behaviours in `element` into `out`, where the time node they are in (`class`, its
/// `presetClass`) is an entrance or an exit.
fn effects(element: &Element, class: Option<&str>, out: &mut Staged) {
    for own in element.child_elements() {
        if local(own) == "cBhvr" {
            let shape = child(own, "tgtEl").and_then(|t| attr(child(t, "spTgt")?, "spid"));
            match (shape, class) {
                (Some(shape), Some("entr")) => _ = out.entering.insert(shape.to_owned()),
                (Some(shape), Some("exit")) => _ = out.leaving.insert(shape.to_owned()),
                _ => {}
            }
        } else {
            effects(own, attr(own, "presetClass").or(class), out);
        }
    }
}

/// What pruning made of an element.
enum Pruned {
    /// Nothing in it changed.
    Kept,
    /// It changed.
    Changed(Element),
    /// It goes.
    Dropped,
}

/// The slide `root` (`p:sld`) with its timing rid of what targets a shape whose `cNvPr@id`
/// is in `gone`; `None` where nothing in it does.
#[must_use]
pub fn without_targets(root: &Element, gone: &BTreeSet<String>) -> Option<Element> {
    if gone.is_empty() || child(root, "timing").is_none() {
        return None;
    }
    let mut changed = false;
    let mut nodes = Vec::new();
    for node in root.children().iter() {
        match node.as_element().filter(|e| local(e) == "timing") {
            Some(timing) => match prune(timing, gone) {
                Pruned::Kept => nodes.push(node.clone()),
                Pruned::Changed(new) => {
                    changed = true;
                    nodes.push(Node::Element(Arc::new(new)));
                }
                Pruned::Dropped => changed = true,
            },
            None => nodes.push(node.clone()),
        }
    }
    changed.then(|| root.with_children(Children::from_vec(nodes)))
}

fn prune(element: &Element, gone: &BTreeSet<String>) -> Pruned {
    let name = local(element);
    if TIME_NODES.contains(&name) && targets_gone(element, gone) {
        return Pruned::Dropped;
    }
    if BUILDS.contains(&name) && attr(element, "spid").is_some_and(|id| gone.contains(id)) {
        return Pruned::Dropped;
    }
    let mut changed = false;
    let mut nodes = Vec::new();
    for node in element.children().iter() {
        match node.as_element() {
            Some(e) => match prune(e, gone) {
                Pruned::Kept => nodes.push(node.clone()),
                Pruned::Changed(new) => {
                    changed = true;
                    nodes.push(Node::Element(Arc::new(new)));
                }
                Pruned::Dropped => changed = true,
            },
            None => nodes.push(node.clone()),
        }
    }
    if !changed {
        return Pruned::Kept;
    }
    let new = element.with_children(Children::from_vec(nodes));
    let emptied = match name {
        // a list that held nodes and holds none; the timing with no list of time nodes
        "childTnLst" | "subTnLst" | "tnLst" | "bldLst" => new.child_elements().next().is_none(),
        "timing" => child(&new, "tnLst").is_none(),
        // a container whose list went
        _ if CONTAINERS.contains(&name) => child(&new, "cTn").is_some_and(|c| child(c, "childTnLst").is_none()),
        _ => false,
    };
    if emptied {
        Pruned::Dropped
    } else {
        Pruned::Changed(new)
    }
}

/// Whether a time node targets a gone shape itself: its behaviour's or media node's target,
/// or a condition of its own common node (a trigger).
fn targets_gone(node: &Element, gone: &BTreeSet<String>) -> bool {
    let gone_target = |holder: &Element| {
        child(holder, "tgtEl")
            .and_then(|t| child(t, "spTgt"))
            .and_then(|s| attr(s, "spid"))
            .is_some_and(|id| gone.contains(id))
    };
    let common = child(node, "cBhvr").or_else(|| child(node, "cMediaNode"));
    if common.is_some_and(gone_target) {
        return true;
    }
    let own = common.and_then(|c| child(c, "cTn")).or_else(|| child(node, "cTn"));
    own.into_iter()
        .flat_map(|c| ["stCondLst", "endCondLst"].into_iter().filter_map(move |l| child(c, l)))
        .flat_map(|list| list.child_elements())
        .any(|cond| gone_target(cond))
}

#[cfg(test)]
mod tests {
    use super::*;

    const P: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";

    fn slide(timing: &str) -> Element {
        let text = format!(r#"<p:sld xmlns:p="{P}"><p:cSld><p:spTree/></p:cSld>{timing}</p:sld>"#);
        ooxml_xml::parse(text.as_bytes(), &ooxml_xml::Limits::default())
            .expect("xml")
            .root()
            .as_ref()
            .clone()
    }

    fn effect(spid: &str) -> String {
        format!(
            r#"<p:par><p:cTn id="3" presetID="10" presetClass="entr" nodeType="clickEffect"><p:childTnLst><p:set><p:cBhvr><p:cTn id="4"/><p:tgtEl><p:spTgt spid="{spid}"/></p:tgtEl></p:cBhvr></p:set></p:childTnLst></p:cTn></p:par>"#
        )
    }

    fn timing(effects: &str, builds: &str) -> String {
        format!(
            r#"<p:timing><p:tnLst><p:par><p:cTn id="1" nodeType="tmRoot"><p:childTnLst><p:seq><p:cTn id="2" nodeType="mainSeq"><p:childTnLst>{effects}</p:childTnLst></p:cTn></p:seq></p:childTnLst></p:cTn></p:par></p:tnLst>{builds}</p:timing>"#
        )
    }

    fn written(e: &Element) -> String {
        String::from_utf8(e.write()).expect("utf-8")
    }

    #[test]
    fn what_enters_and_what_leaves_is_known_by_shape() {
        let leaves = effect("5").replace(r#""entr""#, r#""exit""#);
        let grows = effect("6").replace(r#""entr""#, r#""emph""#);
        let on = staged(&slide(&timing(&(effect("4") + &leaves + &grows), "")));
        assert!(on.enters("4") && !on.leaves("4") && on.leaves("5") && !on.enters("5"));
        assert!(!on.enters("6") && !on.leaves("6"));
        assert!(staged(&slide("")).is_empty());
    }

    #[test]
    fn a_gone_shapes_effect_and_build_go_and_the_rest_stays() {
        let root = slide(&timing(
            &(effect("4") + &effect("5")),
            r#"<p:bldLst><p:bldP spid="4" grpId="0"/><p:bldP spid="5" grpId="0"/></p:bldLst>"#,
        ));
        let gone = BTreeSet::from(["4".to_owned()]);
        let out = written(&without_targets(&root, &gone).expect("changed"));
        assert!(!out.contains(r#"spid="4""#), "{out}");
        assert!(
            out.contains(r#"<p:spTgt spid="5"/>"#) && out.contains(r#"<p:bldP spid="5""#),
            "{out}"
        );
    }

    #[test]
    fn the_timing_goes_when_nothing_is_left() {
        let video = r#"<p:video><p:cMediaNode vol="80000"><p:cTn id="2" fill="hold" display="0"/><p:tgtEl><p:spTgt spid="4"/></p:tgtEl></p:cMediaNode></p:video>"#;
        let text = format!(
            r#"<p:timing><p:tnLst><p:par><p:cTn id="1" nodeType="tmRoot"><p:childTnLst>{video}</p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>"#
        );
        let root = slide(&text);
        let out = written(&without_targets(&root, &BTreeSet::from(["4".to_owned()])).expect("changed"));
        assert!(!out.contains("timing"), "{out}");
    }

    #[test]
    fn a_timing_with_no_gone_target_is_left() {
        let root = slide(&timing(&effect("5"), ""));
        assert!(without_targets(&root, &BTreeSet::from(["4".to_owned()])).is_none());
        assert!(without_targets(&root, &BTreeSet::new()).is_none());
    }
}
