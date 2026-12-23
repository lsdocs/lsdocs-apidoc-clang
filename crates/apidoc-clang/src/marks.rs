//! What the comments of a header say of other lines than the declaration
//! below them: what a comment documents by name (`\fn`), the lines to leave
//! out (`\cond`), and those in a group (`@{`).

use lsdocs_apidoc::{Item, ItemKind};

use crate::text::{self, Code, command};

/// The commands that name the item their comment is for.
pub(crate) const NAMING: [&str; 10] = [
    "fn",
    "var",
    "def",
    "typedef",
    "class",
    "struct",
    "union",
    "enum",
    "namespace",
    "concept",
];

/// What a header's comments say of its lines.
#[derive(Debug, Default)]
pub(crate) struct Marks {
    /// The lines between `\cond` and `\endcond`, first and last.
    hidden: Vec<(u32, u32)>,
    /// The lines between `@{` and `@}`, and the groups they are in.
    groups: Vec<((u32, u32), Vec<String>)>,
    /// The comments that name what they document.
    pub named: Vec<Named>,
}

/// A comment that names the item it documents.
#[derive(Debug, Clone)]
pub(crate) struct Named {
    /// The command as written: `\fn int f(int)`.
    pub written: String,
    /// The command: `fn`.
    pub command: &'static str,
    /// The item's name, outermost first.
    pub path: Vec<String>,
    /// Where the comment is in the header.
    pub range: (usize, usize),
    /// Its line, from 1.
    pub line: u32,
}

impl Named {
    /// Whether it may be about `item`, going by what that is.
    pub fn fits(&self, item: &Item) -> bool {
        let record = matches!(
            item.kind,
            ItemKind::Class | ItemKind::Struct | ItemKind::Union
        );
        match self.command {
            "fn" => item.kind.is_callable(),
            "class" | "struct" | "union" => record,
            "enum" => item.kind == ItemKind::Enum,
            "namespace" => item.kind == ItemKind::Namespace,
            "var" => !item.kind.is_callable() && !record,
            _ => true,
        }
    }
}

/// The command of [`NAMING`] that `line` of a comment starts with, and the
/// name it gives, if any.
pub(crate) fn naming(line: &str) -> Option<(&'static str, Vec<String>)> {
    let line = line.trim();
    let name = command(line)?;
    let name = NAMING.iter().find(|n| **n == name)?;
    let rest = line[1 + name.len()..].trim();
    let declared = match *name {
        "fn" | "var" | "def" | "typedef" => declared(rest),
        _ => rest.split_whitespace().next().unwrap_or_default(),
    };
    let declared = declared.split('<').next().filter(|d| !d.is_empty());
    let path = if rest.contains("operator") {
        rest_of_operator(rest)
    } else {
        declared.unwrap_or_default().to_owned()
    };
    let path = path
        .split("::")
        .filter(|p| !p.is_empty())
        .map(str::to_owned)
        .collect();
    Some((name, path))
}

/// The name in the declaration `text`: before its parameters, size or
/// value.
fn declared(text: &str) -> &str {
    let end = text.find(['(', '[', '=', ';']).unwrap_or(text.len());
    let text = text[..end].trim_end();
    // Not the space in `Map<int, int> f`, which is before the name anyway.
    let word = text.rsplit(char::is_whitespace).next().unwrap_or_default();
    word.trim_start_matches(['*', '&'])
}

/// The qualified name in the declaration `text` of an operator, as clang
/// writes it: `V::operator==`.
fn rest_of_operator(text: &str) -> String {
    let at = text.find("operator").unwrap_or(0);
    let from = text[..at]
        .rfind(|c: char| c.is_whitespace() || c == '*' || c == '&')
        .map_or(0, |at| at + 1);
    let symbol = &text[at + "operator".len()..];
    let open = if symbol.trim_start().starts_with("()") {
        symbol.find(')').map_or(symbol.len(), |at| at + 1)
    } else {
        symbol.find('(').unwrap_or(symbol.len())
    };
    let symbol = symbol[..open].trim();
    let space = if symbol.starts_with(|c: char| c.is_alphabetic()) {
        " "
    } else {
        ""
    };
    format!("{}operator{space}{symbol}", &text[from..at])
}

impl Marks {
    /// Reads the comments of `source`.
    pub fn read(source: &str) -> Self {
        let mut marks = Self::default();
        let starts: Vec<usize> = std::iter::once(0)
            .chain(source.match_indices('\n').map(|(at, _)| at + 1))
            .collect();
        let line_of = |at: usize| {
            u32::try_from(starts.partition_point(|&start| start <= at)).unwrap_or(u32::MAX)
        };
        let mut conds: Vec<u32> = Vec::new();
        let mut open: Vec<(u32, Vec<String>)> = Vec::new();
        for (from, to) in doc_comments(source) {
            let mut code = Code::default();
            let mut groups: Vec<String> = Vec::new();
            for (at, text) in text::comments(&source[from..to]).into_iter().flatten() {
                if code.holds(text) {
                    continue;
                }
                let text = text.trim();
                let line = line_of(from + at);
                let name = command(text);
                let words = || text.split_whitespace().skip(1).map(str::to_owned);
                match name {
                    Some("cond") => conds.push(line),
                    Some("endcond") => {
                        if let Some(start) = conds.pop() {
                            marks.hidden.push((start, line));
                        }
                    }
                    Some("defgroup" | "addtogroup" | "weakgroup") => {
                        groups.extend(words().take(1));
                    }
                    Some("ingroup") => {
                        groups.extend(words().filter(|w| w != "@{" && w != "\\{"));
                    }
                    _ => {}
                }
                let brace = |of: &[&str]| {
                    of.contains(&text)
                        || of.iter().any(|b| {
                            text.strip_suffix(b)
                                .is_some_and(|t| t.ends_with(char::is_whitespace))
                        })
                };
                if brace(&["@{", "\\{"]) {
                    open.push((line, std::mem::take(&mut groups)));
                } else if brace(&["@}", "\\}"])
                    && let Some((start, groups)) = open.pop()
                {
                    marks.groups.push(((start, line), groups));
                }
                if conds.is_empty()
                    && let Some((command, path)) = naming(text)
                    && !path.is_empty()
                {
                    marks.named.push(Named {
                        written: text.to_owned(),
                        command,
                        path,
                        range: (from, to),
                        line,
                    });
                }
            }
        }
        // What is not closed goes on to the end.
        marks
            .hidden
            .extend(conds.into_iter().map(|start| (start, u32::MAX)));
        marks.groups.extend(
            open.into_iter()
                .map(|(start, groups)| ((start, u32::MAX), groups)),
        );
        // Outermost first.
        marks.groups.sort_by_key(|((start, _), _)| *start);
        marks
    }

    /// Whether `line` is one to leave out.
    pub fn hides(&self, line: u32) -> bool {
        self.hidden.iter().any(|&(a, b)| a <= line && line <= b)
    }

    /// The groups `line` is in, each once.
    pub fn groups(&self, line: u32) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for ((a, b), groups) in &self.groups {
            if *a <= line && line <= *b {
                for group in groups {
                    if !out.contains(group) {
                        out.push(group.clone());
                    }
                }
            }
        }
        out
    }

    /// Whether a comment names something `name`.
    pub fn names(&self, name: &str) -> bool {
        self.named
            .iter()
            .any(|n| n.path.last().is_some_and(|last| last == name))
    }
}

/// Where each doc comment of `source` is: a block, or a run of `///` or
/// `//!` lines with nothing between them.
fn doc_comments(source: &str) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    // Whether the last one is a run of lines.
    let mut run = false;
    let mut at = 0;
    while let Some(c) = source[at..].chars().next() {
        let rest = &source[at..];
        if rest.starts_with("//") {
            let len = rest.find('\n').unwrap_or(rest.len());
            if rest.starts_with("///") || rest.starts_with("//!") {
                match out.last_mut() {
                    Some((_, end)) if run && source[*end..at].trim().is_empty() => *end = at + len,
                    _ => out.push((at, at + len)),
                }
                run = true;
            }
            at += len;
        } else if let Some(block) = rest.strip_prefix("/*") {
            let len = block.find("*/").map_or(rest.len(), |end| end + 4);
            if rest.starts_with("/**") || rest.starts_with("/*!") {
                out.push((at, at + len));
                run = false;
            }
            at += len;
        } else if let Some(raw) = rest.strip_prefix("R\"")
            && let Some((delimiter, _)) = raw.split_once('(')
            && delimiter.len() <= 16
        {
            let close = format!("){delimiter}\"");
            at += rest
                .find(&close)
                .map_or(rest.len(), |end| end + close.len());
        } else if c == '"' || c == '\'' && !source[..at].ends_with(|c: char| c.is_ascii_hexdigit())
        {
            at += literal(rest, c);
        } else {
            at += c.len_utf8();
        }
    }
    out
}

/// How long the literal in quotes `quote` that `text` starts with is: to
/// the end of its line, if it is not closed.
fn literal(text: &str, quote: char) -> usize {
    let mut escaped = false;
    for (at, c) in text.char_indices().skip(1) {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '\n' => return at,
            c if c == quote => return at + 1,
            _ => {}
        }
    }
    text.len()
}
