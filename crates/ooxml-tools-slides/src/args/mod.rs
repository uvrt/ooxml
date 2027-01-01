//! The PowerPoint tools' arguments, one module each, their descriptions as Markdown beside
//! them: pptx-agent 0.1.27's definitions, byte-equal (`tests/golden`); the types several
//! share in [`common`].

mod add_connector;
mod add_picture;
mod add_shape;
mod add_slide;
mod add_svg;
mod add_table;
mod arrange;
mod comments;
pub mod common;
mod compare_slides;
mod design_facts;
mod draft_slides;
mod edit_master;
mod edit_table;
mod follow_sample;
mod format_text;
pub mod look;
mod manage_slides;
mod read_slides;
mod set_shape;
mod set_text;
mod set_theme;
mod tiles;

pub use add_connector::{AddConnector, AddConnectorItem, AddConnectorKind};
pub use add_picture::{AddPicture, AddPictureAlign, AddPictureAnchor, AddPictureItem, AddPictureKeep, AddPictureTile};
pub use add_shape::{AddShape, AddShapeItem, AddShapePreset};
pub use add_slide::AddSlide;
pub use add_svg::{AddSvg, AddSvgText};
pub use add_table::AddTable;
pub use arrange::{Arrange, ArrangeAction, ArrangeAxis, ArrangeEdge, ArrangeWithin};
pub use comments::{Comments, CommentsAction, CommentsItem};
pub use common::{
    Adjustment, AdjustmentUnit, Align, Anchor, Arrowhead, Autofit, Bounds, Bullet, Dash, End, Format, Insets, Line,
    Paragraph, Run, Side, TextFrame,
};
pub use compare_slides::{CompareSlides, CompareSlidesReference};
pub use design_facts::{DesignFacts, DesignFactsInclude};
pub use draft_slides::DraftSlides;
pub use edit_master::{EditMaster, EditMasterAction, EditMasterType};
pub use edit_table::{
    EditTable, EditTableAction, EditTableBorders, EditTableCells, EditTableFlags, EditTableSide, EditTableSpan,
};
pub use follow_sample::{FollowSample, FollowSampleRemove, FollowSampleReport};
pub use format_text::{FormatText, FormatTextItem};
pub use manage_slides::{ManageSlides, ManageSlidesAction};
pub use read_slides::{ReadSlides, ReadSlidesDetail};
pub use set_shape::{Flip, SetShape, SetShapeItem};
pub use set_text::{SetText, SetTextItem};
pub use set_theme::{
    SetTheme, SetThemeBorder, SetThemeColors, SetThemeDefaultText, SetThemeFonts, SetThemeLook, SetThemeRegion,
    SetThemeRegionLook, SetThemeSide, SetThemeSlot, SetThemeTableStyle,
};
pub use tiles::{Tiles, TilesGrid};
