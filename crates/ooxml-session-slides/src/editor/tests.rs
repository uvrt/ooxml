//! A deck edit committed through the store (a made-up edit, test-only: no tool is served by
//! it): one step per edit, the shape it mutates stamped on its first mutation, the ids it
//! draws kept by the ledger through undo, a refusal keeping nothing, and in a host's batch
//! the edits run in the batch's transaction, each op reading the one before it.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use super::*;
use ooxml_opc::{Limits, Package};
use ooxml_session::{OpRan, Stored, StoredDoc};
use ooxml_slides::{LedgerKey, PartModels, ShapeIndex};
use ooxml_store::{Clock, KeySet, StoreConfig, TxnOwner};
use ooxml_tools_slides::Working;
use serde_json::json;

const DECK: &[u8] = include_bytes!("../../../ooxml-slides/tests/fixtures/authoring-integration.pptx");
const SLIDE: &str = "ppt/slides/slide1.xml";
const TITLE: &str = "1";

struct Still;
impl Clock for Still {
    fn monotonic(&self) -> Duration {
        Duration::ZERO
    }
}

/// How an edit measures: at one moment, with no folder of fonts.
fn still() -> Measuring<'static> {
    Measuring::at(ooxml_tools_slides::clock_at(""), ooxml_fonts::testing::repo_office())
}

fn stored() -> Stored<DeckDoc> {
    stored_from(Package::open(Arc::from(DECK), &Limits::default()).unwrap())
}

fn stored_from(package: Package) -> Stored<DeckDoc> {
    Stored::new(Store::new(
        DeckDoc::opened(package),
        StoreConfig::default(),
        Arc::new(Still),
    ))
}

/// The made-up edit: the title is about to change (stamped), and `draw` new shape ids are
/// drawn on the slide; refused after that where `refuse`.
struct Touch {
    draw: usize,
    refuse: bool,
}

impl DeckEdit for Touch {
    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        working.mutating(SLIDE, TITLE)?;
        let ids = working.new_shape_ids(&LedgerKey::Slide(256), SLIDE, self.draw)?;
        if self.refuse {
            return Err(ToolError::internal("asked to refuse", "test"));
        }
        Ok(json!(ids))
    }
}

fn touch(draw: usize) -> Touch {
    Touch { draw, refuse: false }
}

fn editor<'a>(
    stored: &'a Stored<DeckDoc>,
    models: &'a DeckReads,
    caller: &'a Caller,
    made: &'a Mutex<Option<Box<dyn Any + Send>>>,
    txn: Option<&'a dyn OpTxn>,
) -> CallEditor<'a> {
    CallEditor {
        sent: &[],
        store: stored.store(),
        decks: models,
        caller,
        txn,
        made,
        measuring: still(),
    }
}

fn models() -> DeckReads {
    DeckReads::new(Arc::new(PartModels::standalone()), ooxml_base::VERSION_CACHE_BYTES)
}

fn made_of(made: &Mutex<Option<Box<dyn Any + Send>>>) -> Option<Made> {
    made.lock()
        .unwrap()
        .as_ref()
        .and_then(|m| m.downcast_ref::<Made>())
        .cloned()
}

fn stamped(doc: &DeckDoc) -> bool {
    let bytes = doc.package().read(SLIDE).unwrap().unwrap();
    String::from_utf8_lossy(&bytes).contains(r#"val="1"/></a:ext></a:extLst>"#)
}

#[test]
fn an_edit_is_one_step_its_shape_stamped_and_its_draws_kept_through_undo() {
    let stored = stored();
    let (models, caller, made) = (models(), Caller::named("w"), Mutex::new(None));
    let opened = stored.head();
    assert!(!stamped(opened.doc()), "a deck is never stamped on open");
    let edited = editor(&stored, &models, &caller, &made, None).run(&touch(2)).unwrap();
    assert!(edited.changed);
    // the slide's shapes are 1 to 6
    assert_eq!(edited.out, json!([7, 8]));
    let head = stored.head();
    assert!(stamped(head.doc()));
    let index = ShapeIndex::of_part(head.doc().package().tree(SLIDE).unwrap().unwrap().root());
    assert!(index.find(TITLE).is_some(), "stamped with the id it had");
    let made = made_of(&made).unwrap();
    assert_eq!(made.before.seq(), opened.seq());
    assert_eq!((made.first.seq(), made.last.seq()), (head.seq(), head.seq()));
    assert!(!made.batch);
    // the step taken back: the stamp goes, the ids handed out stay taken
    stored.store().undo().unwrap();
    assert!(!stamped(stored.head().doc()));
    let again = Mutex::new(None);
    let edited = editor(&stored, &models, &caller, &again, None).run(&touch(1)).unwrap();
    assert_eq!(edited.out, json!([9]));
}

#[test]
fn a_second_edit_of_the_call_goes_on_from_the_first_and_a_refusal_keeps_only_its_draws() {
    let stored = stored();
    let (models, caller, made) = (models(), Caller::named("w"), Mutex::new(None));
    let opened = stored.head();
    let editing = editor(&stored, &models, &caller, &made, None);
    editing.run(&touch(1)).unwrap();
    let refused = editing.run(&Touch { draw: 1, refuse: true });
    assert_eq!(refused.unwrap_err().to_json()["message"], json!("asked to refuse"));
    editing.run(&touch(1)).unwrap();
    let made = made_of(&made).unwrap();
    assert_eq!(made.before.seq(), opened.seq());
    assert_eq!(made.last.seq(), stored.head().seq());
    assert_eq!(
        made.last.doc().seen().added().shapes[&LedgerKey::Slide(256)].len(),
        9,
        "1 to 9"
    );
    assert!(made.first.seq() < made.last.seq());
    // the refused edit's draw stays drawn (0.1: an id a refused call drew stays taken), with
    // no step: the next edit was handed the id after it
    assert_eq!(stored.store().listed().steps.len(), 2, "two steps");
    let ids = made.last.doc().seen().added().shapes[&LedgerKey::Slide(256)].clone();
    assert!(ids.contains(&7) && ids.contains(&8) && ids.contains(&9));
}

#[test]
fn in_a_hosts_batch_the_edits_run_in_its_transaction_and_publish_once() {
    let stored = stored();
    let (models, caller) = (models(), Caller::named("w"));
    let owner = TxnOwner::new(1);
    let opened = stored.head();
    stored.open_group(owner).unwrap();
    let attempt = Mutex::new(None);
    let mut outs = Vec::new();
    let mut mades = Vec::new();
    for _ in 0..2 {
        let made = Mutex::new(None);
        let ran = stored
            .in_group(owner, &attempt, &mut |txn| {
                let out = editor(&stored, &models, &caller, &made, Some(txn)).run(&touch(1));
                outs.push(out.unwrap().out);
                OpRan::Applied
            })
            .unwrap();
        assert_eq!(ran, OpRan::Applied);
        mades.push(made_of(&made).unwrap());
    }
    // the second op read what the first left; nothing is published until the batch commits
    assert_eq!(outs, [json!([7]), json!([8])]);
    assert_eq!(stored.head().seq(), opened.seq());
    assert!(mades.iter().all(|m| m.batch));
    assert!(stamped(mades[1].before.doc()), "the second op went on from the first");
    let (_, number) = stored.commit_group(owner, &caller).unwrap().unwrap();
    assert_eq!(number, 1, "one step");
    assert!(stamped(stored.head().doc()));
}

/// The decks read of a deck's versions are kept within their byte budget, the oldest let
/// go first, and a version kept reads as the deck it is.
#[test]
fn deck_reads_keep_the_newest_versions_within_their_budget() {
    let stored = stored();
    let (models, caller, made) = (models(), Caller::named("w"), Mutex::new(None));
    let opened = stored.head();
    editor(&stored, &models, &caller, &made, None).run(&touch(1)).unwrap();
    let edited = stored.head();
    let one = models.of(&opened).unwrap().weight();
    let reads = DeckReads::new(Arc::new(PartModels::standalone()), one as u64);
    let first = reads.of(&opened).unwrap();
    assert_eq!(reads.kept(), (1, one));
    let again = reads.of(&opened).unwrap();
    assert!(std::ptr::eq(first.slides().as_ptr(), again.slides().as_ptr()), "kept");
    reads.of(&edited).unwrap();
    assert_eq!(reads.kept().0, 1, "the opened version let go for the edited one");
    let none = DeckReads::new(Arc::new(PartModels::standalone()), 0);
    none.of(&opened).unwrap();
    assert_eq!(none.kept(), (0, 0), "a read past the budget is not kept");
}

/// The fixture's picture, 1.3: its only use of `image1.png`, the deck's only `.png`.
const PICTURE: &str = "3";
const LAYOUT: &str = "ppt/slideLayouts/slideLayout1.xml";

/// The made-up picture delete: the picture's image dropped (its blip no longer refers to
/// it), so the edit's settle reaps `image1.png` and, with no `.png` left, the `png` Default.
struct DropPicture;

impl DeckEdit for DropPicture {
    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        const BARE: &str = r#"<p:pic xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><p:nvPicPr><p:cNvPr id="3" name="Contract picture"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip/></p:blipFill><p:spPr/></p:pic>"#;
        let bare = ooxml_xml::parse(BARE.as_bytes(), &ooxml_xml::Limits::default()).unwrap();
        working.change_shape(SLIDE, PICTURE, |_| Some(((**bare.root()).clone(), ())))?;
        Ok(Value::Null)
    }
}

/// The made-up picture add: a new `.png` on the layout (another part than the slide), its
/// type the `png` Default the deck has (no content types written).
struct AddPng;

impl DeckEdit for AddPng {
    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        let internal = |e: ooxml_opc::OpcError| ToolError::internal(e.to_string(), "test");
        let package = working.package_now()?;
        let data: Arc<[u8]> = Arc::from(&b"\x89PNG another picture"[..]);
        let (package, media) =
            ooxml_slides::pictures::with_media(&package, &data, ("png", "image/png")).map_err(internal)?;
        let (package, _) =
            ooxml_slides::pictures::with_image_relationship(&package, LAYOUT, &media).map_err(internal)?;
        working.adopt(&package)?;
        Ok(Value::from(media))
    }
}

/// `edit` prepared on the head as a transaction, committed later by the caller.
fn prepared(stored: &Stored<DeckDoc>, models: &DeckReads, edit: &dyn DeckEdit) -> Txn<'static, DeckDoc> {
    let mut tx = stored.store().begin(&());
    let commit = Commit {
        sent: &[],
        edit,
        decks: models,
        measuring: still(),
        preview: false,
    };
    assert!(commit.prepare(&mut tx).is_ok(), "prepared");
    tx
}

/// Whether every part of `package` has a content type.
fn typed(package: &Package) -> Vec<String> {
    let types = package.content_types().unwrap();
    package
        .part_names()
        .iter()
        .filter(|p| !p.ends_with("[Content_Types].xml") && types.of(p).is_none())
        .cloned()
        .collect()
}

/// A picture delete that reaps the last `.png`, and its `png` Default, prepared before a
/// `.png` picture added on another part commits: it is prepared again (no part is left
/// without a content type), and so is the add prepared before the delete commits.
#[test]
fn a_reap_of_the_last_png_beside_a_png_added_is_prepared_again() {
    let (models, caller) = (models(), Caller::named("w"));
    // the delete prepared first, the add committed beside it
    let first = stored();
    let delete = prepared(&first, &models, &DropPicture);
    let made = Mutex::new(None);
    editor(&first, &models, &caller, &made, None).run(&AddPng).unwrap();
    assert!(
        first.store().commit(&caller, delete).is_none(),
        "the delete is prepared again"
    );
    // the add prepared first, the delete committed beside it
    let stored = stored();
    let add = prepared(&stored, &models, &AddPng);
    let made = Mutex::new(None);
    editor(&stored, &models, &caller, &made, None)
        .run(&DropPicture)
        .unwrap();
    assert!(
        !stored.head().doc().package().has_part("ppt/media/image1.png"),
        "the delete reaped the image"
    );
    assert!(
        stored.store().commit(&caller, add).is_none(),
        "the add is prepared again"
    );
    // run in either order, no part is left without a content type
    let made = Mutex::new(None);
    editor(&stored, &models, &caller, &made, None).run(&AddPng).unwrap();
    assert_eq!(typed(stored.head().doc().package()), Vec::<String>::new());
}

/// The tags part the fixture's shapes are given ([`tagged`]).
const TAGS: &str = "ppt/tags/tag1.xml";
const PROVENANCE: &str = "UVRT_PROVENANCE";

/// The fixture with a tags part on the title (1.1), holding a provenance record; `shared`:
/// the shape 1.2 relating to it too.
fn tagged(shared: bool) -> Package {
    let package = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    let made = ooxml_slides::provenance::tags::stored(&package, SLIDE, TITLE, PROVENANCE, Some("{}"))
        .unwrap()
        .package
        .unwrap();
    if !shared {
        return made;
    }
    let tree = made.tree(SLIDE).unwrap().unwrap();
    let xml = String::from_utf8(tree.write()).unwrap();
    let holder = xml.find("<p:custDataLst>").unwrap();
    let end = xml[holder..].find("</p:custDataLst>").unwrap() + holder + "</p:custDataLst>".len();
    let custom = xml[holder..end].to_owned();
    let second = xml.find(r#"name="Contract shape"/><p:cNvSpPr/><p:nvPr/>"#).unwrap();
    let at = second + r#"name="Contract shape"/><p:cNvSpPr/><p:nvPr"#.len();
    let xml = format!("{}>{}</p:nvPr>{}", &xml[..at], custom, &xml[at + "/>".len()..]);
    let tree = ooxml_xml::parse(xml.as_bytes(), &ooxml_xml::Limits::default()).unwrap();
    made.with_tree(SLIDE, tree).unwrap()
}

/// The made-up record write: the shape's provenance tag holding `value`, as the chart and
/// text tools write a record (`ooxml_slides::provenance::tags::stored`, taken in whole).
struct Record {
    local: &'static str,
    value: &'static str,
}

impl DeckEdit for Record {
    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        working.mutating(SLIDE, self.local)?;
        let package = working.package_now()?;
        let stored = ooxml_slides::provenance::tags::stored(&package, SLIDE, self.local, PROVENANCE, Some(self.value))
            .map_err(|e| ToolError::internal(e.to_string(), "test"))?;
        working.adopt_stored(&stored)?;
        Ok(Value::Null)
    }
}

/// The made-up writer of the tags part itself (an undo's, or another editor's, whole part):
/// `ppt/tags/tag1.xml` with another tag beside the record.
struct PutTags;

impl DeckEdit for PutTags {
    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        const LIST: &str = r#"<p:tagLst xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:tag name="UVRT_PROVENANCE" val="{}"/><p:tag name="THEIRS" val="1"/></p:tagLst>"#;
        working.tree(TAGS)?;
        working.put(
            TAGS,
            ooxml_xml::parse(LIST.as_bytes(), &ooxml_xml::Limits::default()).unwrap(),
        );
        Ok(Value::Null)
    }
}

/// The made-up sharer of the tags part: the layout related to it, as a layout duplicated
/// shares every part its original relates to.
struct ShareTags;

impl DeckEdit for ShareTags {
    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        let package = working.package_now()?;
        let (package, _) =
            ooxml_opc::write::with_relationship(&package, LAYOUT, ooxml_slides::provenance::tags::REL_TAGS, TAGS)
                .map_err(|e| ToolError::internal(e.to_string(), "test"))?;
        working.adopt(&package)?;
        Ok(Value::Null)
    }
}

/// A record written on a shape whose tags part another shape shares copies the part first:
/// prepared before another writer changes that part, it is prepared again (its copy would
/// leave the change out).
#[test]
fn a_tags_part_copied_beside_a_change_to_it_is_prepared_again() {
    let (models, caller) = (models(), Caller::named("w"));
    let stored = stored_from(tagged(true));
    let record = prepared(
        &stored,
        &models,
        &Record {
            local: TITLE,
            value: "{\"v\":1}",
        },
    );
    let made = Mutex::new(None);
    editor(&stored, &models, &caller, &made, None).run(&PutTags).unwrap();
    assert!(stored.store().commit(&caller, record).is_none(), "prepared again");
    // and again: the copy has the other writer's tag
    let made = Mutex::new(None);
    editor(&stored, &models, &caller, &made, None)
        .run(&Record {
            local: TITLE,
            value: "{\"v\":1}",
        })
        .unwrap();
    let package = stored.head().doc().package().clone();
    let copy = String::from_utf8(package.read("ppt/tags/tag2.xml").unwrap().unwrap().to_vec()).unwrap();
    assert!(copy.contains("THEIRS"), "{copy}");
}

/// A record written in place on the only shape that relates to its tags part, prepared
/// before another writer makes a second part relate to it, is prepared again (the record
/// would reach both).
#[test]
fn a_tags_part_written_in_place_beside_a_second_user_is_prepared_again() {
    let (models, caller) = (models(), Caller::named("w"));
    let stored = stored_from(tagged(false));
    let record = prepared(
        &stored,
        &models,
        &Record {
            local: TITLE,
            value: "{\"v\":1}",
        },
    );
    let made = Mutex::new(None);
    editor(&stored, &models, &caller, &made, None).run(&ShareTags).unwrap();
    assert!(stored.store().commit(&caller, record).is_none(), "prepared again");
    // and again: the record goes to a copy of the shape's own, the shared part as it was
    let made = Mutex::new(None);
    editor(&stored, &models, &caller, &made, None)
        .run(&Record {
            local: TITLE,
            value: "{\"v\":1}",
        })
        .unwrap();
    let package = stored.head().doc().package().clone();
    let shared = String::from_utf8(package.read(TAGS).unwrap().unwrap().to_vec()).unwrap();
    assert!(!shared.contains("&quot;v&quot;"), "{shared}");
}

/// The made-up slide number written by reference: the title's first character, `A`, kept
/// as the number of slide 256 (it is 1: a renumbering writes it).
struct SlideFact;

impl DeckEdit for SlideFact {
    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        const FACTS: &str = r#"{"v":1,"facts":[{"source":"slide:s:256","slide":256,"text":"A","p":0,"at":0}]}"#;
        working.mutating(SLIDE, TITLE)?;
        let package = working.package_now()?;
        let stored = ooxml_slides::provenance::tags::stored(
            &package,
            SLIDE,
            TITLE,
            ooxml_slides::provenance::tags::FACTS_TAG,
            Some(FACTS),
        )
        .map_err(|e| ToolError::internal(e.to_string(), "test"))?;
        working.adopt_stored(&stored)?;
        Ok(Value::Null)
    }
}

/// The made-up edit that keeps the slide numbers by reference current (as one that moved a
/// slide, or a save, does), beside a change of its own (the shape 1.2 stamped).
struct Renumbering;

impl DeckEdit for Renumbering {
    /// (the slide by shape: the stamp beside the title meets nothing of it)
    fn reads_shapes_only(&self) -> bool {
        true
    }

    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        working.mutating(SLIDE, "2")?;
        Ok(Value::from(ooxml_tools_slides::slide_refs::keep_current(
            working, true,
        )?))
    }
}

/// An edit that keeps the slide numbers by reference current, prepared before another
/// writer adds one, is prepared again: it renumbers that one too.
#[test]
fn a_renumbering_beside_a_new_slide_number_is_prepared_again() {
    let (models, caller) = (models(), Caller::named("w"));
    let stored = stored();
    let renumbering = prepared(&stored, &models, &Renumbering);
    let made = Mutex::new(None);
    editor(&stored, &models, &caller, &made, None).run(&SlideFact).unwrap();
    assert!(stored.store().commit(&caller, renumbering).is_none(), "prepared again");
    let made = Mutex::new(None);
    let edited = editor(&stored, &models, &caller, &made, None)
        .run(&Renumbering)
        .unwrap();
    assert_eq!(edited.out.as_array().map(Vec::len), Some(1), "{}", edited.out);
}

struct Unlimited;
impl ooxml_base::CacheBudget for Unlimited {
    fn reserve(&self, _: usize) -> bool {
        true
    }
    fn release(&self, _: usize) {}
    fn used(&self) -> usize {
        0
    }
}

/// The made-up edit that writes the title as it is, read by shape: nothing changed, or with
/// the slide hidden too (an attribute of its root, so the slide is written whole).
struct SameAgain {
    hidden: bool,
}

impl DeckEdit for SameAgain {
    fn reads_shapes_only(&self) -> bool {
        true
    }

    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        working.reads_shape(SLIDE, TITLE);
        let tree = working.tree(SLIDE)?;
        let mut root = ooxml_xml::owned::Owned::open(tree.root());
        if self.hidden {
            root.set_attr("show", "0");
        }
        working.put(SLIDE, tree.with_root(Arc::new(root.close())));
        Ok(Value::Null)
    }
}

/// The slide of the newest version, as text.
fn slide_text(stored: &Stored<DeckDoc>) -> String {
    let bytes = stored.head().doc().package().read(SLIDE).unwrap().unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}

/// Another editor's version of the slide, made of the newest one, comes in: a shape added.
fn their_shape(stored: &Stored<DeckDoc>) {
    let their = stored_from(stored.head().doc().package().clone());
    let added =
        r#"<p:sp><p:nvSpPr><p:cNvPr id="9" name="Theirs"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr/></p:sp></p:spTree>"#;
    let xml = slide_text(&their).replace("</p:spTree>", added);
    let tree = ooxml_xml::parse(xml.as_bytes(), &ooxml_xml::Limits::default()).unwrap();
    let file = their
        .head()
        .doc()
        .package()
        .with_tree(SLIDE, tree)
        .unwrap()
        .save()
        .unwrap();
    let asked = ooxml_session::RefreshAsk {
        kind: ooxml_session::DocKind::Pptx,
        editor: "Ada",
        base: ooxml_session::AskedBase::Version(stored.head().seq().0),
        file: Arc::from(file),
        limits: ooxml_base::Limits::default(),
        budget: Arc::new(Unlimited),
    };
    let (done, _) = crate::refresh::refreshed(stored, &asked).unwrap();
    assert!(done.blocks.contains(&"256.9".to_owned()), "by shape: {:?}", done.blocks);
}

/// A slide written whole, prepared before another editor's version of that slide comes in
/// by shape, is prepared again: committed as it was, it would put the slide back without the
/// shape they added (writers' seed 337: a shape of theirs gone, no step having removed it).
#[test]
fn a_slide_written_whole_beside_their_shapes_is_prepared_again() {
    let stored = stored();
    let (models, caller) = (models(), Caller::named("w"));
    let hides = prepared(&stored, &models, &SameAgain { hidden: true });
    // (the slide as it was, its nodes made anew: nothing written)
    let same = prepared(&stored, &models, &SameAgain { hidden: false });
    assert!(same.is_empty(), "an equal slide is no change");
    their_shape(&stored);
    assert!(stored.store().commit(&caller, hides).is_none(), "prepared again");
    // and again, on the slide with their shape: it stays
    let made = Mutex::new(None);
    editor(&stored, &models, &caller, &made, None)
        .run(&SameAgain { hidden: true })
        .unwrap();
    assert!(slide_text(&stored).contains(r#"name="Theirs""#));
    assert!(slide_text(&stored).contains(r#"show="0""#));
}

/// A step that wrote a slide whole, then a shape they added to that slide: taking the step
/// back would put the slide back without their shape, so it is refused and their shape stands.
#[test]
fn an_undo_of_a_slide_written_whole_never_takes_their_shape() {
    let stored = stored();
    let (models, caller, made) = (models(), Caller::named("w"), Mutex::new(None));
    editor(&stored, &models, &caller, &made, None)
        .run(&SameAgain { hidden: true })
        .unwrap();
    let step = stored.head().seq();
    their_shape(&stored);
    assert!(stored.store().undo_step(step, &KeySet::new()).is_err());
    assert!(slide_text(&stored).contains(r#"name="Theirs""#));
}

/// An edit that wrote the slide as it was, prepared before a shape they added comes in, and
/// one run after it: neither makes a version, and their shape stands.
#[test]
fn an_equal_write_beside_their_shape_makes_no_version_and_keeps_it() {
    let stored = stored();
    let (models, caller, made) = (models(), Caller::named("w"), Mutex::new(None));
    let same = prepared(&stored, &models, &SameAgain { hidden: false });
    their_shape(&stored);
    let theirs = stored.head().seq();
    let _ = stored.store().commit(&caller, same);
    editor(&stored, &models, &caller, &made, None)
        .run(&SameAgain { hidden: false })
        .unwrap();
    assert_eq!(stored.head().seq(), theirs);
    assert!(slide_text(&stored).contains(r#"name="Theirs""#));
}

/// The made-up edit that names the deck's theme, a part every slide's text is laid out from.
struct NameTheme;

impl DeckEdit for NameTheme {
    fn reads_shapes_only(&self) -> bool {
        true
    }

    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        let deck = working.deck();
        let master = deck.slides().first().and_then(|slide| slide.master.clone()).unwrap();
        let theme = deck.theme_of(&master).unwrap().to_owned();
        let tree = working.tree(&theme)?;
        let mut root = ooxml_xml::owned::Owned::open(tree.root());
        root.set_attr("name", "Coast");
        working.put(&theme, tree.with_root(Arc::new(root.close())));
        Ok(Value::Null)
    }
}

/// The made-up edit of one shape of the slide: tied to a cell of its table, as an icon is, or named.
struct Tie {
    local: &'static str,
    tied: bool,
}

impl DeckEdit for Tie {
    fn reads_shapes_only(&self) -> bool {
        true
    }

    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        let bond = ooxml_slides::cell_bond::CellBond {
            table: 5,
            row: 1,
            column: 1,
            anchor: "center",
            at: (0, 0),
            table_at: (0, 0),
            nudge: (0, 0),
        };
        let bond = self.tied.then_some(&bond);
        // (without a bond the shape is stamped alone)
        working.mutating(SLIDE, self.local)?;
        working.change_shape(SLIDE, self.local, |shape| {
            Some((ooxml_slides::cell_bond::with_bond(shape, bond)?, ()))
        })?;
        Ok(Value::Null)
    }
}

/// An edit of the theme moves the icons in tables along. Prepared before another writer ties one it is
/// prepared again; beside a change of the table alone it is not, and that can be undone after it.
#[test]
fn a_theme_changed_beside_an_icon_tied_is_prepared_again_and_beside_a_table_it_is_not() {
    let (models, caller) = (models(), Caller::named("w"));
    let edit = |stored: &Stored<DeckDoc>, edit: &dyn DeckEdit| {
        let made = Mutex::new(None);
        editor(stored, &models, &caller, &made, None).run(edit).unwrap();
        stored.head().seq()
    };
    let deck = stored();
    let theme = prepared(&deck, &models, &NameTheme);
    let table = edit(
        &deck,
        &Tie {
            local: "5",
            tied: false,
        },
    );
    assert!(deck.store().commit(&caller, theme).is_some(), "the table is not read");
    assert!(deck.store().undo_step(table, &KeySet::new()).is_ok());
    let deck = stored();
    let theme = prepared(&deck, &models, &NameTheme);
    edit(
        &deck,
        &Tie {
            local: TITLE,
            tied: true,
        },
    );
    assert!(deck.store().commit(&caller, theme).is_none(), "prepared again");
}

const MASTER: &str = "ppt/slideMasters/slideMaster1.xml";
const PNG: &[u8] = b"\x89PNG another picture";
const SVG: &[u8] = b"<svg xmlns='http://www.w3.org/2000/svg'/>";

/// The made-up edit that shows an image, a bitmap or an SVG, from `part`.
struct Show {
    part: &'static str,
    svg: bool,
}

/// [`Show`] of a bitmap of its own, from the slide.
struct ShowOwn(&'static [u8]);

impl DeckEdit for ShowOwn {
    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        let shown = working.show_image(SLIDE, &Arc::from(self.0), Some(("png", "image/png")));
        shown.map(Value::from)
    }
}

impl DeckEdit for Show {
    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        let (data, kind) = if self.svg {
            (SVG, None)
        } else {
            (PNG, Some(("png", "image/png")))
        };
        working.show_image(self.part, &Arc::from(data), kind).map(Value::from)
    }
}

/// The made-up edit that lets go of the image the layout shows, and so of its file.
struct Hide {
    id: String,
}

impl DeckEdit for Hide {
    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        let package = working.package_now()?;
        let released = ooxml_opc::release::release(&package, LAYOUT, std::slice::from_ref(&self.id));
        working.adopt_released(&released.map_err(|e| ToolError::internal(e.to_string(), "test"))?)?;
        Ok(Value::Null)
    }
}

/// The relationships of `package`, saved and opened again, to a part it has not.
fn dangling(package: &Package) -> Vec<String> {
    let saved = Package::open(Arc::from(package.save().unwrap()), &Limits::default()).unwrap();
    let sources = saved
        .part_names()
        .into_iter()
        .filter_map(|name| ooxml_opc::name::rels_owner(&name));
    let targets = sources.flat_map(|source| {
        saved
            .relationships(&source)
            .unwrap()
            .iter()
            .cloned()
            .collect::<Vec<_>>()
    });
    let targets = targets.filter(|r| !r.external).filter_map(|r| r.target_part.clone());
    targets.filter(|target| !saved.has_part(target)).collect()
}

/// An edit that shows an image from a file the deck has, prepared before that file's last picture goes
/// beside it, is prepared again, and the saved deck relates to no part that is gone; two that show it at
/// once do not meet.
#[test]
fn an_image_shown_from_a_file_that_goes_beside_the_edit_is_prepared_again() {
    let (models, caller) = (models(), Caller::named("w"));
    for svg in [false, true] {
        let deck = stored();
        let edit = |edit: &dyn DeckEdit| {
            let made = Mutex::new(None);
            editor(&deck, &models, &caller, &made, None).run(edit).unwrap().out
        };
        let id = edit(&Show { part: LAYOUT, svg });
        let first = prepared(&deck, &models, &Show { part: SLIDE, svg });
        let second = prepared(&deck, &models, &Show { part: MASTER, svg });
        assert!(deck.store().commit(&caller, first).is_some());
        assert!(deck.store().commit(&caller, second).is_some(), "both show the file");
        let deck = stored();
        let edit = |edit: &dyn DeckEdit| {
            let made = Mutex::new(None);
            editor(&deck, &models, &caller, &made, None).run(edit).unwrap().out
        };
        assert_eq!(edit(&Show { part: LAYOUT, svg }), id);
        let show = prepared(&deck, &models, &Show { part: SLIDE, svg });
        edit(&Hide {
            id: id.as_str().unwrap().to_owned(),
        });
        assert!(deck.store().commit(&caller, show).is_none(), "prepared again");
        edit(&Show { part: SLIDE, svg });
        assert_eq!(dangling(deck.head().doc().package()), Vec::<String>::new());
    }
}

/// Two images of their own shown from one slide at once: both write its relationships, so the second is
/// prepared again, as it always was, and both are in the deck.
#[test]
fn two_images_of_their_own_shown_from_one_slide_are_both_there() {
    let (models, caller) = (models(), Caller::named("w"));
    let deck = stored();
    let (one, two) = (ShowOwn(b"\x89PNG one"), ShowOwn(b"\x89PNG two"));
    let first = prepared(&deck, &models, &one);
    let second = prepared(&deck, &models, &two);
    assert!(deck.store().commit(&caller, first).is_some());
    assert!(deck.store().commit(&caller, second).is_none());
    let made = Mutex::new(None);
    editor(&deck, &models, &caller, &made, None).run(&two).unwrap();
    let package = deck.head().doc().package().clone();
    let images = package
        .part_names()
        .into_iter()
        .filter(|part| part.starts_with("ppt/media/"));
    assert_eq!(images.count(), 3, "the slide's own beside them");
    assert_eq!(dangling(&package), Vec::<String>::new());
}
