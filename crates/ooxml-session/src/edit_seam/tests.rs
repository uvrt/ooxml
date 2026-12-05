use super::*;
use crate::model::{PackageDoc, PartChange, PartContent};
use ooxml_store::{StoreConfig, Txn};
use ooxml_zip::{Method, NewEntry, Writer};

struct Still;

impl ooxml_store::Clock for Still {
    fn monotonic(&self) -> Duration {
        Duration::ZERO
    }
}

fn store() -> Store<PackageDoc> {
    let mut writer = Writer::new();
    let entry = NewEntry {
        name: "[Content_Types].xml".into(),
        method: Method::Deflated,
        dos_time: 0,
        dos_date: 33,
        external_attr: 0,
        create_system: 3,
    };
    writer.add(&entry, b"<Types/>").unwrap();
    let bytes: Arc<[u8]> = writer.finish(b"").unwrap().into();
    let package = Package::open(bytes, &ooxml_base::Limits::default()).unwrap();
    Store::new(PackageDoc::new(package), StoreConfig::default(), Arc::new(Still))
}

/// Puts `part` with `bytes`, or refuses.
struct Put(&'static str, Option<&'static [u8]>);

impl Command<PackageDoc> for Put {
    type Out = &'static str;
    type Error = CommitRefused<PackageDoc>;

    fn validate(&self, _doc: &PackageDoc) -> Result<(), Self::Error> {
        Ok(())
    }

    fn prepare(&self, tx: &mut Txn<'_, PackageDoc>) -> Result<&'static str, Self::Error> {
        let Some(bytes) = self.1 else {
            return Err(CommitRefused::Tool(ToolError::internal("no", "test")));
        };
        tx.write(PartChange::Put {
            part: self.0.to_owned(),
            content: PartContent::Bytes(Arc::from(bytes)),
        })?;
        Ok(self.0)
    }
}

#[test]
fn a_call_s_commits_make_one_made_from_its_first_to_its_last() {
    let store = store();
    let caller = Caller::anonymous();
    let slot = Mutex::new(None);
    let at = CallCommit {
        store: &store,
        caller: &caller,
        txn: None,
        made: &slot,
    };
    let start = store.snapshot();
    assert_eq!(commit_call(at, &Put("/a.bin", Some(b"a"))).unwrap(), ("/a.bin", true));
    assert_eq!(commit_call(at, &Put("/b.bin", Some(b"b"))).unwrap(), ("/b.bin", true));
    let made = Made::<PackageDoc>::taken(slot).unwrap();
    assert_eq!(made.before.seq(), start.seq());
    assert!(made.first.seq() < made.last.seq());
    assert_eq!(made.last.seq(), store.snapshot().seq());
    assert!(!made.batch);
    let finished = made.finished(PackageDoc::package);
    assert_eq!(finished.first, finished.last.seq() - 1);
}

#[test]
fn a_refusal_changes_nothing_and_makes_nothing() {
    let store = store();
    let caller = Caller::anonymous();
    let slot = Mutex::new(None);
    let at = CallCommit {
        store: &store,
        caller: &caller,
        txn: None,
        made: &slot,
    };
    let start = store.snapshot();
    let error = commit_call(at, &Put("/a.bin", None)).unwrap_err();
    assert_eq!(error.message(), "no");
    assert_eq!(store.snapshot().seq(), start.seq());
    assert!(Made::<PackageDoc>::taken(slot).is_none());
}
