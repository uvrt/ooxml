//! Owns: the supply protocol's values (round 71): a format's Markdown reading, asked to
//! describe its pictures or embedded objects, gives either a piece of text or a request for
//! one marker's description ([`Piece`], [`Request`]); its caller answers the requests in any
//! order, the reading reads ahead within its bounds ([`Ahead`]) and writes each answer
//! framed where it belongs, the text released in document order. The reading never calls
//! its caller: a request is a value it yields, so nothing is held while an answer is made.
//!
//! Every format's reading shares these; how a description is written into Markdown (framed,
//! escaped) is ooxml-markdown's `supply`.
//!
//! Must not: frame or escape text, or know any format.

/// What a description describes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Described {
    /// A picture (its marker a Markdown image, or an `<img>` in an HTML table).
    Picture,
    /// An embedded object (its marker a link `[Embedded object: ...](...)`).
    Embedded,
}

impl Described {
    /// Its name: `picture` or `embedded`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Described::Picture => "picture",
            Described::Embedded => "embedded",
        }
    }
}

/// Where a description goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Context {
    /// As a block of its own after the block that holds the marker (indented inside a list
    /// item or a quote): its text written as Markdown, line for line.
    Block,
    /// Inline right after the marker, in a table cell: its lines joined, escaped for the
    /// cell.
    Cell,
    /// Of a marker in a table cell, written after the table (its outermost one) as a note
    /// the cell points to ([`CellDescriptions::AfterTable`]): its text written as Markdown,
    /// line for line.
    AfterTable,
}

impl Context {
    /// Its name: `block` or `cell`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Context::Block => "block",
            Context::Cell => "cell",
            Context::AfterTable => "after_table",
        }
    }
}

/// Where the description of a marker in a table cell is written.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum CellDescriptions {
    /// In the cell, right after the marker ([`Context::Cell`]): its lines joined by `<br>`,
    /// escaped for the cell. The default.
    #[default]
    Inline,
    /// After the table (its outermost one, in the frame the table is in), as a note
    /// definition `[^picture-N]:` (or `[^embedded-N]:`) its following lines indented by 4,
    /// the cell pointing to it (`[^picture-N]` right after the marker); the request's
    /// context [`Context::AfterTable`].
    AfterTable,
    /// After the table where the answer has more than one line that is not blank, or a line
    /// that starts a block (`|`, `#`, `>`, a list marker, a code fence); else in the cell.
    /// The request's context is [`Context::Cell`]: a one-line answer stays there.
    Auto,
}

impl CellDescriptions {
    /// Every placement's name, in order.
    pub const NAMES: [&'static str; 3] = ["inline", "after_table", "auto"];

    /// Its name: `inline`, `after_table` or `auto`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            CellDescriptions::Inline => "inline",
            CellDescriptions::AfterTable => "after_table",
            CellDescriptions::Auto => "auto",
        }
    }

    /// The placement named `name` ([`CellDescriptions::NAMES`]).
    #[must_use]
    pub fn named(name: &str) -> Option<CellDescriptions> {
        [
            CellDescriptions::Inline,
            CellDescriptions::AfterTable,
            CellDescriptions::Auto,
        ]
        .into_iter()
        .find(|c| c.name() == name)
    }
}

/// A reading's request for one marker's description: answered once, before the reading goes
/// on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Request {
    /// What the marker shows.
    pub kind: Described,
    /// Its place among the reading's records of its kind, from 1.
    pub ordinal: usize,
    /// Where the description goes.
    pub context: Context,
}

/// The most characters of Markdown before a marker a request carries ([`Before`]).
pub const MAX_BEFORE_CHARS: usize = 65_536;

/// Where a reading is asked for it, what comes before a request's marker: the same whatever
/// order the answers come in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Before {
    /// The last characters (at most the number asked for) of the reading's own Markdown
    /// before the marker: the Markdown written without any description.
    pub text: String,
    /// Where the marker starts in that Markdown (written without descriptions), in
    /// characters: a reading without descriptions gives its record this offset.
    pub plain_offset: usize,
}

/// What a reading asked to describe gives next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Piece {
    /// Markdown text.
    Text(String),
    /// A description asked for: answer it in any order ([`Request`]); the reading reads on
    /// while answers are outstanding, up to its bounds ([`Ahead`]). Where the text before
    /// the marker is asked for, with it ([`Before`]).
    Request(Request, Option<Before>),
    /// The reading has reached a bound (or its end) and waits for the answer to this
    /// request, the oldest outstanding one: nothing more comes until it is answered.
    Wait(Request),
}

/// How far a reading reads ahead of the answers it waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ahead {
    /// The most requests outstanding (asked, not yet answered) at once; at least 1.
    pub requests: usize,
    /// The most Markdown held, in bytes, behind the oldest outstanding request: once it is
    /// reached, no more is read (a block read whole may pass it by its own size).
    pub held_bytes: usize,
}

impl Default for Ahead {
    /// 64 requests and 8 MiB.
    fn default() -> Ahead {
        Ahead {
            requests: 64,
            held_bytes: 8 << 20,
        }
    }
}

/// Why an answer is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SupplyError {
    /// No request for this record is outstanding: it was never asked for (yet), or has no
    /// marker.
    #[error("no description of {} {ordinal} is asked for: answer only the requests the reading gives", .kind.name())]
    NotAsked {
        /// What the answer names.
        kind: Described,
        /// Its ordinal.
        ordinal: usize,
    },
    /// The request was answered before.
    #[error("the description of {} {ordinal} was already supplied: each request is answered once", .kind.name())]
    Answered {
        /// What the answer names.
        kind: Described,
        /// Its ordinal.
        ordinal: usize,
    },
}

/// Which records a reading asks descriptions for: none by default, when it yields no
/// request at all.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Asks {
    /// The pictures.
    pub pictures: bool,
    /// The embedded objects.
    pub embedded: bool,
}

impl Asks {
    /// Whether it asks for `kind`.
    #[must_use]
    pub fn asks(self, kind: Described) -> bool {
        match kind {
            Described::Picture => self.pictures,
            Described::Embedded => self.embedded,
        }
    }

    /// Whether it asks for anything.
    #[must_use]
    pub fn any(self) -> bool {
        self.pictures || self.embedded
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_by_kind() {
        let asks = Asks {
            pictures: true,
            embedded: false,
        };
        assert!(asks.asks(Described::Picture) && !asks.asks(Described::Embedded) && asks.any());
        assert!(!Asks::default().any());
        assert_eq!((Described::Embedded.name(), Context::Cell.name()), ("embedded", "cell"));
        assert_eq!(Context::AfterTable.name(), "after_table");
        for name in CellDescriptions::NAMES {
            assert_eq!(CellDescriptions::named(name).map(CellDescriptions::name), Some(name));
        }
        assert_eq!(CellDescriptions::named("after"), None);
        assert_eq!(CellDescriptions::default(), CellDescriptions::Inline);
    }
}
