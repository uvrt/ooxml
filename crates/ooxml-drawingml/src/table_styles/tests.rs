use super::catalogue::scheme_colour;
use super::*;
use ooxml_colour::{Transform, TransformKind};

#[test]
fn every_built_in_style_is_drawn_from_the_catalogue() {
    for (id, name) in BUILTIN {
        let style = builtin(&id.to_lowercase()).unwrap_or_else(|| panic!("{name} is missing"));
        assert_eq!(style.name.as_deref(), Some(name));
        assert!(style.region(Region::WholeTable).is_some(), "{name} has no wholeTbl");
    }
    assert!(builtin("{00000000-0000-0000-0000-000000000000}").is_none());
}

#[test]
fn a_measured_style_carries_its_colours_and_widths() {
    // Light Style 1 - Accent 1: wholeTbl's 1 pt accent1 top, band1H accent1 at 20 % alpha
    let style = builtin("{3B4B98B0-60AC-42C2-AFA5-B58CD77FA1E5}").unwrap_or_else(|| panic!("missing"));
    let whole = style
        .region(Region::WholeTable)
        .unwrap_or_else(|| panic!("no wholeTbl"));
    let Some(Border::Line(top)) = &whole.borders.top else {
        panic!("no top");
    };
    assert_eq!(top.width, Some(12_700.0));
    assert_eq!(top.fill, Some(Fill::Solid(scheme_colour("accent1"))));
    let band = style.region(Region::Band1H).unwrap_or_else(|| panic!("no band1H"));
    assert_eq!(
        band.fill,
        Some(Fill::Solid(SourceColour::Scheme {
            slot: "accent1".into(),
            transforms: vec![Transform {
                kind: TransformKind::Alpha,
                value: 20_000.0
            }],
        }))
    );
    let header = style.region(Region::FirstRow).and_then(|r| r.text.as_ref());
    assert_eq!(header.and_then(|t| t.bold), Some(true));
}

#[test]
fn a_themed_style_is_read_from_its_definition() {
    // Themed Style 1 - Accent 2: on fill style 2 in accent2, lines line style 1, minor face
    let style = builtin("{284E427A-3D55-4303-BF80-6455036E1DE7}").unwrap_or_else(|| panic!("missing"));
    let background = style.background.as_ref().unwrap_or_else(|| panic!("no tblBg"));
    assert_eq!(background.fill_ref.as_ref().map(|r| r.idx), Some(2));
    assert_eq!(background.effect_ref.as_ref().map(|r| r.idx), Some(1));
    let whole = style
        .region(Region::WholeTable)
        .unwrap_or_else(|| panic!("no wholeTbl"));
    let Some(Border::Reference(line)) = &whole.borders.inside_v else {
        panic!("no insideV");
    };
    assert_eq!(line.colour, Some(scheme_colour("accent2")));
    let text = whole.text.as_ref().unwrap_or_else(|| panic!("no tcTxStyle"));
    assert_eq!(text.latin.as_deref(), Some("+mn-lt"));
    assert_eq!(text.colour, Some(scheme_colour("dk1")));
    let header = style.region(Region::FirstRow).unwrap_or_else(|| panic!("no firstRow"));
    assert!(matches!(&header.borders.inside_v, Some(Border::Line(l)) if l.fill == Some(Fill::None)));
}

/// A region as the data file writes it: fill, text colour, bold, lines (`side=points:colour`).
fn written(region: &RegionStyle) -> String {
    let colour = |c: &SourceColour| match c {
        SourceColour::Scheme { slot, transforms } => std::iter::once(slot.clone())
            .chain(
                transforms
                    .iter()
                    .map(|t| format!("{}{}", t.kind.name(), t.value / 1000.0)),
            )
            .collect::<Vec<_>>()
            .join("/"),
        other => format!("{other:?}"),
    };
    let fill = |f: Option<&Fill>| match f {
        Some(Fill::Solid(c)) => colour(c),
        Some(Fill::None) => "none".into(),
        None => "-".into(),
        other => format!("{other:?}"),
    };
    let text = region.text.as_ref();
    let b = &region.borders;
    let lines: Vec<String> = [
        ("left", &b.left),
        ("right", &b.right),
        ("top", &b.top),
        ("bottom", &b.bottom),
        ("insideH", &b.inside_h),
        ("insideV", &b.inside_v),
    ]
    .into_iter()
    .filter_map(|(side, line)| match line {
        Some(Border::Line(o)) => Some(format!(
            "{side}={}:{}",
            o.width.unwrap_or(0.0) / 12_700.0,
            fill(o.fill.as_ref())
        )),
        Some(Border::Reference(r)) => Some(format!(
            "{side}=ref{}:{}",
            r.idx,
            r.colour.as_ref().map_or("-".into(), colour)
        )),
        None => None,
    })
    .collect();
    format!(
        "{} {} {} {}",
        fill(region.fill.as_ref()),
        text.and_then(|t| t.colour.as_ref()).map_or("-".into(), colour),
        u8::from(text.and_then(|t| t.bold) == Some(true)),
        if lines.is_empty() { "-".into() } else { lines.join(",") }
    )
}

/// One style of each measured family pinned to its measured values (PowerPoint 16, through
/// pptx2svg 0.3.10's catalogue): an edit of `data/table-styles.tsv` that changes one fails here.
#[test]
fn one_style_of_each_family_keeps_its_measured_values() {
    let pinned: [(&str, &[(Region, &str)]); 9] = [
        (
            "{5940675A-B579-460E-94D1-54222C63F5DA}",
            &[(
                Region::WholeTable,
                "- dk1 0 left=1:dk1,right=1:dk1,top=1:dk1,bottom=1:dk1,insideH=1:dk1,insideV=1:dk1",
            )],
        ),
        (
            "{9D7B26C5-4107-4FEC-AEDC-1716B250A1EF}",
            &[
                (Region::WholeTable, "- dk1 0 top=1:dk1,bottom=1:dk1"),
                (Region::Band1H, "dk1/alpha20 - 0 -"),
                (Region::FirstRow, "- - 1 bottom=1:dk1"),
            ],
        ),
        (
            "{7E9639D4-E3E2-4D34-9284-5A2195B3D0D7}",
            &[
                (
                    Region::WholeTable,
                    "- dk1 0 left=1:dk1,right=1:dk1,top=1:dk1,bottom=1:dk1",
                ),
                (Region::Band1H, "- - 0 top=1:dk1,bottom=1:dk1"),
                (Region::LastRow, "- - 1 top=3:dk1"),
                (Region::FirstRow, "dk1 lt1 1 -"),
            ],
        ),
        (
            "{616DA210-FB5B-4158-B5E0-FEB733F419BA}",
            &[(Region::FirstRow, "- - 1 bottom=2:dk1")],
        ),
        (
            "{793D81CF-94F2-401A-BA57-92F5A7B2D0C5}",
            &[
                (
                    Region::WholeTable,
                    "lt1 dk1 0 left=1:dk1,right=1:dk1,top=1:dk1,bottom=1:dk1,insideH=1:dk1",
                ),
                (Region::Band1V, "dk1/tint20 - 0 -"),
            ],
        ),
        (
            "{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}",
            &[
                (
                    Region::WholeTable,
                    "accent1/tint20 dk1 0 left=1:lt1,right=1:lt1,top=1:lt1,bottom=1:lt1,insideH=1:lt1,insideV=1:lt1",
                ),
                (Region::Band1H, "accent1/tint40 - 0 -"),
                (Region::FirstRow, "accent1 lt1 1 bottom=3:lt1"),
            ],
        ),
        (
            "{D7AC3CCA-C797-4891-BE02-D94E43425B78}",
            &[(
                Region::WholeTable,
                "dk1/tint20 dk1 0 left=1:dk1/alpha80,right=1:dk1,top=1:dk1,bottom=1:dk1,insideH=1:dk1,insideV=1:dk1",
            )],
        ),
        (
            "{E8034E78-7F5D-4C2E-B375-FC64B27BC917}",
            &[
                (Region::WholeTable, "dk1/tint20 dk1/tint20 0 -"),
                (Region::LastCol, "accent3/tint95 lt1 1 left=2:lt1"),
            ],
        ),
        (
            "{5202B0CA-FC54-4496-8BCA-5EF66A818D29}",
            &[(Region::LastRow, "- - 1 top=3:dk1")],
        ),
    ];
    for (id, regions) in pinned {
        let style = builtin(id).unwrap_or_else(|| panic!("{id} is missing"));
        for (region, expected) in regions {
            let found = style.region(*region).map(written);
            assert_eq!(found.as_deref(), Some(*expected), "{id} {}", region.local());
        }
    }
}

/// Themed Style 2 - Accent 1 pinned to its measured definition: on fill style 3 and effect
/// style 3 in accent1; line style 1 in accent1 tinted 50 % round the outside; banded lt1 at
/// 20 % alpha; no line under the header's last cell.
#[test]
fn a_themed_style_keeps_its_measured_definition() {
    let themed = builtin("{D113A9D2-9D6B-4929-AA2D-F23B5EE8CBE7}").unwrap_or_else(|| panic!("missing"));
    let background = themed.background.as_ref().unwrap_or_else(|| panic!("no tblBg"));
    assert_eq!(
        (
            background.fill_ref.as_ref().map(|r| r.idx),
            background.effect_ref.as_ref().map(|r| r.idx)
        ),
        (Some(3), Some(3))
    );
    let found = |region| themed.region(region).map(written);
    assert_eq!(
        found(Region::WholeTable).as_deref(),
        Some("- lt1 0 left=ref1:accent1/tint50,right=ref1:accent1/tint50,top=ref1:accent1/tint50,bottom=ref1:accent1/tint50")
    );
    assert_eq!(found(Region::Band1H).as_deref(), Some("lt1/alpha20 - 0 -"));
    assert_eq!(found(Region::FirstRow).as_deref(), Some("none - 1 bottom=ref3:lt1"));
    assert_eq!(found(Region::NeCell).as_deref(), Some("- - 0 bottom=0:none"));
}

#[test]
fn each_style_read_when_asked_is_the_style_the_whole_file_read_at_once_gives() {
    // the reference: the file read whole, in order (how every style was read at the first
    // table before)
    let whole = super::catalogue::styles(builtin_name);
    assert_eq!(whole.len(), BUILTIN.len());
    for (guid, style) in &whole {
        // any case, asked twice: the same style each time
        let asked = builtin(&guid.to_lowercase()).unwrap_or_else(|| panic!("{guid} is missing"));
        assert_eq!(*asked, *style, "{guid}");
        assert!(Arc::ptr_eq(&asked, &builtin(guid).unwrap_or_else(|| panic!("{guid}"))));
    }
    for (id, _) in BUILTIN {
        assert!(whole.contains_key(&id.to_uppercase()), "{id}");
    }
}
