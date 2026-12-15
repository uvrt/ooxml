"""``read_batch`` (round 32, R15): many reading calls in one, each answered as if called
alone with its own size budget, in the ``review`` role, never an undo step or checks; what
does not fit the reply is listed with the call that asks for it.  Made-up tools only."""

from __future__ import annotations



from ooxml_edit.tools import (REVIEW, shared)



# -- the definition --------------------------------------------------------------------------


def test_read_batch_is_a_readers_tool_that_changes_nothing_and_says_it_is_for_many_reads():
    read_batch = shared.READ_BATCH
    assert read_batch.composite and not read_batch.mutates and not read_batch.strict
    assert read_batch.roles == {REVIEW} and read_batch.core
    assert "many" in read_batch.description and "Changes nothing" in read_batch.description
    assert "undo" not in read_batch.description
    assert read_batch not in shared.SESSION_TOOLS     # a library lists it itself
    assert shared.definition("read_batch").same_definition(read_batch)


# -- reading -------------------------------------------------------------------------------


# -- budgets -------------------------------------------------------------------------------


