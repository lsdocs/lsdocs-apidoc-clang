//! What the macros stand for that a header uses.

use std::collections::{BTreeSet, HashMap};

use clang::token::TokenKind;
use clang::{Entity, EntityKind, TranslationUnit};

use crate::extract::in_header;
use crate::text::Piece;

/// The words of an attribute that are in no brackets.
const ATTRIBUTE: [&str; 3] = ["__attribute__", "__attribute", "__declspec"];

/// The macros of a header that matter to how its declarations are read.
#[derive(Debug, Default)]
pub(crate) struct Macros {
    /// The words of those without parameters that write `requires`.
    conditions: HashMap<String, Vec<String>>,
    /// Those that deprecate what they are written at, and whether they have
    /// parameters.
    deprecating: HashMap<String, bool>,
}

impl Macros {
    /// Those `tu`'s header uses.
    pub fn of(tu: &TranslationUnit) -> Self {
        let mut definitions = HashMap::new();
        let mut used = BTreeSet::new();
        for entity in tu.get_entity().get_children() {
            match (entity.get_kind(), entity.get_name()) {
                // The last one, if it is defined again.
                (EntityKind::MacroDefinition, Some(name)) => {
                    definitions.insert(name, entity);
                }
                (EntityKind::MacroExpansion, Some(name)) if in_header(&entity) => {
                    used.insert(name);
                }
                _ => {}
            }
        }
        let mut macros = Self::default();
        for name in used {
            let Some(definition) = definitions.get(&name) else {
                continue;
            };
            let has_parameters = definition.is_function_like_macro();
            let mut words = Vec::new();
            expand(&name, &definitions, &mut Vec::new(), &mut words);
            if is_deprecating(&words) {
                macros.deprecating.insert(name, has_parameters);
            } else if !has_parameters && words.iter().any(|w| w == "requires") {
                macros.conditions.insert(name, words);
            }
        }
        macros
    }

    /// What `word` stands for, if that writes `requires`, or else itself.
    pub fn condition<'w>(&'w self, word: &'w str) -> impl Iterator<Item = &'w str> {
        let words = self.conditions.get(word);
        let itself = words.is_none().then_some(word);
        words
            .into_iter()
            .flatten()
            .map(String::as_str)
            .chain(itself)
    }

    /// Whether `word` stands for something that starts with `requires`.
    pub fn is_condition(&self, word: &str) -> bool {
        self.condition(word).next() == Some("requires")
    }

    /// Whether the macro `name` deprecates what it is written at.
    pub fn deprecates(&self, name: &str) -> bool {
        self.deprecating.contains_key(name)
    }

    /// `pieces`, of a declaration, without what deprecates it: all but that
    /// of an attribute that says more.
    pub fn without_deprecated(&self, pieces: Vec<Piece>) -> Vec<Piece> {
        let mut out: Vec<Piece> = Vec::new();
        // Whether there was a space before what is left out.
        let mut space = false;
        let mut at = 0;
        while at < pieces.len() {
            let length = attribute(&pieces[at..]);
            let is_next_open = pieces.get(at + 1).is_some_and(|p| p.text == "(");
            let kept: Vec<usize> = if length > 0 {
                others(&pieces[at..at + length])
            } else if let Some(has_parameters) = self.deprecating.get(&pieces[at].text) {
                space |= pieces[at].space;
                at += 1;
                if *has_parameters && is_next_open {
                    at += group(&pieces[at..]);
                }
                continue;
            } else {
                vec![0]
            };
            space |= pieces[at].space;
            for i in kept {
                let piece = &pieces[at + i];
                out.push(Piece {
                    text: piece.text.clone(),
                    space: piece.space || space,
                    at: piece.at,
                });
                space = false;
            }
            at += length.max(1);
        }
        // A macro may declare all of it.
        if out.is_empty() { pieces } else { out }
    }
}

/// Adds to `out` the words the macro `name` stands for, those of the macros
/// in them expanded too; `around` are the ones being expanded.
fn expand(
    name: &str,
    definitions: &HashMap<String, Entity>,
    around: &mut Vec<String>,
    out: &mut Vec<String>,
) {
    /// No attribute or condition is that long.
    const LIMIT: usize = 200;
    let Some(definition) = definitions.get(name) else {
        return;
    };
    let tokens = definition.get_range().map(|r| r.tokenize());
    let tokens = tokens.unwrap_or_default();
    let words = tokens.iter().filter(|t| t.get_kind() != TokenKind::Comment);
    let mut words = words.map(|t| t.get_spelling()).skip(1);
    if definition.is_function_like_macro() {
        words.by_ref().find(|word| word == ")");
    }
    around.push(name.to_owned());
    for word in words {
        if out.len() >= LIMIT {
            break;
        }
        let is_macro = definitions
            .get(&word)
            .is_some_and(|d| !d.is_builtin_macro())
            && !around.contains(&word);
        match is_macro {
            true => expand(&word, definitions, around, out),
            false => out.push(word),
        }
    }
    around.pop();
}

/// Whether `words` are attributes, one of which deprecates.
fn is_deprecating(words: &[String]) -> bool {
    let mut depth = 0usize;
    let mut found = false;
    for word in words {
        match word.as_str() {
            "(" | "[" => depth += 1,
            ")" | "]" => depth = depth.saturating_sub(1),
            _ if depth == 0 && !ATTRIBUTE.contains(&word.as_str()) => return false,
            word => found |= deprecates(word),
        }
    }
    found
}

/// Whether `word` is the name of the attribute.
fn deprecates(word: &str) -> bool {
    matches!(word, "deprecated" | "__deprecated__")
}

/// How many of `pieces` are the brackets they start with, and what is in
/// them.
fn group(pieces: &[Piece]) -> usize {
    let mut depth = 0usize;
    for (i, piece) in pieces.iter().enumerate() {
        match piece.text.as_str() {
            "(" | "[" => depth += 1,
            ")" | "]" => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth == 0 {
            return if i == 0 { 0 } else { i + 1 };
        }
    }
    pieces.len()
}

/// How many of `pieces` are the attribute they start with: `[[a]]`,
/// `__attribute__((a))` or `__declspec(a)`.
fn attribute(pieces: &[Piece]) -> usize {
    let text = |i: usize| pieces.get(i).map(|p| p.text.as_str());
    match text(0) {
        Some("[") if text(1) == Some("[") => group(pieces),
        Some(word) if ATTRIBUTE.contains(&word) && text(1) == Some("(") => 1 + group(&pieces[1..]),
        _ => 0,
    }
}

/// Which of `pieces`, an attribute, are to be shown: those that do not
/// deprecate, or none if there is nothing else.
fn others(pieces: &[Piece]) -> Vec<usize> {
    let text = |i: usize| pieces.get(i).map(|p| p.text.as_str());
    let mut is_out = vec![false; pieces.len()];
    let mut depth = 0usize;
    let mut found = false;
    for i in 0..pieces.len() {
        match text(i) {
            Some("(" | "[") => depth += 1,
            Some(")" | "]") => depth = depth.saturating_sub(1),
            // Not an argument of another one.
            Some(word) if deprecates(word) && depth <= 2 && !is_out[i] => {
                let mut from = i;
                // `gnu::`, which older versions of libclang have in two.
                while from > 0 && matches!(text(from - 1), Some("::" | ":")) {
                    from -= 1;
                }
                if from < i {
                    from = from.saturating_sub(1);
                }
                let mut to = i + 1 + group(&pieces[i + 1..]);
                if text(to) == Some(",") {
                    to += 1;
                } else if from > 0 && text(from - 1) == Some(",") {
                    from -= 1;
                }
                is_out[from..to].fill(true);
                found = true;
            }
            _ => {}
        }
    }
    let is_sign = |i: usize| matches!(text(i), Some("(" | ")" | "[" | "]" | ","));
    let kept: Vec<usize> = (0..pieces.len()).filter(|i| !is_out[*i]).collect();
    let is_empty = kept
        .iter()
        .all(|&i| is_sign(i) || text(i).is_some_and(|t| ATTRIBUTE.contains(&t)));
    if found && is_empty { Vec::new() } else { kept }
}
