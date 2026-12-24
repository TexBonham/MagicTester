//! Deploy-time gate: parse `card-data.json` through the same `CardDatabase::from_export`
//! path the WASM bundle uses at runtime, and exit non-zero if the schema rejects it.
//!
//! Catches the "this commit's engine cannot read this commit's card-data" class of bug
//! before the file ships to R2. Pairs with the content-addressed `card-data-<hash>.json`
//! pipeline in `scripts/gen-card-data.sh` — together they make WASM/card-data drift
//! across deployments structurally impossible.
//!
//! With `--require-alternate-names` it also refuses an export that does not know cards by
//! the names of their alternate-art printings. `gen-card-data.sh` asks for that; an export
//! made from AtomicCards.json alone, as some CI jobs make it, has no such names.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process;

use engine::database::CardDatabase;

const REQUIRE_ALTERNATE_NAMES: &str = "--require-alternate-names";

/// With fewer alternate names than this, they were not read from MTGJSON as they should be.
const FEWEST_ALTERNATE_NAMES: usize = 300;

/// Alternate names that a player reported, and the cards they are printed on.
const KNOWN_ALTERNATE_NAMES: [(&str, &str); 3] = [
    ("Bag End", "Horizon Canopy"),
    ("Cascade of Song", "Halo Fountain"),
    ("Miku, Song of the People", "Trostani, Selesnya's Voice"),
];

struct AlternateNameCheck {
    /// What the export holds, in words.
    found: String,
    problems: Vec<String>,
}

fn check_alternate_names(db: &CardDatabase) -> AlternateNameCheck {
    let mut working = BTreeSet::new();
    let mut unusable = BTreeSet::new();
    for (key, face) in db.face_iter() {
        for name in db.alternate_names_for_key(key) {
            let leads_to_its_card = db
                .get_face_by_name(name)
                .is_some_and(|found| found.scryfall_oracle_id == face.scryfall_oracle_id);
            let names = if leads_to_its_card {
                &mut working
            } else {
                &mut unusable
            };
            names.insert(name.as_str());
        }
    }

    let mut found = format!("{} alternate names lead to their card", working.len());
    if !unusable.is_empty() {
        let sample: Vec<&str> = unusable.iter().take(10).copied().collect();
        found.push_str(&format!(
            "; {} do not, because another card has the name too: {}",
            unusable.len(),
            sample.join("; ")
        ));
    }

    let mut problems = Vec::new();
    if working.len() < FEWEST_ALTERNATE_NAMES {
        problems.push(format!(
            "expected at least {FEWEST_ALTERNATE_NAMES} alternate names that lead to their card, found {}",
            working.len()
        ));
    }
    for (alternate, card) in KNOWN_ALTERNATE_NAMES {
        let canonical = db.canonical_name(alternate);
        if canonical.as_deref() != Some(card) {
            problems.push(format!(
                "\"{alternate}\" should lead to {card}, but leads to {}",
                canonical.as_deref().unwrap_or("no card")
            ));
        }
    }
    AlternateNameCheck { found, problems }
}

fn main() {
    let (flags, paths): (Vec<String>, Vec<String>) = std::env::args()
        .skip(1)
        .partition(|argument| argument == REQUIRE_ALTERNATE_NAMES);
    let [path] = paths.as_slice() else {
        eprintln!("Usage: card-data-validate <path-to-card-data.json> [{REQUIRE_ALTERNATE_NAMES}]");
        process::exit(2);
    };
    let path = PathBuf::from(path);

    match CardDatabase::from_export(&path) {
        Ok(db) => {
            let count = db.card_count();
            if count == 0 {
                eprintln!("FAIL: card database parsed but contained 0 cards");
                process::exit(1);
            }
            let integrity_errors = db.export_integrity_errors();
            if !integrity_errors.is_empty() {
                eprintln!("FAIL: card database parsed but failed export integrity checks");
                for error in integrity_errors.iter().take(20) {
                    eprintln!("      {error}");
                }
                if integrity_errors.len() > 20 {
                    eprintln!("      ... and {} more", integrity_errors.len() - 20);
                }
                process::exit(1);
            }
            let AlternateNameCheck { found, problems } = check_alternate_names(&db);
            if !flags.is_empty() && !problems.is_empty() {
                eprintln!("FAIL: the card data does not know cards by their alternate names");
                for problem in &problems {
                    eprintln!("      {problem}");
                }
                eprintln!("      Found: {found}.");
                eprintln!(
                    "      They come from the columns name, faceName, flavorName and faceFlavorName of data/mtgjson/cards.csv."
                );
                process::exit(1);
            }
            println!("OK: {} cards parsed from {}", count, path.display());
            println!("    {found}");
        }
        Err(e) => {
            eprintln!(
                "FAIL: {} could not be parsed by current engine schema",
                path.display()
            );
            eprintln!("      {e}");
            process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use engine::types::card::CardFace;
    use serde_json::{json, Map, Value};

    use super::*;

    /// An export of cards, each with the alternate names of its printings.
    fn export(cards: &[(&str, &[&str])]) -> CardDatabase {
        let records: Map<String, Value> = cards
            .iter()
            .map(|(name, alternate_names)| {
                let mut record = serde_json::to_value(CardFace {
                    name: name.to_string(),
                    scryfall_oracle_id: Some(format!("oracle id of {name}")),
                    ..Default::default()
                })
                .unwrap();
                record["alternate_names"] = json!(alternate_names);
                (name.to_lowercase(), record)
            })
            .collect();
        CardDatabase::from_json_str(&Value::Object(records).to_string()).unwrap()
    }

    #[test]
    fn enough_alternate_names_with_the_known_ones_pass() {
        let many: Vec<String> = (0..297)
            .map(|number| format!("Alternate {number}"))
            .collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        let check = check_alternate_names(&export(&[
            ("Horizon Canopy", &["Bag End", "Forest"]),
            ("Halo Fountain", &["Cascade of Song"]),
            ("Trostani, Selesnya's Voice", &["Miku, Song of the People"]),
            ("Forest", &many),
        ]));
        assert_eq!(check.problems, Vec::<String>::new());
        assert_eq!(
            check.found,
            "300 alternate names lead to their card; 1 do not, because another card has the name too: Forest"
        );
    }

    #[test]
    fn missing_and_misdirected_alternate_names_are_named() {
        let check = check_alternate_names(&export(&[
            ("Horizon Canopy", &["Bag End"]),
            ("Halo Fountain", &["Shared"]),
            (
                "Forest",
                &["Miku, Song of the People", "Shared", "Another Name"],
            ),
        ]));
        assert_eq!(
            check.problems,
            [
                "expected at least 300 alternate names that lead to their card, found 3",
                "\"Cascade of Song\" should lead to Halo Fountain, but leads to no card",
                "\"Miku, Song of the People\" should lead to Trostani, Selesnya's Voice, but leads to Forest",
            ]
        );
        assert_eq!(
            check.found,
            "3 alternate names lead to their card; 1 do not, because another card has the name too: Shared"
        );
    }
}
