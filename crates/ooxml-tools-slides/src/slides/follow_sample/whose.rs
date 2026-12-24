//! Owns: whose look a copy ends with when its sample is followed ([`decide`]): the one rule for
//! a colour ([`super::colours`]) and for a number a shape is drawn by ([`super::boxes`]).
//!
//! - Only the copy changed it: it keeps its own.
//! - Only the sample did: the copy takes the sample's, unless another copy has its own there:
//!   then it shows a value, and each copy keeps its own, said.
//! - Both did, or nothing records what the sample had: the copy keeps its own, said ([`Why`]).
//! - The call has every copy take the sample's: it does, and whether it lost its own is said.
//!
//! Must not: compare anything, or word the reply.

/// Whose look a copy ends with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Choice {
    /// Its own.
    Keep,
    /// The sample's, which changed since the copy was made.
    Take,
    /// What following gives without a look to protect.
    Follow,
}

/// Why a look unlike the sample's was kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Why {
    /// The sample changed it, and the copies have their own.
    Own,
    /// Nothing records what the sample had.
    Unknown,
}

/// A colour or a number on the sample and the copy, compared.
pub(super) struct Case {
    /// Whether the copy's is the sample's.
    pub alike: bool,
    pub recorded: Option<Recorded>,
    /// Whether the copy states one.
    pub stated: bool,
    /// Whether the call has every copy take the sample's.
    pub take: bool,
}

/// It compared with what the copy's record says the sample had.
pub(super) struct Recorded {
    /// Whether the sample's is still that.
    pub unchanged: bool,
    /// Whether the copy's is its own, and whether any recorded copy's is.
    pub own: bool,
    pub others: bool,
}

pub(super) struct Whose {
    pub choice: Choice,
    /// Why, where the copy keeps one the sample may have changed.
    pub why: Option<Why>,
    /// Whether the copy lost one of its own.
    pub lost: bool,
}

pub(super) fn decide(case: &Case) -> Whose {
    let (choice, why) = match &case.recorded {
        _ if case.alike => (Choice::Follow, None),
        _ if case.take => (Choice::Take, None),
        Some(was) if was.unchanged => (Choice::Keep, None),
        Some(was) if was.own || was.others => (Choice::Keep, Some(Why::Own)),
        Some(_) => (Choice::Take, None),
        None if case.stated => (Choice::Keep, Some(Why::Unknown)),
        None => (Choice::Follow, None),
    };
    let own = case.recorded.as_ref().map_or(case.stated, |was| was.own);
    Whose {
        choice,
        why,
        lost: case.take && !case.alike && own,
    }
}
