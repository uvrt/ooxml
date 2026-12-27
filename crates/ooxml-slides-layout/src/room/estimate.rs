//! Owns: how much text a place would hold before any is written: the words it is filled with
//! ([`filler`]: the text there now, else a sentence in its language) and its body filled with them
//! ([`filled`]), to be laid out as any other.
//!
//! Must not: lay out (`crate::fit`), or find the place (the tool layer's).

use ooxml_drawingml::drawable::{Paragraph, RunProperties, TextBody, TextRun};

/// A plain sentence in each language the libraries name dates and numbers in, but those
/// written without spaces.
const SENTENCES: [(&str, &str); 14] = [
    ("cs", "Pracovní skupina představí výsledky na začátku příštího měsíce a připraví další kroky."),
    ("da", "Arbejdsgruppen fremlægger resultaterne i starten af næste måned og forbereder de næste skridt."),
    ("de", "Die Arbeitsgruppe stellt die Ergebnisse Anfang des nächsten Monats vor und bereitet die weiteren Schritte vor."),
    ("en", "The working group presents its results early next month and prepares the steps that follow."),
    ("es", "El grupo de trabajo presenta los resultados a principios del próximo mes y prepara los pasos siguientes."),
    ("fi", "Työryhmä esittelee tulokset ensi kuun alussa ja valmistelee seuraavat vaiheet."),
    ("fr", "Le groupe de travail présente ses résultats au début du mois prochain et prépare les étapes suivantes."),
    ("it", "Il gruppo di lavoro presenta i risultati all'inizio del prossimo mese e prepara i passi successivi."),
    ("nb", "Arbeidsgruppen legger fram resultatene i begynnelsen av neste måned og forbereder de neste trinnene."),
    ("nl", "De werkgroep presenteert de resultaten begin volgende maand en bereidt de volgende stappen voor."),
    ("pl", "Grupa robocza przedstawi wyniki na początku przyszłego miesiąca i przygotuje kolejne kroki."),
    ("pt", "O grupo de trabalho apresenta os resultados no início do próximo mês e prepara os passos seguintes."),
    ("sv", "Arbetsgruppen presenterar resultaten i början av nästa månad och förbereder de kommande stegen."),
    ("tr", "Çalışma grubu sonuçları gelecek ayın başında sunar ve sonraki adımları hazırlar."),
];
/// The fewest words of a text that say how its place's words run.
const WORDS: usize = 4;
/// The most characters laid out to fill a place.
const MOST: usize = 30_000;

/// What a place is filled with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filler {
    /// The text there now.
    Text,
    /// A sentence in this language (its primary subtag).
    Sample(&'static str),
}

fn runs(body: &TextBody) -> impl Iterator<Item = &TextRun> {
    body.paragraphs
        .iter()
        .flat_map(|p| &p.runs)
        .filter(|r| !r.text.trim().is_empty())
}

/// The words `bodies` (a shape's text, or a column's) are filled with: their own where they have
/// at least four, else a sentence in the language of the first that states one, `default`'s where
/// none does, and in English where there is none in it.
#[must_use]
pub fn filler(bodies: &[&TextBody], default: &str) -> (String, Filler) {
    let text: String = bodies
        .iter()
        .flat_map(|b| b.paragraphs.iter())
        .map(|p| p.runs.iter().map(|r| r.text.as_str()).collect::<String>() + " ")
        .collect();
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.len() >= WORDS {
        return (words.join(" "), Filler::Text);
    }
    let stated = |body: &&TextBody| {
        let ends = body.paragraphs.iter().filter_map(|p| p.end_properties.as_ref());
        runs(body)
            .map(|r| &r.properties)
            .chain(ends)
            .find_map(|p| p.lang.clone())
    };
    let tag = bodies.iter().find_map(stated).unwrap_or_else(|| default.to_owned());
    let language = tag.split('-').next().unwrap_or_default().to_ascii_lowercase();
    let language = if language == "no" { "nb" } else { &language };
    let of = |wanted: &str| SENTENCES.iter().find(|(l, _)| *l == wanted);
    let (language, sentence) = of(language).or_else(|| of("en")).copied().unwrap_or_default();
    (sentence.to_owned(), Filler::Sample(language))
}

/// `body`, `width` x `height` EMU of text area, filled with `words` over and over in one
/// paragraph, as its first text is formatted, `size` points where stated: more of them than fit.
#[must_use]
pub fn filled(body: &TextBody, words: &str, size: Option<f64>, (width, height): (f64, f64)) -> TextBody {
    let first = body
        .paragraphs
        .iter()
        .find(|p| p.runs.iter().any(|r| !r.text.trim().is_empty()));
    let paragraph = first.or(body.paragraphs.first()).cloned().unwrap_or_default();
    let mut properties: RunProperties = runs(body)
        .next()
        .map(|r| r.properties.clone())
        .or_else(|| paragraph.end_properties.clone())
        .unwrap_or_default();
    if size.is_some() {
        properties.font_size = size;
    }
    let points = properties.font_size.unwrap_or(18.0).max(1.0) * 12_700.0;
    // no letters are a fifth of their size wide on average; ten lines at least, to tell a line's
    let lines = (height / points).max(10.0);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "capped below")]
    let count = ((width / (0.2 * points)).max(1.0) * lines).min(MOST as f64) as usize;
    let text: String = words.chars().chain([' ']).cycle().take(count).collect();
    TextBody {
        paragraphs: vec![Paragraph {
            runs: vec![TextRun {
                text: text.trim_end().to_owned(),
                properties,
            }],
            ..paragraph
        }],
        properties: body.properties.clone(),
    }
}
