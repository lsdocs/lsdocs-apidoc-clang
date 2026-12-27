//! Objective-C's declarations and names, read from their text: what
//! follows a declaration (`NS_SWIFT_NAME(...)`) is told from it by the
//! grammar, and types are as written, whether clang knows them or not.

use std::borrow::Cow;
use std::collections::HashSet;

use clang::Entity;
use lsdocs_apidoc::{ItemKind, Param, ParamKind, Signature, Visibility};

use crate::macros::Macros;
use crate::text::{self, MAX_LINE, Piece};

/// A word of a declaration: a name, a number, or a punctuation mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Word<'a> {
    text: &'a str,
    /// Where it is in the text.
    at: usize,
    /// Whether whitespace or a comment is before it.
    space: bool,
}

impl Word<'_> {
    fn end(&self) -> usize {
        self.at + self.text.len()
    }

    /// Whether it is a name.
    fn is_name(&self) -> bool {
        self.text
            .starts_with(|c: char| c.is_alphabetic() || matches!(c, '_' | '$'))
    }
}

/// The words of a text, comments left out.
#[derive(Debug, Clone)]
struct Words<'a> {
    text: &'a str,
    at: usize,
}

impl<'a> Iterator for Words<'a> {
    type Item = Word<'a>;

    fn next(&mut self) -> Option<Word<'a>> {
        let from = self.at;
        loop {
            let rest = &self.text[self.at..];
            let blank = rest.len() - rest.trim_start().len();
            let comment = [("//", "\n"), ("/*", "*/")]
                .iter()
                .find_map(|(open, close)| {
                    let inside = rest.strip_prefix(open)?;
                    Some(
                        inside
                            .find(close)
                            .map_or(rest.len(), |at| at + 2 + close.len()),
                    )
                });
            match comment.unwrap_or(blank) {
                0 => break,
                length => self.at += length,
            }
        }
        let rest = &self.text[self.at..];
        let first = rest.chars().next()?;
        let of_name = |c: char| c.is_alphanumeric() || matches!(c, '_' | '$');
        let length = if of_name(first) {
            // `1'000`.
            let of_number = |c| c == '\'' && first.is_ascii_digit();
            let end = rest.find(|c| !of_name(c) && !of_number(c));
            end.unwrap_or(rest.len())
        } else if rest.starts_with("...") {
            3
        } else if rest.starts_with("->") {
            2
        } else if matches!(first, '"' | '\'') {
            let mut escaped = false;
            let end = rest.char_indices().skip(1).find(|&(_, c)| {
                let ends = c == first && !escaped;
                escaped = c == '\\' && !escaped;
                ends
            });
            end.map_or(rest.len(), |(at, _)| at + 1)
        } else {
            first.len_utf8()
        };
        let word = Word {
            text: &rest[..length],
            at: self.at,
            space: self.at > from,
        };
        self.at += length;
        Some(word)
    }
}

/// A declaration, without what is not its own: macros, attributes, a body.
#[derive(Debug)]
struct Declared<'a> {
    /// The name; of a method, its selector.
    name: String,
    params: Vec<Param>,
    words: Vec<Word<'a>>,
    /// The parts of a method's selector: where each starts, and its colon.
    parts: Vec<(usize, usize)>,
}

/// Reads the words of a declaration, those taken being its own.
struct Reader<'a> {
    words: Words<'a>,
    taken: Vec<Word<'a>>,
}

impl<'a> Reader<'a> {
    /// The word `ahead` of the next one.
    fn peek(&self, ahead: usize) -> Option<Word<'a>> {
        self.words.clone().nth(ahead)
    }

    /// Whether the next word is `text`.
    fn is_next(&self, text: &str) -> bool {
        self.peek(0).is_some_and(|w| w.text == text)
    }

    fn take(&mut self) -> Option<Word<'a>> {
        let word = self.words.next()?;
        self.taken.push(word);
        Some(word)
    }

    /// Takes the next word if it is a name.
    fn take_name(&mut self) -> Option<Word<'a>> {
        self.peek(0).filter(Word::is_name)?;
        self.take()
    }

    /// Takes what is in brackets, if `open` is next, and gives what they
    /// hold.
    fn take_group(&mut self, open: &str) -> Option<String> {
        self.is_next(open).then_some(())?;
        let from = self.taken.len();
        let mut depth = 0usize;
        while let Some(word) = self.take() {
            match word.text {
                "(" | "[" | "{" | "<" => depth += 1,
                ")" | "]" | "}" | ">" => depth = depth.saturating_sub(1),
                _ => {}
            }
            if depth == 0 {
                break;
            }
        }
        let inside = &self.taken[from + 1..];
        Some(joined(&inside[..inside.len().saturating_sub(1)]))
    }
}

/// The text of `words`, spaced in one way.
fn joined(words: &[Word]) -> String {
    let mut out = String::new();
    for word in words {
        if word.space && !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word.text);
    }
    out
}

/// The declaration `text` starts with. A property's name is at `name`, if
/// that is known.
fn read(text: &str, name: Option<usize>) -> Option<Declared<'_>> {
    let mut reader = Reader {
        words: Words { text, at: 0 },
        taken: Vec::new(),
    };
    match reader.take()?.text {
        "-" => method(reader),
        "+" => method(reader),
        "@" => match reader.take().filter(|w| !w.space)?.text {
            "interface" => {
                let mut name = reader.take_name()?.text.to_owned();
                reader.take_group("<");
                if let Some(category) = reader.take_group("(") {
                    name = format!("{name}({})", category.trim());
                    reader.take_group("<");
                } else if reader.is_next(":") {
                    reader.take();
                    reader.take_name();
                    // Its arguments, and the protocols.
                    while reader.take_group("<").is_some() {}
                }
                Some(reader.declared(name))
            }
            "protocol" => {
                let name = reader.take_name()?.text.to_owned();
                reader.take_group("<");
                Some(reader.declared(name))
            }
            "property" => property(reader, name),
            _ => None,
        },
        _ => None,
    }
}

impl<'a> Reader<'a> {
    fn declared(self, name: String) -> Declared<'a> {
        Declared {
            name,
            params: Vec::new(),
            words: self.taken,
            parts: Vec::new(),
        }
    }
}

/// The method whose sign `reader` has taken.
fn method(mut reader: Reader<'_>) -> Option<Declared<'_>> {
    reader.take_group("(");
    let mut name = String::new();
    let mut params = Vec::new();
    let mut parts = Vec::new();
    loop {
        // `:` alone is a part too, and a name one if a `:` follows, or it
        // is all there is.
        let colon = |ahead| reader.peek(ahead).is_some_and(|w| w.text == ":");
        let named = reader.peek(0).is_some_and(|w| w.is_name());
        if !(colon(0) || named && (colon(1) || name.is_empty())) {
            break;
        }
        let part = reader.take_name();
        name.push_str(part.map_or("", |w| w.text));
        if !reader.is_next(":") {
            break;
        }
        let colon = reader.take()?;
        name.push(':');
        parts.push((part.unwrap_or(colon).at, colon.at));
        let ty = reader.take_group("(");
        // `(int)__unused n`, `(int)__attribute__((unused)) n`.
        while reader.peek(0).is_some_and(|w| w.text.starts_with("__")) {
            let after = reader.peek(1);
            if !after.is_some_and(|w| w.is_name() || w.text == "(") {
                break;
            }
            reader.take();
            reader.take_group("(");
        }
        params.push(Param {
            name: reader.take_name().map_or("", |w| w.text).to_owned(),
            ty: Some(ty.unwrap_or_else(|| "id".to_owned())),
            default: None,
            kind: ParamKind::Normal,
        });
    }
    if name.is_empty() {
        return None;
    }
    if reader.is_next(",") && reader.peek(1).is_some_and(|w| w.text == "...") {
        reader.take();
        reader.take();
        params.push(Param {
            name: String::new(),
            ty: Some("...".to_owned()),
            default: None,
            kind: ParamKind::Variadic,
        });
    }
    Some(Declared {
        params,
        parts,
        ..reader.declared(name)
    })
}

/// The property whose keyword `reader` has taken, with its name at `name`.
fn property(mut reader: Reader<'_>, name: Option<usize>) -> Option<Declared<'_>> {
    reader.take_group("(");
    let start = reader.taken.len();
    // How deep each word is in brackets.
    let mut depths = Vec::new();
    let mut depth = 0usize;
    while !(depth == 0 && reader.is_next(";")) {
        let Some(word) = reader.take() else {
            break;
        };
        match word.text {
            "(" | "[" | "{" | "<" => {
                depths.push(depth);
                depth += 1;
            }
            ")" | "]" | "}" | ">" => {
                depth = depth.saturating_sub(1);
                depths.push(depth);
            }
            _ => depths.push(depth),
        }
    }
    let words = reader.taken.split_off(start);
    let at = match name {
        Some(name) => words.iter().position(|w| w.at == name)?,
        None => property_name(&words, &depths)?,
    };
    let name = words[at].text.to_owned();
    // `int *first, second`: the others are left out.
    let commas = |to: usize| (0..to).filter(|&i| depths[i] == 0 && words[i].text == ",");
    match (commas(at).next(), commas(at).next_back()) {
        (Some(first), Some(last)) => {
            // `*a`, `(^b)(int)`.
            let starts = |i: &usize| depths[*i] == 0 && matches!(words[*i].text, "*" | "(");
            let end = (0..first).find(starts).unwrap_or(first.saturating_sub(1));
            reader.taken.extend(&words[..end]);
            reader.taken.extend(&words[last + 1..=at]);
        }
        _ => reader.taken.extend(&words[..=at]),
    }
    // What closes the brackets it is in, and what it is given then: the
    // parameters of a block, the size of an array.
    let mut end = at + 1;
    while end < words.len()
        && (depths[end] > 0
            || words[end].text == ")"
            || words[end].text == "["
            || depths[at] > 0 && words[end].text == "(" && words[end - 1].text == ")"
            || words[end].text == "]")
    {
        end += 1;
    }
    reader.taken.extend(&words[at + 1..end]);
    Some(reader.declared(name))
}

/// Which of `words` is the name they declare, if clang does not say: the
/// last that is no macro, or the one of a block.
fn property_name(words: &[Word], depths: &[usize]) -> Option<usize> {
    let of_block = words
        .windows(3)
        .position(|w| w[0].text == "(" && matches!(w[1].text, "^" | "*") && w[2].is_name());
    if let Some(at) = of_block {
        return Some(at + 2);
    }
    let names = || (0..words.len()).filter(|&i| depths[i] == 0 && words[i].is_name());
    names()
        .rfind(|&i| !is_macro(words[i].text))
        .or_else(|| names().next_back())
}

/// The signature of `entity`, whose declaration starts at `start` of
/// `source`: as written, `@optional` above it if it is.
pub(crate) fn signature(entity: &Entity, source: &str, start: usize) -> Option<Signature> {
    let name = entity.get_location()?.get_expansion_location().offset as usize;
    let text = source.get(start..)?;
    let declared = read(text, name.checked_sub(start))?;
    let optional = entity.is_objc_optional();
    let mut pieces = Vec::new();
    if optional {
        pieces.push(Piece {
            text: "@optional".to_owned(),
            space: false,
            at: 0,
        });
    }
    for word in &declared.words {
        pieces.push(Piece {
            text: word.text.to_owned(),
            space: word.space,
            at: u32::try_from(start + word.at).ok()?,
        });
    }
    let end = u32::try_from(start + declared.words.last()?.end()).ok()?;
    let signature = text::laid_out(entity, &pieces, optional.then_some(0), end, aligned);
    Some(Signature {
        params: declared.params,
        ..signature
    })
}

/// A method over [`MAX_LINE`] with a part of its selector on each line, the
/// colons below each other, as far as the first is long enough.
fn aligned(text: &str) -> String {
    let start = text.rfind('\n').map_or(0, |at| at + 1);
    let line = &text[start..];
    let parts = match read(line, None) {
        Some(declared) if line.len() > MAX_LINE => declared.parts,
        _ => return text.to_owned(),
    };
    let Some(&(_, colon)) = parts.first() else {
        return text.to_owned();
    };
    let mut out = text[..start].to_owned();
    let ends = parts.iter().skip(1).map(|(at, _)| *at).chain([line.len()]);
    for (i, ((from, own), end)) in parts.iter().zip(ends).enumerate() {
        let from = if i == 0 { 0 } else { *from };
        if i > 0 {
            out.push('\n');
            out.push_str(&" ".repeat(colon.saturating_sub(own - from).max(4)));
        }
        out.push_str(line[from..end].trim_end());
    }
    out
}

/// Where the class, category or protocol that `text` starts with, after
/// what may be before it, begins, and its name: `Shape`, `Shape(Area)`, or,
/// for a class extension, `Shape()`.
pub(crate) fn begins(text: &str) -> Option<(usize, String)> {
    let at = Words { text, at: 0 }.find(|w| w.text == "@")?.at;
    Some((at, read(&text[at..], None)?.name))
}

/// The class of the category `name`, and its own name.
pub(crate) fn category(name: &str) -> Option<(&str, &str)> {
    name.strip_suffix(')')?.split_once('(')
}

/// The end of `text` that no declaration in it is: what is after its last
/// `;`, `,`, brace or `@end`.
pub(crate) fn unended(text: &str) -> &str {
    let mut from = 0;
    let mut depth = 0usize;
    let mut before = "";
    for word in (Words { text, at: 0 }) {
        match word.text {
            "(" | "[" => depth += 1,
            ")" | "]" => depth = depth.saturating_sub(1),
            "," if depth > 0 => {}
            ";" | "," | "{" | "}" => {
                from = word.end();
                depth = 0;
            }
            "end" if before == "@" => from = word.end(),
            _ => {}
        }
        before = word.text;
    }
    &text[from..]
}

/// Where the protocols are named, in the class, category or protocol `text`
/// starts with, that it takes from: not in the arguments of its superclass
/// (`Box<id<P>>`).
pub(crate) fn protocols(text: &str) -> Vec<usize> {
    let words = read(text, None).map(|d| d.words).unwrap_or_default();
    let mut out = Vec::new();
    let mut depth = 0usize;
    // From the end, up to where the last brackets are opened.
    for word in words.iter().rev() {
        match word.text {
            ">" => depth += 1,
            "<" => depth = depth.saturating_sub(1),
            _ if depth == 1 && word.is_name() => out.push(word.at),
            _ => {}
        }
        if depth == 0 {
            break;
        }
    }
    out
}

/// What the source says of why something is deprecated.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Reason {
    /// Text, as Markdown.
    Given(String),
    /// It is not deprecated yet (`API_TO_BE_DEPRECATED`).
    NotYet,
}

/// Where a declaration ends that may be deprecated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum End {
    /// At a `;`, bodies left out.
    Semicolon,
    /// At its body, or a `;`.
    Body,
    /// At a `,`, or the end of what it is in.
    Comma,
}

/// The reason in the attribute or macro that deprecates the declaration
/// `text` starts with, as Markdown: `Use b.` of
/// `API_DEPRECATED("Use b.", ios(2.0, 9.0))`.
pub(crate) fn why_deprecated(text: &str, end: End, macros: &Macros) -> Option<Reason> {
    let mut reader = Reader {
        words: Words { text, at: 0 },
        taken: Vec::new(),
    };
    let mut depth = 0usize;
    while let Some(word) = reader.take() {
        match word.text {
            ";" if depth == 0 => break,
            "," if depth == 0 && end == End::Comma => break,
            "{" if depth == 0 && end == End::Body => break,
            "{" => {
                // Its own members may be deprecated.
                let mut open = 1usize;
                while open > 0 {
                    match reader.take()?.text {
                        "{" => open += 1,
                        "}" => open -= 1,
                        _ => {}
                    }
                }
            }
            "(" | "[" | "<" => depth += 1,
            ")" | "]" | ">" => depth = depth.saturating_sub(1),
            "}" => break,
            name if (name.to_lowercase().contains("deprecated") || macros.deprecates(name))
                && reader.is_next("(") =>
            {
                let from = reader.taken.len();
                reader.take_group("(");
                let given = reader.taken[from..].iter().map(|w| w.text);
                if given.clone().any(|w| w == "API_TO_BE_DEPRECATED") {
                    return Some(Reason::NotYet);
                }
                let strings = given
                    .skip_while(|w| !w.starts_with('"'))
                    .map_while(|w| w.strip_prefix('"')?.strip_suffix('"'));
                let reason = strings.collect::<String>().replace("\\\"", "\"");
                if reason.is_empty() {
                    continue;
                }
                return Some(Reason::Given(match name.ends_with("REPLACEMENT") {
                    true => format!("Use `{reason}`."),
                    false => reason,
                }));
            }
            _ => {}
        }
    }
    None
}

/// Where `@public` and the like are among the instance variables of the
/// class `text` starts with, and what they make of those after them.
pub(crate) fn visibilities(text: &str) -> Vec<(usize, Visibility)> {
    let mut out = Vec::new();
    let Some(declared) = read(text, None) else {
        return out;
    };
    let at = declared.words.last().map_or(0, Word::end);
    let mut words = Words { text, at };
    if words.next().is_none_or(|w| w.text != "{") {
        return out;
    }
    let mut depth = 1usize;
    let mut before = "";
    for word in words {
        match word.text {
            "{" => depth += 1,
            "}" => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            break;
        }
        if before == "@" {
            let visibility = match word.text {
                "public" => Some(Visibility::Public),
                "protected" => Some(Visibility::Protected),
                "private" | "package" => Some(Visibility::Private),
                _ => None,
            };
            out.extend(visibility.map(|v| (word.at, v)));
        }
        before = word.text;
    }
    out
}

/// Whether `text` starts as Objective-C names a method: `-[Shape draw]`.
pub(crate) fn is_bracketed(text: &str) -> bool {
    text.starts_with("-[") || text.starts_with("+[")
}

/// `name` with the separators paths have: `-[Shape drawIn:at:]` and
/// `-[Shape(Area) drawIn:at:]` are `Shape.drawIn:at:`.
pub(crate) fn read_name(name: &str) -> Cow<'_, str> {
    let read = || {
        let inside = name.get(2..)?.strip_suffix(']')?;
        let (class, selector) = inside.trim().split_once(char::is_whitespace)?;
        let class = class.split('(').next()?;
        Some(format!("{class}.{}", selector.trim()))
    };
    match is_bracketed(name).then(read).flatten() {
        Some(read) => Cow::Owned(read),
        None => Cow::Borrowed(name),
    }
}

/// The kinds of what `name` may name, by its sign: `+[Shape make]` is a
/// method of the class, or a property, whose accessors are methods.
pub(crate) fn kinds_in_name(name: &str) -> Vec<ItemKind> {
    if !is_bracketed(name) {
        return Vec::new();
    }
    let method = match name.starts_with('+') {
        true => ItemKind::Function,
        false => ItemKind::Method,
    };
    vec![method, ItemKind::Property]
}

/// The method or other item of Objective-C that `text`, what a comment has
/// after `\fn` or the like, names in a way only that has.
pub(crate) fn named(text: &str, is_function: bool) -> Option<String> {
    if is_bracketed(text) {
        let end = text.find(']')? + 1;
        return Some(read_name(&text[..end]).into_owned());
    }
    if text.starts_with(['-', '+', '@']) {
        return Some(read(text, None)?.name);
    }
    let word = text.split_whitespace().next()?;
    // `g:` may be the function `g`, with a colon after it.
    let inner = word.trim_end_matches(':');
    (is_function && has_colon(inner)).then(|| word.to_owned())
}

/// Whether the name `word` holds the colon of a selector.
fn has_colon(word: &str) -> bool {
    !word.contains('(') && word.replace("::", "").contains(':')
}

/// The name `text` is, if it is one of a method and nothing else:
/// `-[Shape draw]`, `Shape.drawIn:`.
pub(crate) fn method_name(text: &str) -> Option<String> {
    let is_word = !text.contains(char::is_whitespace);
    (is_bracketed(text) || is_word && has_colon(text)).then(|| read_name(text).into_owned())
}

/// `source` with spaces for the lines of the preprocessor and the
/// `inactive` runs it leaves out: all else is where it was.
pub(crate) fn active(source: &str, inactive: &[(usize, usize)]) -> String {
    const DIRECTIVES: [&str; 14] = [
        "if", "ifdef", "ifndef", "elif", "else", "endif", "define", "undef", "include", "import",
        "pragma", "error", "warning", "line",
    ];
    let mut out = source.to_owned();
    let mut blank = |from: usize, to: usize| {
        if let Some(text) = source.get(from..to) {
            let spaces: String = text
                .bytes()
                .map(|b| {
                    if matches!(b, b'\n' | b'\r') {
                        char::from(b)
                    } else {
                        ' '
                    }
                })
                .collect();
            out.replace_range(from..to, &spaces);
        }
    };
    for &(from, to) in inactive {
        blank(from, to);
    }
    let mut at = 0;
    let mut goes_on = false;
    for line in source.split_inclusive('\n') {
        let text = line.trim();
        let is_directive = goes_on
            || text.strip_prefix('#').is_some_and(|rest| {
                let word = rest.trim_start();
                let end = word.find(|c: char| !c.is_alphabetic());
                DIRECTIVES.contains(&&word[..end.unwrap_or(word.len())])
            });
        // A comment may start or end on it.
        if is_directive && !text.contains("/*") && !text.contains("*/") {
            blank(at, at + line.len());
        }
        goes_on = is_directive && text.ends_with('\\');
        at += line.len();
    }
    out
}

/// The names in `text` that look like macros, and whether each is given
/// arguments.
pub(crate) fn macros(text: &str) -> Vec<(&str, bool)> {
    let mut out = Vec::new();
    let mut words = Words { text, at: 0 }.peekable();
    while let Some(word) = words.next() {
        if word.is_name() && is_macro(word.text) {
            out.push((word.text, words.peek().is_some_and(|w| w.text == "(")));
        }
    }
    out
}

/// The names in `text` that are where a macro that exports a type is:
/// `class GEO_EXPORT Shape`.
pub(crate) fn after_type_words(text: &str) -> HashSet<&str> {
    let mut before = "";
    let mut out = HashSet::new();
    for word in (Words { text, at: 0 }) {
        if matches!(before, "class" | "struct" | "union" | "enum") {
            out.insert(word.text);
        }
        before = word.text;
    }
    out
}

/// Whether an attribute deprecates the declaration `text` starts with,
/// before its body.
pub(crate) fn is_deprecated(text: &str, macros: &Macros) -> bool {
    let mut depth = 0usize;
    for word in (Words { text, at: 0 }) {
        match word.text {
            "(" | "[" => depth += 1,
            ")" | "]" => depth = depth.saturating_sub(1),
            "{" | ";" if depth == 0 => break,
            "deprecated" | "__deprecated__" if depth > 1 => return true,
            name if macros.deprecates(name) => return true,
            _ => {}
        }
    }
    false
}

/// The item a hand-written declaration declares, its name and signature.
pub(crate) fn declared(text: &str) -> Option<(String, Signature)> {
    let declared = read(text, None)?;
    let signature = Signature {
        text: Some(aligned(&joined(&declared.words))),
        params: declared.params,
        ..Signature::default()
    };
    Some((declared.name, signature))
}

/// Leaves out the macros and attributes after the name in `signature`, of
/// the C or C++ declaration of `name`: `void f(void) NS_SWIFT_NAME(g())`.
/// What a type (`is_type`) has after a `:` is its own.
pub(crate) fn without_macros(signature: &mut Signature, name: &str, is_type: bool) {
    let Some(text) = &mut signature.text else {
        return;
    };
    let mut reader = Reader {
        words: Words { text, at: 0 },
        taken: Vec::new(),
    };
    // `operator==` is of several words.
    let words = |text| Words { text, at: 0 }.map(|w| w.text);
    while reader.peek(0).is_some() {
        let mut next = reader.words.clone().map(|w| w.text);
        if words(name).all(|word| next.next() == Some(word)) {
            for _ in words(name) {
                reader.take();
            }
            break;
        }
        reader.take();
    }
    // From where to where, last first.
    let mut out: Vec<(usize, usize)> = Vec::new();
    while let Some(next) = reader.peek(0) {
        let before = reader.taken.last().map_or(0, Word::end);
        match next.text {
            // Its value may be one, the size of a field, the type of an enum.
            "=" => break,
            // What follows are a type and a condition.
            "->" | "requires" => break,
            ":" if is_type => break,
            ":" => {
                reader.take();
                reader.take();
            }
            "(" | "[" | "{" | "<" => {
                reader.take_group(next.text);
            }
            text => {
                reader.take();
                let is_upper = text.len() > 1 && !text.contains(char::is_lowercase);
                // `__attribute__`, `__deprecated_msg`.
                if is_macro(text) || is_upper && next.is_name() || text.starts_with("__") {
                    reader.take_group("(");
                    let end = reader.taken.last().map_or(0, Word::end);
                    out.insert(0, (before, end));
                }
            }
        }
    }
    for (from, to) in out {
        text.replace_range(from..to, "");
        let links = &mut signature.links;
        links.retain(|l| l.at[1] as usize <= from || l.at[0] as usize >= to);
        for link in links.iter_mut().filter(|l| l.at[0] as usize >= to) {
            link.at = link.at.map(|at| at - u32::try_from(to - from).unwrap_or(0));
        }
    }
}

/// Whether `text` looks like the name of a macro: `NS_UNAVAILABLE`.
fn is_macro(text: &str) -> bool {
    text.contains('_') && text.contains(char::is_uppercase) && !text.contains(char::is_lowercase)
}
