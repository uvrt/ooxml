//! SmartArt presentation trees made by the layout interpreter against the ones PowerPoint
//! saved (R3c-4b's case C1), over any folder of decks (a corpus kept outside the
//! repository): `diagram-trees DECKS`. Prints each diagram, equal or its first difference, and
//! the totals; fails where any differs.

use ooxml_oracle::slides_diagrams::compare_tree;
use std::path::Path;
use std::process::ExitCode;

pub fn main(args: Vec<String>) -> ExitCode {
    let Some(decks) = args.first() else {
        eprintln!("usage: diagram-trees DECKS");
        return ExitCode::from(2);
    };
    let (mut diagrams, mut equal, mut nodes) = (0, 0, 0);
    for (path, compared) in compare_tree(Path::new(decks)) {
        for c in compared {
            diagrams += 1;
            nodes += c.nodes;
            let verdict = c.difference.as_deref().unwrap_or("equal");
            equal += usize::from(c.difference.is_none());
            println!(
                "{} {} {} ({} nodes): {verdict}",
                path.display(),
                c.data,
                c.layout,
                c.nodes
            );
        }
    }
    println!("{diagrams} diagrams, {equal} equal, {nodes} saved presentation nodes");
    if equal == diagrams {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
