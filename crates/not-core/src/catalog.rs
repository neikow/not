//! The exercise catalogue: wger's public exercise database (English and French names, muscles,
//! equipment), bundled at build time from `data/exercises.json` (see `scripts/fetch-exercises.sh`).
//!
//! The user's own exercise names stay as typed. A name is linked to a catalogue exercise
//! automatically when it matches one of its names or aliases (ignoring case and accents), or by
//! hand through `exercise_links` in the workspace doc (name key → catalogue id, `""` to unlink).
//! Names linked to the same exercise share history and the "last time" hint.

use std::collections::HashMap;
use std::sync::OnceLock;

use loro::{LoroValue, ValueOrContainer};
use serde::Deserialize;

use crate::Result;
use crate::store::Store;

static DATA: &str = include_str!("../data/exercises.json");

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct CatalogExercise {
    /// wger's exercise uuid.
    pub id: String,
    #[serde(rename = "en")]
    pub name_en: String,
    #[serde(rename = "fr")]
    pub name_fr: Option<String>,
    pub aliases: Vec<String>,
    /// Abs, Arms, Back, Calves, Cardio, Chest, Legs or Shoulders.
    pub category: String,
    pub muscles: Vec<String>,
    #[serde(rename = "secondary")]
    pub secondary_muscles: Vec<String>,
    pub equipment: Vec<String>,
    /// `CC-BY-SA 4`, `CC-BY-SA 3` or `CC0`.
    pub license: String,
    /// wger username of the author; may be empty.
    pub author: String,
}

impl CatalogExercise {
    /// Its name for someone reading `language` (`fr`, `en-GB`…): the French one in French if there
    /// is one, else the English one.
    fn local_name(&self, language: &str) -> &str {
        let french = language
            .split(['-', '_'])
            .next()
            .is_some_and(|l| l.eq_ignore_ascii_case("fr"));
        self.name_fr
            .as_deref()
            .filter(|_| french)
            .unwrap_or(&self.name_en)
    }

    /// The name to offer for what was `typed`: the one in `language`, unless only the other one
    /// matches (accents and case ignored). With nothing typed, the one in `language`.
    pub fn name(&self, typed: &str, language: &str) -> &str {
        let typed = normalize(typed);
        let local = self.local_name(language);
        let mut names = [local].into_iter().chain(self.other_name(local, language));
        names.find(|n| normalize(n).contains(&typed)).unwrap_or(local)
    }

    /// What else it's called, to show beside the name `shown`: the name in `language`, or the other
    /// language's when that is the one shown. None when there is no other name.
    pub fn other_name(&self, shown: &str, language: &str) -> Option<&str> {
        [self.local_name(language), &self.name_en]
            .into_iter()
            .chain(self.name_fr.as_deref())
            .find(|n| *n != shown)
    }
}

/// Working sets that trained a muscle (as a primary muscle) over some days.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MuscleSets {
    pub muscle: String,
    pub sets: u32,
}

struct Catalog {
    items: Vec<CatalogExercise>,
    by_id: HashMap<String, usize>,
    /// Every name and alias, normalized.
    by_name: HashMap<String, usize>,
    /// Normalized names and aliases per item, for search.
    names: Vec<Vec<String>>,
}

fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let items: Vec<CatalogExercise> =
            serde_json::from_str(DATA).expect("bundled exercises.json is valid");
        let names: Vec<Vec<String>> = items
            .iter()
            .map(|e| {
                std::iter::once(&e.name_en)
                    .chain(e.name_fr.as_ref())
                    .chain(&e.aliases)
                    .map(|n| normalize(n))
                    .collect()
            })
            .collect();
        let mut by_name = HashMap::new();
        for (i, list) in names.iter().enumerate() {
            for n in list {
                by_name.entry(n.clone()).or_insert(i);
            }
        }
        let by_id = items.iter().enumerate().map(|(i, e)| (e.id.clone(), i)).collect();
        Catalog {
            items,
            by_id,
            by_name,
            names,
        }
    })
}

/// Lowercase, without accents, punctuation as spaces, single spaces.
pub(crate) fn normalize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars().flat_map(char::to_lowercase) {
        match c {
            'à' | 'á' | 'â' | 'ä' | 'ã' | 'å' => out.push('a'),
            'é' | 'è' | 'ê' | 'ë' => out.push('e'),
            'î' | 'ï' | 'í' | 'ì' => out.push('i'),
            'ô' | 'ö' | 'ó' | 'ò' | 'õ' => out.push('o'),
            'ù' | 'û' | 'ü' | 'ú' => out.push('u'),
            'ç' => out.push('c'),
            'ñ' => out.push('n'),
            'œ' => out.push_str("oe"),
            'æ' => out.push_str("ae"),
            'ß' => out.push_str("ss"),
            c if c.is_alphanumeric() => out.push(c),
            _ => out.push(' '),
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// How well `query` matches `name` (both normalized); 0 for no match.
fn score(query: &str, words: &[&str], name: &str) -> u32 {
    if name == query {
        return 100;
    }
    if name.starts_with(query) {
        return 80;
    }
    let name_words: Vec<&str> = name.split(' ').collect();
    if words.iter().all(|w| name_words.iter().any(|n| n.starts_with(w))) {
        return 60;
    }
    if name.contains(query) {
        return 40;
    }
    0
}

/// Catalogue exercises matching `query` in English, French or an alias, best first.
pub fn search(query: &str, limit: usize) -> Vec<CatalogExercise> {
    let query = normalize(query);
    if query.is_empty() {
        return Vec::new();
    }
    let words: Vec<&str> = query.split(' ').collect();
    let cat = catalog();
    let mut hits: Vec<(u32, usize, usize)> = cat
        .names
        .iter()
        .enumerate()
        .filter_map(|(i, names)| {
            let best = names.iter().map(|n| score(&query, &words, n)).max().unwrap_or(0);
            (best > 0).then(|| (best, names[0].len(), i))
        })
        .collect();
    hits.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    hits.into_iter()
        .take(limit)
        .map(|(_, _, i)| cat.items[i].clone())
        .collect()
}

pub fn by_id(id: &str) -> Option<CatalogExercise> {
    let cat = catalog();
    cat.by_id.get(id).map(|&i| cat.items[i].clone())
}

/// The catalogue exercise a name matches exactly (any language or alias).
fn by_name(name: &str) -> Option<&'static CatalogExercise> {
    let cat = catalog();
    cat.by_name.get(&normalize(name)).map(|&i| &cat.items[i])
}

impl Store {
    /// Catalogue exercises matching `query`, best first.
    pub fn search_exercises(&self, query: &str, limit: usize) -> Vec<CatalogExercise> {
        search(query, limit)
    }

    /// What a name of the user's is linked to: by hand, else by matching a catalogue name.
    pub fn exercise_info(&self, name: &str) -> Option<CatalogExercise> {
        self.resolve(&crate::workouts::name_key(name))
            .and_then(|id| by_id(&id))
    }

    /// Links the user's name to a catalogue exercise (`None` unlinks, overriding a name match).
    pub fn link_exercise(&self, name: &str, catalog_id: Option<&str>) -> Result<()> {
        if let Some(id) = catalog_id
            && by_id(id).is_none()
        {
            return Err(crate::Error::NotFound(id.to_owned()));
        }
        let key = crate::workouts::name_key(name);
        self.transact(|| Ok(self.exercise_links.insert(&key, catalog_id.unwrap_or(""))?))
    }

    /// Catalogue id for a name key, if linked.
    pub(crate) fn resolve(&self, key: &str) -> Option<String> {
        match self.exercise_links.get(key) {
            Some(ValueOrContainer::Value(LoroValue::String(id))) if id.is_empty() => None,
            Some(ValueOrContainer::Value(LoroValue::String(id))) => Some(id.to_string()),
            _ => by_name(key).map(|e| e.id.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_catalogue_loads() {
        assert!(catalog().items.len() > 500);
        assert!(catalog().items.iter().all(|e| !e.name_en.is_empty()));
    }

    #[test]
    fn search_matches_french_without_accents() {
        let hits = search("developpe couche halteres", 5);
        assert!(
            hits.iter()
                .any(|e| e.name_fr.as_deref() == Some("Développé couché avec haltères")),
            "{hits:#?}"
        );
        assert_eq!(search("Bench Press", 1)[0].name_en, "Bench Press");
        assert!(search("", 5).is_empty());
    }

    #[test]
    fn names_follow_the_language() {
        let bench = search("developpe couche halteres", 5)
            .into_iter()
            .find(|e| e.name_fr.as_deref() == Some("Développé couché avec haltères"))
            .unwrap();
        let (en, fr) = (bench.name_en.as_str(), "Développé couché avec haltères");
        assert_eq!(bench.name("", "en-US"), en);
        assert_eq!(bench.name("", "de"), en);
        assert_eq!(bench.name("", "fr-FR"), fr);
        assert_eq!(bench.name("", "fr"), fr);
        // What was typed decides when it's only in the other language.
        assert_eq!(bench.name("developpe", "en"), fr);
        assert_eq!(bench.name("bench", "fr"), en);
        assert_eq!(bench.name("nothing like it", "en"), en);

        assert_eq!(bench.other_name(en, "en"), Some(fr));
        assert_eq!(bench.other_name(fr, "fr"), Some(en));
        // Beside the user's own name for it: the one they can read.
        assert_eq!(bench.other_name("Bench Haltères", "en"), Some(en));
        assert_eq!(bench.other_name("Bench Haltères", "fr"), Some(fr));

        let english_only = CatalogExercise {
            name_fr: None,
            ..bench.clone()
        };
        assert_eq!(english_only.name("", "fr"), en);
        assert_eq!(english_only.other_name(en, "fr"), None);
    }

    #[test]
    fn normalizes() {
        assert_eq!(
            normalize("  Curl Biceps Haltères (double) "),
            "curl biceps halteres double"
        );
        assert_eq!(normalize("Élévations latérales"), "elevations laterales");
    }
}
