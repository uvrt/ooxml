//! Owns: drawing documents that open with the same picture -- a slide whose first member is
//! its background picture -- without scaling that picture again for each ([`Backdrops`]).
//! resvg paints the root's members in order onto one pixmap, so a document drawn onto the
//! pixmap its first member alone was drawn on, without that member, is the same pixels as
//! the document drawn whole. The pixmap a first picture makes is kept by the picture's
//! markup, the document's root and the options' size and background, for the few last
//! asked for.
//!
//! Must not: keep a member that names a resource (`url(#...)`, `href="#..."`) as a backdrop,
//! or any member but a root's first `image`, or change the SVG handed out.

use crate::fonts::FontSet;
use crate::raster::{canvas, draw, parse, Fit, Raster, RasterOptions, Rgba};
use crate::RasterError;
use resvg::tiny_skia::Pixmap;
use std::sync::{Arc, Mutex, PoisonError};

/// The backdrops kept at most (a slide's pixmap is a few megabytes).
const KEPT: usize = 4;

/// What a backdrop is drawn from and at.
#[derive(Debug, Clone, PartialEq)]
struct Key {
    root: String,
    image: String,
    fit: Fit,
    background: Option<Rgba>,
}

/// The pixmaps a document's first picture was drawn on, the last few kept (`Send + Sync`).
#[derive(Debug, Default)]
pub struct Backdrops {
    kept: Mutex<Vec<(Key, Arc<Pixmap>)>>,
}

/// Where in `svg` its root's first member is an `image` that names no resource: the root's
/// start tag's end, and the image's start and end.
fn first_image(svg: &str) -> Option<(usize, usize, usize)> {
    let root = svg.find("<svg")?;
    let root_end = root + svg.get(root..)?.find('>')? + 1;
    let mut at = root_end;
    if svg.get(at..)?.starts_with("<defs") {
        at += svg.get(at..)?.find("</defs>")? + "</defs>".len();
    }
    let rest = svg.get(at..)?;
    if !rest.starts_with("<image ") {
        return None;
    }
    let tag = &rest[..rest.find('>')? + 1];
    let end = if tag.ends_with("/>") {
        at + tag.len()
    } else if rest.get(tag.len()..)?.starts_with("</image>") {
        at + tag.len() + "</image>".len()
    } else {
        return None;
    };
    let image = svg.get(at..end)?;
    let names_resource = image.contains("url(#") || image.contains("href=\"#") || image.contains("href='#");
    (!names_resource).then_some((root_end, at, end))
}

impl Backdrops {
    /// `svg` drawn as [`crate::rasterise`] draws it, its first member's pixmap kept or taken
    /// from what is kept where that member is a picture.
    ///
    /// # Errors
    /// As [`crate::rasterise`].
    pub fn rasterise(&self, svg: &str, fonts: &FontSet, options: &RasterOptions) -> Result<Raster, RasterError> {
        let Some((root_end, start, end)) = first_image(svg) else {
            return crate::rasterise(svg, fonts, options);
        };
        let (root, image) = (&svg[..root_end], &svg[start..end]);
        let key = Key {
            root: root.to_owned(),
            image: image.to_owned(),
            fit: options.fit,
            background: options.background,
        };
        let backdrop = match self.held(&key) {
            Some(held) => held,
            None => {
                let alone = format!("{root}{image}</svg>");
                let tree = parse(&alone, fonts, options)?;
                let mut pixmap = canvas(&tree, options)?;
                draw(&tree, options, &mut pixmap);
                self.keep(key, pixmap)
            }
        };
        let rest = format!("{}{}", &svg[..start], &svg[end..]);
        let tree = parse(&rest, fonts, options)?;
        let size = options.fit.size(tree.size().to_int_size());
        if size.map(|s| (s.width(), s.height())) != Some((backdrop.width(), backdrop.height())) {
            return crate::rasterise(svg, fonts, options);
        }
        let mut pixmap = (*backdrop).clone();
        draw(&tree, options, &mut pixmap);
        Ok(Raster::of(pixmap))
    }

    fn held(&self, key: &Key) -> Option<Arc<Pixmap>> {
        let kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        kept.iter().find(|(k, _)| k == key).map(|(_, p)| Arc::clone(p))
    }

    fn keep(&self, key: Key, pixmap: Pixmap) -> Arc<Pixmap> {
        let pixmap = Arc::new(pixmap);
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        if kept.len() >= KEPT {
            kept.remove(0);
        }
        kept.push((key, Arc::clone(&pixmap)));
        pixmap
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 4 x 4 red PNG, made with tiny-skia.
    fn red_png() -> String {
        let mut pixmap = Pixmap::new(4, 4).unwrap_or_else(|| panic!("a pixmap"));
        pixmap.fill(resvg::tiny_skia::Color::from_rgba8(200, 30, 30, 255));
        let png = pixmap.encode_png().unwrap_or_else(|e| panic!("{e}"));
        crate::data_uri::encode_base64(&png)
    }

    /// A document drawn over its kept backdrop is the same pixels as drawn whole, the second
    /// time too; a first member that names a resource is not a backdrop.
    #[test]
    fn a_document_over_its_backdrop_is_drawn_whole() {
        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"30\" height=\"20\">\
             <defs><linearGradient id=\"g\"><stop offset=\"0\" stop-color=\"#00f\"/></linearGradient></defs>\
             <image href=\"data:image/png;base64,{}\" width=\"30\" height=\"20\" preserveAspectRatio=\"none\"/>\
             <rect x=\"5\" y=\"5\" width=\"10\" height=\"6\" fill=\"url(#g)\" opacity=\"0.5\"/></svg>",
            red_png()
        );
        assert!(first_image(&svg).is_some());
        let options = RasterOptions {
            fit: Fit::Width(45),
            ..RasterOptions::default()
        };
        let fonts = FontSet::empty();
        let whole = crate::rasterise(&svg, &fonts, &options).unwrap_or_else(|e| panic!("{e}"));
        let backdrops = Backdrops::default();
        for _ in 0..2 {
            let over = backdrops
                .rasterise(&svg, &fonts, &options)
                .unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(over.premultiplied(), whole.premultiplied());
        }
        assert_eq!(backdrops.kept.lock().map(|k| k.len()).unwrap_or(0), 1);
        let named = svg.replace("preserveAspectRatio=\"none\"/>", "clip-path=\"url(#c)\"/>");
        assert!(first_image(&named).is_none());
    }
}
