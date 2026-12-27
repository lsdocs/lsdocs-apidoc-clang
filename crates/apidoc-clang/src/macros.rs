//! What the macros stand for that a header uses, and what deprecates.

use std::collections::{BTreeSet, HashMap};

use clang::token::TokenKind;
use clang::{Entity, EntityKind, TranslationUnit};

use crate::extract::in_header;
use crate::obj_c::words;
use crate::text::{Piece, comment_before};

/// The words of an attribute that are in no brackets.
const ATTRIBUTE: [&str; 3] = ["__attribute__", "__attribute", "__declspec"];

/// How many words are read to know what one use of a macro stands for, and
/// how deep they may be in others: no attribute or condition is that long.
const LIMIT: usize = 5000;
const DEPTH: usize = 64;

/// A macro, as it is defined.
#[derive(Debug)]
struct Definition {
    /// Its parameters, if it has a list of them; `...` is `__VA_ARGS__`.
    parameters: Option<Vec<String>>,
    body: Vec<String>,
}

impl Definition {
    fn read(entity: &Entity) -> Self {
        let tokens = entity.get_range().map(|r| r.tokenize());
        let tokens = tokens.unwrap_or_default();
        let words = tokens.iter().filter(|t| t.get_kind() != TokenKind::Comment);
        let mut words = words.map(|t| t.get_spelling()).skip(1);
        let parameters = entity.is_function_like_macro().then(|| {
            let of_list = words.by_ref().skip(1).take_while(|word| word != ")");
            let names = of_list.filter(|word| word != ",");
            names
                .map(|name| match name.as_str() {
                    "..." => "__VA_ARGS__".to_owned(),
                    _ => name,
                })
                .collect()
        });
        Self {
            parameters,
            body: words.collect(),
        }
    }

    /// Its body with `arguments` for its parameters.
    fn with(&self, arguments: &[&[String]]) -> Vec<String> {
        let parameters = self.parameters.as_deref().unwrap_or_default();
        let argument = |name: &str| -> Option<Vec<String>> {
            let at = parameters.iter().position(|p| p == name)?;
            if name != "__VA_ARGS__" {
                return Some(arguments.get(at).map_or_else(Vec::new, |a| a.to_vec()));
            }
            let rest = arguments.get(at..).unwrap_or_default();
            Some(rest.join(&",".to_owned()))
        };
        let mut out: Vec<String> = Vec::new();
        let mut words = self.body.iter().peekable();
        let mut is_glued = false;
        while let Some(word) = words.next() {
            if word == "##" {
                is_glued = true;
                continue;
            }
            let mut own = match argument(word) {
                Some(argument) => argument,
                None if word == "#" && self.parameters.is_some() => {
                    let name = words.next().and_then(|name| argument(name));
                    vec![quoted(&name.unwrap_or_default())]
                }
                None => vec![word.clone()],
            };
            if std::mem::take(&mut is_glued)
                && !own.is_empty()
                && let Some(last) = out.last_mut()
            {
                last.push_str(&own.remove(0));
            }
            out.append(&mut own);
        }
        out
    }
}

/// `words` in a string literal, as `#` makes one of an argument.
fn quoted(words: &[String]) -> String {
    let text = words.join(" ").replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{text}\"")
}

/// What the string literal `word` holds, if it is one.
fn unquoted(word: &str) -> Option<String> {
    let (prefix, rest) = word.split_once('"')?;
    if !prefix.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    let inside = rest.strip_suffix('"')?;
    if prefix.ends_with('R') {
        let (mark, inside) = inside.split_once('(')?;
        let inside = inside.strip_suffix(mark)?.strip_suffix(')')?;
        return Some(inside.to_owned());
    }
    let mut out = String::new();
    let mut chars = inside.chars();
    while let Some(c) = chars.next() {
        match (c, chars.clone().next()) {
            ('\\', Some(escaped @ ('"' | '\'' | '\\' | '?'))) => out.push(escaped),
            ('\\', Some('n')) => out.push('\n'),
            ('\\', Some('t')) => out.push(' '),
            _ => {
                out.push(c);
                continue;
            }
        }
        chars.next();
    }
    Some(out)
}

/// What an attribute says of whether it deprecates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Says {
    /// It does, and why: empty if it does not say.
    Deprecated(String),
    /// It will (`API_TO_BE_DEPRECATED`).
    NotYet,
    /// Nothing.
    Nothing,
}

/// The macros a header uses, and those they use.
#[derive(Debug, Default)]
pub(crate) struct Macros {
    definitions: HashMap<String, Definition>,
    /// The words of those without parameters that write `requires`.
    conditions: HashMap<String, Vec<String>>,
    /// Those that are an attribute that deprecates.
    deprecating: BTreeSet<String>,
    /// Where the header uses one.
    uses: Vec<usize>,
}

impl Macros {
    /// Those of `tu`'s header.
    pub fn of(tu: &TranslationUnit) -> Self {
        let mut defined = HashMap::new();
        let mut used = BTreeSet::new();
        let mut uses = Vec::new();
        for entity in tu.get_entity().get_children() {
            match (entity.get_kind(), entity.get_name()) {
                // The last one, if it is defined again.
                (EntityKind::MacroDefinition, Some(name)) if !entity.is_builtin_macro() => {
                    defined.insert(name, entity);
                }
                (EntityKind::MacroExpansion, Some(name)) if in_header(&entity) => {
                    used.insert(name);
                    let at = entity.get_location().map(|l| l.get_expansion_location());
                    uses.extend(at.map(|at| at.offset as usize));
                }
                _ => {}
            }
        }
        let mut macros = Self {
            uses,
            ..Self::default()
        };
        let mut next: Vec<String> = used.iter().cloned().collect();
        while let Some(name) = next.pop() {
            if let Some(entity) = defined.remove(&name) {
                let definition = Definition::read(&entity);
                next.extend(definition.body.iter().cloned());
                macros.definitions.insert(name, definition);
            }
        }
        for name in used {
            let Some(definition) = macros.definitions.get(&name) else {
                continue;
            };
            // Any argument will do.
            let mut words = vec![name.clone()];
            let has_parameters = definition.parameters.is_some();
            if let Some(parameters) = &definition.parameters {
                words.push("(".to_owned());
                words.extend(vec![["_".to_owned()]; parameters.len()].join(&",".to_owned()));
                words.push(")".to_owned());
            }
            let words = macros.expanded(&words);
            if is_attribute(&words) && deprecated(&words).is_some() {
                macros.deprecating.insert(name);
            } else if !has_parameters && words.iter().any(|w| w == "requires") {
                macros.conditions.insert(name, words);
            }
        }
        macros
    }

    /// The uses of macros in the header `source` with a doc comment above, and
    /// where that is.
    pub fn commented(&self, source: &str) -> HashMap<usize, (usize, usize)> {
        let uses = self.uses.iter();
        uses.filter_map(|&at| Some((at, comment_before(source, at)?)))
            .collect()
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

    /// `words` with what the macros in them stand for.
    fn expanded(&self, words: &[String]) -> Vec<String> {
        let mut out = Vec::new();
        self.expand(words, &mut Vec::new(), &mut LIMIT.clone(), &mut out);
        out
    }

    /// Adds [`Macros::expanded`] of `words` to `out`, `left` being how many
    /// more may be read; `around` are the macros they are of.
    fn expand(
        &self,
        words: &[String],
        around: &mut Vec<String>,
        left: &mut usize,
        out: &mut Vec<String>,
    ) {
        let mut at = 0;
        while let Some(word) = words.get(at) {
            if *left == 0 {
                return;
            }
            *left -= 1;
            at += 1;
            let definition = self.definitions.get(word);
            let definition = definition.filter(|_| !around.contains(word) && around.len() < DEPTH);
            let is_used =
                |d: &&Definition| d.parameters.is_none() || words.get(at).is_some_and(|w| w == "(");
            let Some(definition) = definition.filter(is_used) else {
                out.push(word.clone());
                continue;
            };
            let mut arguments = Vec::new();
            if definition.parameters.is_some() {
                let length = group(&words[at..]);
                let inside = &words[at + 1..(at + length).saturating_sub(1).max(at + 1)];
                arguments = split(inside);
                at += length;
            }
            let body = definition.with(&arguments);
            around.push(word.clone());
            self.expand(&body, around, left, out);
            around.pop();
        }
    }

    /// What the attribute says that `text` starts with, or the macro that
    /// is one.
    pub fn says(&self, text: &str) -> Says {
        let mut read = words(text).map(|w| w.text);
        // `gnu::deprecated`, or `gnu: deprecated` after `using`.
        let mut name = read.next().unwrap_or_default();
        let rest = read.clone().take(3).collect::<Vec<_>>();
        if let [":", ":", own] = rest.as_slice() {
            name = own;
            read.nth(2);
        } else if let [":", ..] = rest.as_slice() {
            // It starts at the first one of those after it.
            let mut from = read.clone();
            let mut depth = 0usize;
            while let Some(word) = from.next() {
                match word {
                    "(" => depth += 1,
                    ")" => depth = depth.saturating_sub(1),
                    "]" | ";" if depth == 0 => break,
                    word if depth == 0 && is_deprecated(word) => {
                        name = word;
                        read = from;
                        break;
                    }
                    _ => {}
                }
            }
        }
        let mut arguments: Vec<String> = Vec::new();
        let mut depth = 0usize;
        for word in read.take_while(|w| !matches!(*w, ";" | "{" | "}")) {
            match word {
                "(" => depth += 1,
                ")" => depth = depth.saturating_sub(1),
                _ if depth == 0 => break,
                _ => {}
            }
            arguments.push(word.to_owned());
            if depth == 0 {
                break;
            }
        }
        if is_deprecated(name) {
            return Says::Deprecated(self.reason(&arguments));
        }
        if arguments.iter().any(|w| w == "API_TO_BE_DEPRECATED") {
            return Says::NotYet;
        }
        let used = [&[name.to_owned()], arguments.as_slice()].concat();
        let expanded = self.expanded(&used);
        let found = deprecated(&expanded);
        let reason = found.map(|at| reason(&expanded[at + 1..]));
        // Those of Apple's headers, which leave out why or write it so.
        if name.to_lowercase().contains("deprecated") {
            let given = arguments.iter().skip_while(|w| !w.starts_with('"'));
            let given: String = given.map_while(|w| unquoted(w)).collect();
            if name.ends_with("REPLACEMENT") && !given.is_empty() {
                return Says::Deprecated(format!("Use `{given}`."));
            }
            return Says::Deprecated(reason.filter(|r| !r.is_empty()).unwrap_or(given));
        }
        reason.map_or(Says::Nothing, Says::Deprecated)
    }

    /// The reason in `arguments`, those of the attribute, brackets included.
    fn reason(&self, arguments: &[String]) -> String {
        reason(&self.expanded(arguments))
    }

    /// What the attributes of the declaration say that `text` starts with,
    /// before its body: of what clang gives no attributes.
    pub fn all_say(&self, text: &str) -> Vec<Says> {
        let mut out = Vec::new();
        let mut depth = 0usize;
        // The brackets of the attribute that is read.
        let mut within = None;
        let mut before = "";
        for word in words(text) {
            let rest = &text[word.at..];
            match word.text {
                "(" | "[" => {
                    if depth == 0 && (word.text == "[" || ATTRIBUTE.contains(&before)) {
                        within = Some(word.text);
                    }
                    depth += 1;
                }
                ")" | "]" => {
                    depth = depth.saturating_sub(1);
                    within = within.filter(|_| depth > 0);
                }
                "{" | ";" if depth == 0 => break,
                name if within.is_some() && depth <= 2 && is_deprecated(name) => {
                    out.push(self.says(rest));
                }
                name if depth == 0 && self.deprecating.contains(name) => {
                    out.push(self.says(rest));
                }
                _ => {}
            }
            before = word.text;
        }
        out
    }

    /// `pieces`, of a declaration, without what deprecates it: all but that
    /// of an attribute that says more.
    pub fn without_deprecated(&self, pieces: Vec<Piece>) -> Vec<Piece> {
        let mut out: Vec<Piece> = Vec::new();
        // Whether there was a space before what is left out.
        let mut space = false;
        let mut at = 0;
        while at < pieces.len() {
            // Those in brackets are of a parameter.
            let length = attribute(&pieces[at..]);
            if length == 0 && self.deprecating.contains(&pieces[at].text) {
                space |= pieces[at].space;
                let definition = self.definitions.get(&pieces[at].text);
                at += 1;
                if definition.is_some_and(|d| d.parameters.is_some()) {
                    at += group(&pieces[at..]);
                }
                continue;
            }
            let (kept, length): (Vec<usize>, usize) = match length {
                0 => {
                    let length = group(&pieces[at..]).max(1);
                    ((0..length).collect(), length)
                }
                _ => (others(&pieces[at..at + length]), length),
            };
            space |= pieces[at].space;
            for (n, &i) in kept.iter().enumerate() {
                let piece = &pieces[at + i];
                let is_first = out.last().is_some_and(|p| matches!(&*p.text, "(" | "["));
                // What was between them is left out.
                let is_after = n > 0 && kept[n - 1] + 1 < i;
                out.push(Piece {
                    text: piece.text.clone(),
                    space: match n {
                        0 => std::mem::take(&mut space),
                        _ => piece.space && !(is_first && is_after),
                    },
                    at: piece.at,
                });
            }
            at += length;
        }
        // A macro may declare all of it.
        if out.is_empty() { pieces } else { out }
    }
}

/// The text of a word or a [`Piece`].
trait Spelled {
    fn text(&self) -> &str;
}

impl Spelled for String {
    fn text(&self) -> &str {
        self
    }
}

impl Spelled for Piece {
    fn text(&self) -> &str {
        &self.text
    }
}

/// Whether `word` is the name of the attribute.
fn is_deprecated(word: &str) -> bool {
    matches!(word, "deprecated" | "__deprecated__")
}

/// Where the name of the attribute that deprecates is in `words`, if there
/// is one: not an argument of another one.
fn deprecated<S: Spelled>(words: &[S]) -> Option<usize> {
    let mut depth = 0usize;
    let mut limit = 0;
    let mut before = "";
    for (i, word) in words.iter().enumerate() {
        match word.text() {
            "(" | "[" => {
                if depth == 0 {
                    limit = match before {
                        "__declspec" => 1,
                        _ if word.text() == "[" || ATTRIBUTE.contains(&before) => 2,
                        _ => 0,
                    };
                }
                depth += 1;
            }
            ")" | "]" => depth = depth.saturating_sub(1),
            word if depth > 0 && depth == limit && is_deprecated(word) => return Some(i),
            _ => {}
        }
        before = word.text();
    }
    None
}

/// Whether `words` are attributes, and nothing else.
fn is_attribute(words: &[String]) -> bool {
    let mut depth = 0usize;
    for word in words {
        match word.as_str() {
            "(" | "[" => depth += 1,
            ")" | "]" => depth = depth.saturating_sub(1),
            word if depth == 0 && !ATTRIBUTE.contains(&word) => return false,
            _ => {}
        }
    }
    true
}

/// The reason in the brackets `words` start with, if they do: the strings of
/// the first argument.
fn reason(words: &[String]) -> String {
    let length = group(words);
    let inside = words.get(1..length.saturating_sub(1)).unwrap_or_default();
    let first = split(inside).first().copied().unwrap_or_default();
    first.iter().filter_map(|w| unquoted(w)).collect()
}

/// `words` at the commas that are in no brackets.
fn split(words: &[String]) -> Vec<&[String]> {
    let mut depth = 0usize;
    words
        .split(|word| {
            match word.as_str() {
                "(" | "[" | "{" => depth += 1,
                ")" | "]" | "}" => depth = depth.saturating_sub(1),
                _ => {}
            }
            depth == 0 && word == ","
        })
        .collect()
}

/// How many of `words` are the brackets they start with, and what is in
/// them.
fn group<S: Spelled>(words: &[S]) -> usize {
    let mut depth = 0usize;
    for (i, word) in words.iter().enumerate() {
        match word.text() {
            "(" | "[" => depth += 1,
            ")" | "]" => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth == 0 {
            return if i == 0 { 0 } else { i + 1 };
        }
    }
    words.len()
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
    let mut kept: Vec<usize> = (0..pieces.len()).collect();
    let mut is_changed = false;
    loop {
        let words: Vec<String> = kept.iter().map(|&i| pieces[i].text.clone()).collect();
        let text = |i: usize| words.get(i).map(String::as_str);
        let Some(at) = deprecated(&words) else {
            let is_left = |i: usize| {
                !matches!(text(i), Some("(" | ")" | "[" | "]" | "," | ":" | "using"))
                    && !text(i).is_some_and(|t| ATTRIBUTE.contains(&t))
                    // `using gnu:`.
                    && text(i.wrapping_sub(1)) != Some("using")
            };
            let is_empty = is_changed && !(0..words.len()).any(is_left);
            return if is_empty { Vec::new() } else { kept };
        };
        is_changed = true;
        let mut from = at;
        // `gnu::`, not the `gnu:` of `using`.
        if text(at.wrapping_sub(1)) == Some("::") {
            from = at.saturating_sub(2);
        } else if text(at.wrapping_sub(1)) == Some(":") && text(at.wrapping_sub(2)) == Some(":") {
            from = at.saturating_sub(3);
        }
        let mut to = at + 1 + group(&words[at + 1..]);
        if text(to) == Some(",") {
            to += 1;
        } else if text(from.wrapping_sub(1)) == Some(",") {
            from -= 1;
        }
        kept.drain(from..to);
    }
}
