"""What Word showed lane ph4-wf's probes (``probes/word_{contrast,overflow,alignment}_probe.py``;
``observations/contrast-word.json``, ``overflow-word.json``, ``alignment-word.json``, Word 16.106
for Mac, en_US), stated as the rules Word check's contrast, overflow and alignment facts follow:
each rule held to every case Word answered.  The layout's own agreement with the alignment
recording is ``crates/ooxml-oracle/tests/integration/word_observed/alignment.rs``."""

from __future__ import annotations

from recorded import observed  # noqa: I001  (puts the probes on the path)

CONTRAST = observed("contrast-word.json")
OVERFLOW = observed("overflow-word.json")
ALIGNMENT = observed("alignment-word.json")
#: Every case of the three observations is compared with.
READS = set(CONTRAST | OVERFLOW | ALIGNMENT)


def channels(fill: str) -> tuple[int, int, int]:
    return int(fill[0:2], 16), int(fill[2:4], 16), int(fill[4:6], 16)


def dark(fill: str) -> bool:
    """Word turns automatic text white on ``fill``: 0.30 R + 0.59 G + 0.11 B below 60."""
    r, g, b = channels(fill)
    return 30 * r + 59 * g + 11 * b < 6000


def test_automatic_text_is_white_on_a_dark_shading_or_fill_and_the_screen_agrees():
    sweeps = list(CONTRAST["threshold"].values()) + list(CONTRAST["fine"].values())
    cases = [case for sweep in sweeps for case in sweep["cases"]]
    assert len(cases) > 150 and all(sweep["outcome"] == "done" for sweep in sweeps)
    for case in cases:
        assert case["text"] == ("FFFFFF" if dark(case["fill"]) else "000000"), case
    on_screen = [case["screen_agrees"] for case in cases if "screen_agrees" in case]
    assert len(on_screen) > 100 and all(on_screen)
    # where the rule's line falls: grey 3B / 3C, red C7 / C8, green 65 / 66; blue never
    assert dark("3B3B3B") and not dark("3C3C3C") and dark("C70000") and not dark("C80000")
    assert dark("006500") and not dark("006600") and dark("0000FF")


def test_a_highlight_never_turns_automatic_text_white():
    assert CONTRAST["locale"] == "en_US" and CONTRAST["text"]
    cases = CONTRAST["highlight"]["cases"]
    assert len(cases) == 16
    assert all(case["text"] == "000000" and case["screen"]["text"] == "000000" for case in cases)


def test_highlight_is_over_run_shading_over_paragraph_shading_over_cell_shading():
    layers = CONTRAST["stacking"]["layers"]
    order = ("highlight", "run", "paragraph", "cell")
    for case in CONTRAST["stacking"]["cases"]:
        named = sorted(case["layers"], key=lambda n: order.index(n.split()[-1]))
        assert case["gap"] == layers[named[0]], case
        # automatic text follows the topmost shading, never the highlight
        shading = [n for n in named if not n.endswith("highlight")][0]
        assert case["text"] == ("FFFFFF" if dark(layers[shading]) else "000000"), case
        assert (case["screen"]["text"] == "FFFFFF") == (case["text"] == "FFFFFF"), case


def test_the_page_colour_is_on_screen_only_and_whitens_text_only_when_displayed():
    for case in CONTRAST["page_colour"]:
        assert case["pdf_page"] == "FFFFFF" and case["text"] == "000000", case
        if "screen" not in case:
            continue
        assert case["screen"]["text"] == ("FFFFFF" if case["display_background_shape"] and dark(case["fill"])
                                          else "000000"), case
        assert max(abs(a - b) for a, b in zip(channels(case["screen"]["behind"]), channels(case["fill"]))) <= 0x20


def test_text_past_its_room_is_clipped_not_drawn_beyond():
    cases = OVERFLOW["cases"]
    assert OVERFLOW["locale"] == "en_US"
    for name in ("text_box", "vml_box", "vml_box_fit", "exact_row", "frame"):
        for picture in (cases[name]["pdf"]["picture"], cases[name]["screen"]):
            assert picture["ink_below_rows"] == 0 and picture["outline_pt"][1] < 52, (name, picture)
        # every line is in the PDF's text, the hidden ones clipped
        assert len(cases[name]["pdf"]["placed"]) == 10, name
    # a DrawingML box without autofit clips its text at its bottom inset (50.4 - 7.2 pt)
    assert cases["text_box"]["pdf"]["picture"]["ink_inside_last_pt"] == 43.2
    # a box with spAutoFit grows to its ten lines on open; VML's fit-shape-to-text does not
    assert cases["text_box_autofit"]["pdf"]["picture"]["outline_pt"][1] > 140
    assert cases["text_box_autofit"]["screen"]["outline_pt"][1] > 140


def test_an_exact_line_smaller_than_its_text_draws_the_glyphs_whole():
    exact, single = (OVERFLOW["cases"][n]["pdf"]["picture"] for n in ("exact_line", "single_line"))
    assert exact["ink_above_rows"] > 0  # the glyphs rise above the 12 pt line, not cut
    height = exact["ink_pt"][1] - exact["ink_pt"][0]
    assert abs(height - (single["ink_pt"][1] - single["ink_pt"][0])) < 0.5
    screen = OVERFLOW["cases"]["exact_line"]["screen"]
    assert screen["ink_above_rows"] > 0


def test_text_past_the_page_edge_is_placed_there_and_cut_by_the_page():
    cases = OVERFLOW["cases"]
    assert cases["negative_indent"]["pdf"]["placed"]["Indented"][0] < 0
    assert cases["negative_indent"]["pdf"]["picture"]["ink_px"][0] == 0
    assert cases["wide_table"]["pdf"]["placed"]["Cell 6"][0] > cases["wide_table"]["pdf"]["page_width"]


def test_word_draws_block_edges_on_the_layout_grid_and_floats_exactly():
    offsets = ALIGNMENT["offsets_twips"]
    assert ALIGNMENT["locale"] == "en_US"
    for name in ("paragraphs", "tables"):
        for left, _ in ALIGNMENT["cases"][name]["pdf"]["fills"]:
            assert abs(left / 0.24 - round(left / 0.24)) < 0.01, (name, left)
    floats = [left for left, _ in ALIGNMENT["cases"]["floats"]["pdf"]["fills"]]
    assert [round((x - floats[0]) * 20) for x in floats] == offsets


def test_on_screen_at_100_percent_edges_move_in_whole_points():
    for name, case in ALIGNMENT["cases"].items():
        screen = case["screen"]
        assert screen["bands"] == len(ALIGNMENT["offsets_twips"]) and abs(screen["px_per_pt"] - 2) < 0.02, name
        assert all(px % 2 == 0 for px in screen["lefts"]), name
    # the smallest offsets that moved an edge on screen: a paragraph's 1 twip, a table's 5, a float's 10
    first = {name: ALIGNMENT["offsets_twips"][next(k for k, px in enumerate(case["screen"]["lefts"]) if px)]
             for name, case in ALIGNMENT["cases"].items()}
    assert first == {"paragraphs": 1, "tables": 5, "floats": 10}
