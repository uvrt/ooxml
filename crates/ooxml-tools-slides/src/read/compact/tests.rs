use super::on_sheet;
use ooxml_slides_layout::text_chain::{Layer as TextLayer, Source};
use ooxml_slides_layout::Layer;

#[test]
fn a_template_read_as_a_slide_names_its_own_list_style_by_its_part() {
    let own = Source::Layer(TextLayer::ListStyle, 0);
    // 0.1's `layer_of`: an `a:lstStyle` in a master part is `master`, in a layout part `layout`
    assert_eq!(on_sheet(own, Layer::Master).source_name(), "master lvl1");
    assert_eq!(on_sheet(own, Layer::Layout).source_name(), "layout lvl1");
    assert_eq!(on_sheet(own, Layer::Slide).source_name(), "list style lvl1");
    // other layers keep their names
    let style = Source::Layer(TextLayer::Master, 1);
    assert_eq!(on_sheet(style, Layer::Layout).source_name(), "master lvl2");
    assert_eq!(on_sheet(Source::Run, Layer::Master).source_name(), "run");
}
