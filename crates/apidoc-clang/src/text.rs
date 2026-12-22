//! Declarations as written, and Doxygen comments as doc nodes.

use clang::Entity;
use clang::token::TokenKind;
use lsdocs_apidoc::{DocNode, DocSpan, RecordedNode, placeholder};

/// Declarations longer than this put each parameter on its own line.
const MAX_LINE: usize = 100;

/// Macro bodies and initializers longer than this are cut (`...`).
const MAX_VALUE: usize = 80;

/// Where a declaration's text stops.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stop {
    /// At a body, a `;`, or after the parameters at a constructor's
    /// initializers (`:`) or a function-try-block.
    Function,
    /// At a body (`{`) or a `;`: classes, enums, namespaces.
    Body,
    /// At a `;` only, bodies shown as `{ ... }`: typedefs of anonymous
    /// records, variables with brace initializers.
    Whole,
}

/// One piece of a declaration's text: a token, and whether whitespace
/// came before it in the source.
struct Piece {
    text: String,
    space: bool,
}

/// An entity's declaration as the source writes it, from its first token
/// to where `stop` says, whitespace and comments collapsed; a `template
/// <...>` head on a line of its own.
pub(crate) fn declaration(entity: &Entity, stop: Stop) -> Option<String> {
    let tokens = entity.get_range()?.tokenize();
    let mut pieces: Vec<Piece> = Vec::new();
    let mut depth = 0usize;
    let mut params_seen = false;
    let mut last_end: Option<u32> = None;
    let mut i = 0;
    while i < tokens.len() {
        let token = &tokens[i];
        let range = token.get_range();
        let start = range.get_start().get_file_location().offset;
        let end = range.get_end().get_file_location().offset;
        let space = last_end.is_some_and(|e| start > e);
        if token.get_kind() == TokenKind::Comment {
            i += 1;
            continue;
        }
        let text = token.get_spelling();
        match text.as_str() {
            "(" | "[" => depth += 1,
            ")" | "]" => {
                depth = depth.saturating_sub(1);
                if depth == 0 && text == ")" {
                    params_seen = true;
                }
            }
            "{" if depth == 0 => {
                if stop != Stop::Whole {
                    break;
                }
                // Skip to the matching `}`.
                let mut braces = 0usize;
                while i < tokens.len() {
                    match tokens[i].get_spelling().as_str() {
                        "{" => braces += 1,
                        "}" => {
                            braces -= 1;
                            if braces == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                    i += 1;
                }
                pieces.push(Piece {
                    text: "{ ... }".into(),
                    space,
                });
                last_end = tokens
                    .get(i)
                    .map(|t| t.get_range().get_end().get_file_location().offset);
                i += 1;
                continue;
            }
            ";" if depth == 0 => break,
            ":" | "try" if depth == 0 && stop == Stop::Function && params_seen => break,
            _ => {}
        }
        pieces.push(Piece { text, space });
        last_end = Some(end);
        i += 1;
    }
    if pieces.is_empty() {
        return None;
    }
    // A template head ends at the `>` closing its `<`.
    let mut head_end = None;
    if pieces[0].text == "template" {
        let mut angles = 0i32;
        for (j, piece) in pieces.iter().enumerate().skip(1) {
            match piece.text.as_str() {
                "<" => angles += 1,
                ">" => angles -= 1,
                ">>" => angles -= 2,
                _ => {}
            }
            if angles <= 0 && j > 1 {
                head_end = Some(j);
                break;
            }
        }
    }
    let mut out = String::new();
    for (j, piece) in pieces.iter().enumerate() {
        if j > 0 && head_end == Some(j - 1) {
            out.push('\n');
        } else if piece.space && j > 0 {
            out.push(' ');
        }
        out.push_str(&piece.text);
    }
    Some(wrap(&out))
}

/// A function declaration over [`MAX_LINE`] with its parameters one per
/// line.
fn wrap(text: &str) -> String {
    let (head, decl) = match text.rsplit_once('\n') {
        Some((head, decl)) => (Some(head), decl),
        None => (None, text),
    };
    if decl.len() <= MAX_LINE {
        return text.to_owned();
    }
    let Some(open) = decl.find('(') else {
        return text.to_owned();
    };
    // The parameter list's closing parenthesis.
    let mut depth = 0;
    let mut close = None;
    for (i, c) in decl[open..].char_indices() {
        match c {
            '(' | '<' | '[' | '{' => depth += 1,
            ')' | '>' | ']' | '}' => {
                depth -= 1;
                if depth == 0 {
                    close = Some(open + i);
                    break;
                }
            }
            _ => {}
        }
    }
    let Some(close) = close else {
        return text.to_owned();
    };
    let params = split_top(&decl[open + 1..close]);
    if params.len() < 2 {
        return text.to_owned();
    }
    let wrapped = format!(
        "{}(\n    {}\n){}",
        &decl[..open],
        params.join(",\n    "),
        &decl[close + 1..]
    );
    match head {
        Some(head) => format!("{head}\n{wrapped}"),
        None => wrapped,
    }
}

/// `text` split at commas outside brackets.
pub(crate) fn split_top(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut current = String::new();
    for c in text.chars() {
        match c {
            '(' | '<' | '[' | '{' => depth += 1,
            ')' | '>' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                out.push(current.trim().to_owned());
                current.clear();
                continue;
            }
            _ => {}
        }
        current.push(c);
    }
    if !current.trim().is_empty() {
        out.push(current.trim().to_owned());
    }
    out
}

/// A macro definition as `#define NAME(args) body`, a long body cut.
pub(crate) fn macro_definition(entity: &Entity) -> Option<String> {
    let tokens = entity.get_range()?.tokenize();
    let mut out = String::from("#define ");
    let mut last_end: Option<u32> = None;
    for token in &tokens {
        let range = token.get_range();
        let start = range.get_start().get_file_location().offset;
        if last_end.is_some_and(|e| start > e) {
            out.push(' ');
        }
        out.push_str(&token.get_spelling());
        last_end = Some(range.get_end().get_file_location().offset);
    }
    let limit = "#define ".len() + MAX_LINE;
    if out.chars().count() > limit {
        let cut: String = out.chars().take(limit).collect();
        out = format!("{cut} ...");
    }
    Some(out)
}

/// `value`, cut to [`MAX_VALUE`] characters.
pub(crate) fn cut(value: &str) -> String {
    if value.chars().count() > MAX_VALUE {
        let cut: String = value.chars().take(MAX_VALUE).collect();
        format!("{cut}...")
    } else {
        value.to_owned()
    }
}

/// A comment without its markers (`/**`, `*/`, leading `*`, `///`,
/// `//!`, `///<`), dedented.
pub(crate) fn strip(raw: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    for line in raw.lines() {
        let mut l = line.trim_start();
        let mut block_line = false;
        for prefix in ["/**<", "/*!<", "/**", "/*!", "/*"] {
            if let Some(rest) = l.strip_prefix(prefix) {
                l = rest;
                block_line = true;
                break;
            }
        }
        if !block_line {
            for prefix in ["///<", "//!<", "///", "//!", "//"] {
                if let Some(rest) = l.strip_prefix(prefix) {
                    l = rest;
                    break;
                }
            }
        }
        let l = l.trim_end();
        let l = l.strip_suffix("*/").unwrap_or(l).trim_end();
        // A block comment's continuation lines start with `*`.
        let l = match l.trim_start().strip_prefix('*') {
            Some(rest) if !rest.starts_with('*') => rest,
            _ => l,
        };
        lines.push(l.to_owned());
    }
    while lines.first().is_some_and(|l| l.trim().is_empty()) {
        lines.remove(0);
    }
    while lines.last().is_some_and(|l| l.trim().is_empty()) {
        lines.pop();
    }
    let indent = lines
        .iter()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.len() - l.trim_start().len())
        .min()
        .unwrap_or(0);
    lines
        .iter()
        .map(|l| l.get(indent..).unwrap_or(l.trim_start()))
        .collect::<Vec<_>>()
        .join("\n")
}

/// A doc comment's text with Doxygen's constructs taken out: each is a
/// placeholder in `docs` and a node in `nodes`.
#[derive(Debug, Default)]
pub(crate) struct Converted {
    /// The text, a token where a construct was.
    pub docs: String,
    /// The node each token stands for, in token order.
    pub nodes: Vec<RecordedNode>,
    /// Which runs of `docs` come from which of the stripped comment.
    parts: Vec<Part>,
}

/// A run of [`Converted::docs`] and the run of the stripped comment it
/// was taken from, as `[start, end)` byte offsets in each.
#[derive(Debug, Clone, Copy)]
struct Part {
    docs: [usize; 2],
    stripped: [usize; 2],
}

/// Doxygen's constructs in a stripped comment taken out as nodes (see
/// [`Converted`]): `\code` blocks become [`DocNode::CodeBlock`] (alone
/// in their paragraph), `\c` / `\p` [`DocNode::InlineCode`], `\b`
/// [`DocNode::Strong`], `\e` / `\a` / `\em` [`DocNode::Emphasis`], and
/// `\ref name`, `\link name text \endlink` and `#name` references
/// [`DocNode::Role`]s of `domain`. Everything else stays: the sections
/// (`\param`, `@return`, ...) are the docstring parser's, and code in
/// backticks or fences is left as written.
pub(crate) fn convert(text: &str, domain: &str, code_language: &str) -> Converted {
    let mut lines: Vec<(usize, &str)> = Vec::new();
    let mut at = 0;
    for line in text.split('\n') {
        lines.push((at, line));
        at += line.len() + 1;
    }
    let mut b = Builder {
        domain,
        out: Converted::default(),
        has_lines: false,
        need_blank: false,
    };
    let mut fenced = false;
    let mut i = 0;
    while i < lines.len() {
        let (at, line) = lines[i];
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fenced = !fenced;
            b.line(line, at, false);
        } else if fenced {
            b.line(line, at, false);
        } else if let Some(language) = block_language(trimmed, code_language) {
            let start = at + line.len() - trimmed.len();
            let close = (i + 1..lines.len())
                .find(|&j| matches!(command(lines[j].1.trim_start()), "endcode" | "endverbatim"));
            let last = close.unwrap_or(lines.len() - 1);
            let code = lines[i + 1..close.unwrap_or(lines.len())]
                .iter()
                .map(|(_, l)| *l)
                .collect::<Vec<_>>()
                .join("\n");
            let end = lines[last].0 + lines[last].1.len();
            b.block(
                DocNode::CodeBlock { language, code },
                &text[start..end],
                [start, end],
            );
            i = last;
        } else {
            b.line(line, at, true);
        }
        i += 1;
    }
    b.out
}

/// The word after the `\` or `@` a line starts with (empty if it has
/// none).
fn command(trimmed: &str) -> &str {
    trimmed
        .strip_prefix('\\')
        .or_else(|| trimmed.strip_prefix('@'))
        .and_then(|c| c.split_whitespace().next())
        .unwrap_or("")
}

/// If `trimmed` opens a code block (`\code`, `\code{.lang}`,
/// `\verbatim`), its language: the block's own, else the header's (none
/// for verbatim text).
fn block_language(trimmed: &str, code_language: &str) -> Option<Option<String>> {
    let word = command(trimmed);
    let language = if word == "code" {
        code_language
    } else if let Some(rest) = word.strip_prefix("code{.") {
        rest.split_once('}')?.0
    } else if word == "verbatim" {
        ""
    } else {
        return None;
    };
    Some((!language.is_empty()).then(|| language.to_owned()))
}

/// What [`convert`] builds.
struct Builder<'a> {
    domain: &'a str,
    out: Converted,
    /// Whether a line is written (the next one follows a newline).
    has_lines: bool,
    /// Whether the next line that says something follows a blank one: a
    /// block node was just written.
    need_blank: bool,
}

impl Builder<'_> {
    /// Starts a line.
    fn new_line(&mut self) {
        if self.has_lines {
            self.out.docs.push('\n');
        }
        self.has_lines = true;
    }

    /// Whether the line written last is empty.
    fn last_line_empty(&self) -> bool {
        self.out.docs.is_empty() || self.out.docs.ends_with('\n')
    }

    /// Text taken as it is from the stripped comment at `stripped`.
    fn plain(&mut self, text: &str, stripped: usize) {
        if text.is_empty() {
            return;
        }
        let from = self.out.docs.len();
        self.out.docs.push_str(text);
        self.out.parts.push(Part {
            docs: [from, from + text.len()],
            stripped: [stripped, stripped + text.len()],
        });
    }

    /// A token for `node`, standing for the construct `original` at
    /// `stripped` in the comment.
    fn token(&mut self, node: DocNode, original: &str, stripped: [usize; 2]) {
        let token = placeholder(self.out.nodes.len());
        let from = self.out.docs.len();
        self.out.docs.push_str(&token);
        self.out.parts.push(Part {
            docs: [from, from + token.len()],
            stripped,
        });
        self.out.nodes.push(RecordedNode {
            node,
            original: original.to_owned(),
        });
    }

    /// A block node, on a line of its own between blank ones.
    fn block(&mut self, node: DocNode, original: &str, stripped: [usize; 2]) {
        if self.has_lines && !self.last_line_empty() {
            self.new_line();
        }
        self.new_line();
        self.token(node, original, stripped);
        self.need_blank = true;
    }

    /// A line of the comment at `at`, its inline constructs taken out when
    /// `constructs`.
    fn line(&mut self, line: &str, at: usize, constructs: bool) {
        if self.need_blank && !line.trim().is_empty() {
            self.new_line();
        }
        self.need_blank = false;
        self.new_line();
        if constructs {
            self.inline(line, at);
        } else {
            self.plain(line, at);
        }
    }

    /// One line's text, with Doxygen's inline commands made nodes.
    fn inline(&mut self, line: &str, line_at: usize) {
        let mut words: Vec<(usize, &str)> = Vec::new();
        let mut at = 0;
        for word in line.split(' ') {
            words.push((at, word));
            at += word.len() + 1;
        }
        // Where the text not yet written starts.
        let mut run = 0;
        let mut in_code = false;
        let mut i = 0;
        while i < words.len() {
            let (start, word) = words[i];
            // Backtick code spans pass through.
            if word.matches('`').count() % 2 == 1 {
                in_code = !in_code;
            }
            if in_code || word.contains('`') {
                i += 1;
                continue;
            }
            let Some((end, node, used)) = self.construct(line, &words, i) else {
                i += 1;
                continue;
            };
            self.plain(&line[run..start], line_at + run);
            self.token(node, &line[start..end], [line_at + start, line_at + end]);
            run = end;
            i += used;
        }
        self.plain(&line[run..], line_at + run);
    }

    /// The construct the word `words[i]` starts: where it ends in `line`,
    /// its node, and how many words it takes.
    fn construct(
        &self,
        line: &str,
        words: &[(usize, &str)],
        i: usize,
    ) -> Option<(usize, DocNode, usize)> {
        let (start, word) = words[i];
        let command = word.strip_prefix('\\').or_else(|| word.strip_prefix('@'));
        let argument = words.get(i + 1).filter(|(_, a)| !a.is_empty());
        let reference = |target: &str, title: Option<String>| DocNode::Role {
            domain: self.domain.to_owned(),
            role: "obj".to_owned(),
            target: target.to_owned(),
            title,
        };
        match (command, argument) {
            (Some("c" | "p"), Some(&(at, arg))) => {
                let (name, _) = split_punct(arg);
                (!name.is_empty()).then(|| {
                    let text = name.to_owned();
                    (at + name.len(), DocNode::InlineCode { text }, 2)
                })
            }
            (Some("b"), Some(&(at, arg))) => {
                let (name, _) = split_punct(arg);
                (!name.is_empty()).then(|| {
                    let text = name.to_owned();
                    (at + name.len(), DocNode::Strong { text }, 2)
                })
            }
            (Some("e" | "em" | "a"), Some(&(at, arg))) => {
                let (name, _) = split_punct(arg);
                (!name.is_empty()).then(|| {
                    let text = name.to_owned();
                    (at + name.len(), DocNode::Emphasis { text }, 2)
                })
            }
            (Some("ref"), Some(&(at, arg))) => {
                let (name, _) = split_punct(arg);
                (!name.is_empty()).then(|| (at + name.len(), reference(name, None), 2))
            }
            (Some("link"), Some(&(_, target))) => {
                // The text runs to `\endlink`, on this line.
                let close = (i + 2..words.len()).find(|&j| {
                    let w = words[j].1;
                    w.strip_prefix('\\')
                        .or_else(|| w.strip_prefix('@'))
                        .is_some_and(|c| {
                            c.trim_end_matches(['.', ',', ';', ':', '!', '?', ')']) == "endlink"
                        })
                })?;
                let title = line[words[i + 2].0..words[close].0].trim();
                let title = (!title.is_empty()).then(|| title.to_owned());
                // `\endlink` is 8 bytes.
                Some((words[close].0 + 8, reference(target, title), close + 1 - i))
            }
            _ => {
                let name = word.strip_prefix('#')?;
                if !name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') {
                    return None;
                }
                let (name, _) = split_punct(name);
                Some((start + 1 + name.len(), reference(name, None), 1))
            }
        }
    }
}

/// A word without its trailing punctuation, and that punctuation.
fn split_punct(word: &str) -> (&str, &str) {
    let base = word.trim_end_matches(['.', ',', ';', ':', '!', '?']);
    // `name()` keeps its parentheses; a closing one of a parenthesis
    // around it does not.
    let end = if base.ends_with("()") {
        base.len()
    } else {
        base.trim_end_matches(')').len()
    };
    (&word[..end], &word[end..])
}

/// The doc comment just above line `line` (from 1) of `source`: a block
/// comment (`/**`, `/*!`) ending on the line before, or a run of `///` or
/// `//!` lines. libclang does not attach comments to macros.
pub(crate) fn comment_above(source: &str, line: u32) -> Option<String> {
    let lines: Vec<&str> = source.lines().collect();
    let mut i = (line as usize).checked_sub(2)?;
    let last = lines.get(i)?.trim();
    if last.ends_with("*/") {
        let end = i;
        loop {
            let l = lines.get(i)?.trim_start();
            if l.starts_with("/**") || l.starts_with("/*!") {
                return Some(lines[i..=end].join("\n"));
            }
            if l.starts_with("/*") {
                return None;
            }
            i = i.checked_sub(1)?;
        }
    }
    let is_doc = |l: &str| {
        let l = l.trim_start();
        l.starts_with("///") || l.starts_with("//!")
    };
    if !is_doc(last) {
        return None;
    }
    let end = i;
    while i > 0 && is_doc(lines[i - 1]) {
        i -= 1;
    }
    Some(lines[i..=end].join("\n"))
}

/// The file's documentation: the doc comment holding `@file` (or
/// `\file`), without that line.
pub(crate) fn file_comment(source: &str) -> Option<String> {
    let lines: Vec<&str> = source.lines().collect();
    let at = lines.iter().position(|l| {
        let t = l
            .trim_start()
            .trim_start_matches(['/', '*', '!'])
            .trim_start();
        t == "@file" || t == "\\file" || t.starts_with("@file ") || t.starts_with("\\file ")
    })?;
    // The comment around it.
    let mut start = at;
    while start > 0 && !lines[start].contains("/*") && !lines[start].trim_start().starts_with("//")
    {
        start -= 1;
    }
    if lines[start].trim_start().starts_with("//") {
        while start > 0 && lines[start - 1].trim_start().starts_with("//") {
            start -= 1;
        }
    }
    let mut end = at;
    if lines[start].contains("/*") {
        while end < lines.len() && !lines[end].contains("*/") {
            end += 1;
        }
    } else {
        while end + 1 < lines.len() && lines[end + 1].trim_start().starts_with("//") {
            end += 1;
        }
    }
    let block = lines.get(start..=end.min(lines.len().saturating_sub(1)))?;
    let text: Vec<&str> = block
        .iter()
        .enumerate()
        .filter(|(i, _)| start + i != at)
        .map(|(_, l)| *l)
        .collect();
    let stripped = strip(&text.join("\n"));
    (!stripped.trim().is_empty()).then_some(stripped)
}

/// Where each line of `docs`, a doc comment's text after [`strip`],
/// starts in the comment at `from..to` of `source`. Each line must be, in
/// order, the stripped content of a comment line there; empty otherwise:
/// the text isn't the source's.
pub(crate) fn place(source: &str, from: usize, to: usize, docs: &str) -> Vec<u32> {
    let Some(region) = source.get(from..to) else {
        return Vec::new();
    };
    let mut lines = Vec::new();
    let mut at = from;
    for line in region.split('\n') {
        lines.push((at, line.strip_suffix('\r').unwrap_or(line)));
        at += line.len() + 1;
    }
    let mut out = Vec::new();
    let mut next = 0;
    for want in docs.lines() {
        let found = lines
            .iter()
            .enumerate()
            .skip(next)
            .find_map(|(k, &(at, line))| {
                if strip(line).trim() != want.trim() {
                    return None;
                }
                // The content ends the line, before any `*/`: its text is the
                // last match there (an earlier one may be the marker's `*`).
                let end = line.trim_end();
                let end = end.strip_suffix("*/").unwrap_or(end).trim_end();
                let column = if want.trim().is_empty() {
                    line.len()
                } else {
                    end.rfind(want.trim())?
                };
                Some((k, at + column))
            });
        let Some((k, offset)) = found else {
            return Vec::new();
        };
        let Ok(offset) = u32::try_from(offset) else {
            return Vec::new();
        };
        out.push(offset);
        next = k + 1;
    }
    out
}

/// Where each run of `converted.docs` comes from in the comment at
/// `from..to` of `source`, whose stripped text is `stripped`: a run taken
/// as it is maps byte for byte, and a token to the whole construct it
/// replaced. Empty when the comment's lines cannot be found in `source`
/// (see [`place`]).
pub(crate) fn map(
    source: &str,
    from: usize,
    to: usize,
    stripped: &str,
    converted: &Converted,
) -> Vec<DocSpan> {
    let placed = place(source, from, to, stripped);
    if placed.is_empty() {
        return Vec::new();
    }
    // Where each stripped line starts, in the stripped text and in the
    // source (`place` finds where its content, without indentation, does).
    let mut starts: Vec<(usize, usize)> = Vec::new();
    let mut at = 0;
    for (line, &found) in stripped.split('\n').zip(&placed) {
        let indent = line.len() - line.trim_start().len();
        starts.push((at, (found as usize).saturating_sub(indent)));
        at += line.len() + 1;
    }
    let to_source = |offset: usize| -> Option<u32> {
        let line = stripped[..offset].matches('\n').count();
        let (line_at, source_at) = *starts.get(line)?;
        u32::try_from(source_at + offset - line_at).ok()
    };
    converted
        .parts
        .iter()
        .filter_map(|part| {
            Some(DocSpan {
                text: [
                    u32::try_from(part.docs[0]).ok()?,
                    u32::try_from(part.docs[1]).ok()?,
                ],
                source: [to_source(part.stripped[0])?, to_source(part.stripped[1])?],
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn place_skips_the_comment_marker() {
        let source = "/**\n * Options:\n * * fast\n * * *\n */\n";
        let found = place(source, 0, source.len(), "Options:\n* fast\n* *");
        assert_eq!(found, [7, 19, 29]);
        assert_eq!(&source[19..25], "* fast");
        // A rule of stars: `find` would match the marker's `*` first.
        assert_eq!(&source[29..32], "* *");
    }

    #[test]
    fn comments() {
        assert_eq!(
            strip("/**\n * One.\n *\n *     Two.\n */"),
            "One.\n\n    Two."
        );
        assert_eq!(strip("/// One.\n/// Two."), "One.\nTwo.");
        assert_eq!(strip("///< Trailing."), "Trailing.");
        let converted = convert(
            "Use \\c foo, \\p bar. and @ref Baz. Call \\c f(). (see \\c g)\nSee #VEC_MAX and \\b bold `\\c x`.\n\\code\nint x;\n\\endcode\n@param x - The x.",
            "c",
            "c",
        );
        let t = placeholder;
        assert_eq!(
            converted.docs,
            format!(
                "Use {}, {}. and {}. Call {}. (see {})\nSee {} and {} `\\c x`.\n\n{}\n\n@param x - The x.",
                t(0),
                t(1),
                t(2),
                t(3),
                t(4),
                t(5),
                t(6),
                t(7)
            )
        );
        assert_eq!(converted.nodes[2].original, "@ref Baz");
        assert_eq!(converted.nodes[5].original, "#VEC_MAX");
        let source = "int a;\n/** Doc\n * more. */\n#define X 1\n/// One\n/// two\n#define Y 2\n";
        assert_eq!(
            comment_above(source, 4).as_deref(),
            Some("/** Doc\n * more. */")
        );
        assert_eq!(
            comment_above(source, 7).as_deref(),
            Some("/// One\n/// two")
        );
        assert_eq!(comment_above(source, 1), None);
        assert_eq!(
            file_comment("/**\n * @file\n * The file.\n */\nint x;\n").as_deref(),
            Some("The file.")
        );
    }

    #[test]
    fn wrapping() {
        let long = "void transform(const shape_t *alpha, const shape_t *beta, double gamma, double delta, int count) const";
        assert_eq!(
            wrap(long),
            "void transform(\n    const shape_t *alpha,\n    const shape_t *beta,\n    double gamma,\n    double delta,\n    int count\n) const"
        );
        let template = format!("template <typename T>\n{long}");
        assert!(wrap(&template).starts_with("template <typename T>\nvoid transform(\n"));
        assert_eq!(split_top("a<b, c> x, int y"), ["a<b, c> x", "int y"]);
    }
}
