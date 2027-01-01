//! Owns: of a look, what another says too ([`LookWords::within`]).

use super::{LineWords, LookWords, Piece, Said, TextWords};

impl LookWords {
    /// This look without what `other` says nothing of, within a line and a text too.
    pub(crate) fn within(&self, other: &LookWords) -> LookWords {
        let mut out = self.clone();
        for piece in Piece::ALL {
            if other.said(piece).is_none() {
                out.take_out(piece);
            }
        }
        if let (Some(Said::Is(line)), Some(Said::Is(says))) = (&mut out.line, &other.line) {
            line.colour.take_if(|_| says.colour.is_none());
            line.width.take_if(|_| says.width.is_none());
            line.dash.take_if(|_| says.dash.is_none());
            out.line.take_if(|line| *line == Said::Is(LineWords::default()));
        }
        if let (Some(text), Some(says)) = (&mut out.text, &other.text) {
            text.colour.take_if(|_| says.colour.is_none());
            text.size.take_if(|_| says.size.is_none());
            text.bold.take_if(|_| says.bold.is_none());
            text.italic.take_if(|_| says.italic.is_none());
            out.text.take_if(|text| *text == TextWords::default());
        }
        out
    }
}
