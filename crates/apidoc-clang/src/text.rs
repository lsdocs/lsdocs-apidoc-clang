//! Declarations as written, and the references in Doxygen comments.

use crate::marks::{bare, naming};
use clang::Entity;
use clang::source::SourceRange;
use clang::token::TokenKind;
use lsdocs_apidoc::docstring::{closes, fence, leaves_item, list_content};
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

/// Where `entity` is written. libclang's range starts in the definition of
/// a macro that starts the declaration (`API int f(void)`).
pub(crate) fn written<'tu>(entity: &Entity<'tu>) -> Option<SourceRange<'tu>> {
    let range = entity.get_range()?;
    let start = range.get_start();
    let used = start.get_expansion_location();
    if start.get_spelling_location() == used {
        return Some(range);
    }
    let end = range.get_end().get_expansion_location();
    let from = used.file?.get_offset_location(used.offset);
    let to = end.file?.get_offset_location(end.offset);
    Some(SourceRange::new(from, to))
}

/// An entity's declaration as the source writes it, from its first token
/// to where `stop` says, whitespace and comments collapsed; a `template
/// <...>` head on a line of its own.
pub(crate) fn declaration(entity: &Entity, stop: Stop) -> Option<String> {
    let tokens = written(entity)?.tokenize();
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

/// What starts the lines of a block comment after its first.
#[derive(Debug, Clone, Copy)]
enum Margin {
    /// A `*` marker, first at this column.
    Star(usize),
    /// This much indentation: the lines have no marker, and a `*` is text.
    Indent(usize),
}

impl Margin {
    /// The margin of `lines`, without the `*/`. The first with text tells
    /// whether they have markers (`** bold **` is text, a rule of stars
    /// tells nothing).
    fn of<'a>(lines: impl Iterator<Item = &'a str> + Clone) -> Self {
        let first = lines
            .clone()
            .map(|l| (indent(l), l.trim()))
            .find(|(_, l)| l.len() < 2 && !l.is_empty() || l.contains(|c| c != '*'));
        match first {
            Some((at, l)) if l.starts_with('*') && !l.starts_with("**") => Self::Star(at),
            _ => Self::Indent(
                lines
                    .filter(|l| !l.trim().is_empty())
                    .map(indent)
                    .min()
                    .unwrap_or(0),
            ),
        }
    }
}

/// `line` without the `*/` that closes a comment, more stars before it
/// (`**/`) included.
fn unclosed(line: &str) -> &str {
    let Some(text) = line.strip_suffix("*/") else {
        return line;
    };
    let rest = text.trim_end_matches('*');
    if rest.is_empty() || rest.ends_with(char::is_whitespace) {
        rest.trim_end()
    } else {
        text.trim_end()
    }
}

/// How many bytes of spaces and tabs `line` starts with.
fn indent(line: &str) -> usize {
    line.len() - line.trim_start_matches([' ', '\t']).len()
}

/// A line of a comment without its markers, and where it starts.
pub(crate) type Line<'a> = (usize, &'a str);

/// The lines of each comment in `raw` (a block, or a run of `//` lines)
/// without their markers (`/**`, `*/`, leading `*`, `///`, `//!`, `///<`),
/// and where each starts in `raw`.
pub(crate) fn comments(raw: &str) -> Vec<Vec<Line<'_>>> {
    let mut at = 0;
    let lines: Vec<(usize, &str)> = raw
        .split('\n')
        .map(|line| {
            let start = at;
            at += line.len() + 1;
            (start, line.trim_end())
        })
        .collect();
    let mut out: Vec<Vec<Line<'_>>> = Vec::new();
    // Whether the last comment is of `//` lines, which more may join.
    let mut run = false;
    let mut next = 0;
    while let Some(&(at, line)) = lines.get(next) {
        next += 1;
        let text = line.trim_start();
        let from = line.len() - text.len();
        let marker = |markers: &[&str]| {
            markers
                .iter()
                .find(|m| text.starts_with(**m))
                .map(|m| from + m.len())
        };
        if !text.starts_with("/*") {
            let skip = marker(&["///<", "//!<", "///", "//!", "//"]).unwrap_or(from);
            let is_run = text.starts_with("//");
            if !(run && is_run) {
                out.push(Vec::new());
            }
            run = is_run;
            if let Some(comment) = out.last_mut() {
                comment.push((at + skip, &line[skip..]));
            }
            continue;
        }
        run = false;
        let mut block = Vec::new();
        // The lines of the block: to the one with the `*/`.
        let first = next - 1;
        if !text[2..].contains("*/") {
            next = lines[next..]
                .iter()
                .position(|(_, l)| l.contains("*/"))
                .map_or(lines.len(), |end| next + end + 1);
        }
        let margin = Margin::of(lines[first + 1..next].iter().map(|(_, l)| unclosed(l)));
        let mut skip = marker(&["/**<", "/*!<", "/**", "/*!", "/*"]).unwrap_or(from);
        for (i, &(at, line)) in lines[first..next].iter().enumerate() {
            let end = unclosed(line).len();
            if i > 0 {
                let indent = indent(&line[..end]);
                let text = &line[indent..end.max(indent)];
                skip = match margin {
                    Margin::Star(_) if text.starts_with('*') && !text.starts_with("**") => {
                        indent + 1
                    }
                    Margin::Star(column) => indent.min(column + 1),
                    Margin::Indent(margin) => indent.min(margin),
                };
            } else if let Margin::Indent(_) = margin {
                // Its text is not in the others' columns.
                skip += indent(line.get(skip..end).unwrap_or_default());
            }
            let skip = skip.min(end);
            block.push((at + skip, &line[skip..end]));
        }
        out.push(block);
    }
    out
}

/// The comments of a declaration.
#[derive(Debug, Default)]
struct Own<'a> {
    /// Their lines, and whether each is internal.
    lines: Vec<(Line<'a>, bool)>,
    /// Whether `\internal` starts a line of them.
    internal: bool,
    /// Whether `\private` starts a line of them.
    private: bool,
    /// How many `\cond` are open around the next line.
    conds: usize,
    /// How many parentheses of a `\fn` are open around the next line.
    declaring: usize,
}

impl<'a> Own<'a> {
    /// The comments in `raw` that are the documentation of what is below
    /// them. libclang joins comments with nothing between them, and one
    /// may document something else: a file, a group ([`ELSEWHERE`]), or an
    /// item it names (`\fn`) that is not `name`, if that is known.
    fn read(raw: &'a str, name: Option<&str>) -> Self {
        let mut own = Self::default();
        for lines in comments(raw) {
            let elsewhere = |line: &str| {
                command(line.trim_start()).is_some_and(|name| ELSEWHERE.contains(&name))
            };
            let mut code = Code::default();
            let mut names = lines
                .iter()
                .filter(|(_, l)| !code.holds(l))
                .filter_map(|(_, l)| naming(l)?.1.pop())
                .peekable();
            let of_other =
                names.peek().is_some() && name.is_some_and(|name| !names.any(|n| n == bare(name)));
            let mut code = Code::default();
            if !of_other && !lines.iter().any(|(_, l)| !code.holds(l) && elsewhere(l)) {
                own.add(lines);
            }
        }
        own
    }

    /// Adds the lines of one comment: `\internal` ends with it.
    fn add(&mut self, lines: Vec<Line<'a>>) {
        let mut code = Code::default();
        let mut internal = false;
        self.declaring = 0;
        for line in lines {
            self.add_line(line, &mut code, &mut internal);
        }
    }

    fn add_line(&mut self, (mut at, mut line): Line<'a>, code: &mut Code, internal: &mut bool) {
        let still_open = |before: usize, line: &str| {
            (before + line.matches('(').count()).saturating_sub(line.matches(')').count())
        };
        if self.declaring > 0 {
            // The rest of its parameters; a blank line ends it at the latest.
            self.declaring = still_open(self.declaring, line);
            if line.trim().is_empty() {
                self.declaring = 0;
            }
            return;
        }
        // The commands it starts with, which code may follow.
        while !code.around(line) {
            let start = indent(line);
            let Some(name) = command(&line[start..]) else {
                break;
            };
            match name {
                "private" => self.private = true,
                "internal" if !*internal => {
                    self.internal = true;
                    *internal = true;
                }
                "endinternal" if *internal => *internal = false,
                // A label may follow; the text does not.
                "cond" => {
                    self.conds += 1;
                    return;
                }
                "endcond" => {
                    if self.conds == 0 {
                        // It started before these comments.
                        self.lines.clear();
                        (self.internal, self.private) = (false, false);
                    }
                    self.conds = self.conds.saturating_sub(1);
                    let end = start + 1 + name.len();
                    if line[end..].trim().is_empty() {
                        return;
                    }
                }
                _ => break,
            }
            let end = start + 1 + name.len();
            (at, line) = (at + end, &line[end..]);
        }
        let around = code.around(line);
        if code.holds(line) {
            // Internal text may start or end after the code on its line.
            if around
                && !code.open()
                && let Some(end) = ["endcode", "endverbatim"]
                    .iter()
                    .find_map(|c| Some(find_command(line, c)? + 1 + c.len()))
                && ["internal", "endinternal"]
                    .iter()
                    .any(|c| find_command(&line[end..], c).is_some())
            {
                self.push((at, &line[..end]), *internal);
                self.add_line((at + end, &line[end..]), code, internal);
                return;
            }
            self.push((at, line), *internal);
            return;
        }
        // The braces around a group's members.
        let text = line.trim();
        if text.starts_with("@{") || text.starts_with("@}") || matches!(text, "\\{" | "\\}") {
            return;
        }
        // What the comment is of.
        if naming(line).is_some() {
            self.declaring = still_open(0, line);
            return;
        }
        // A group tag is about the item, wherever it is.
        if matches!(command(line.trim_start()), Some("ingroup" | "group")) {
            self.push((at, line), false);
            return;
        }
        let mut split = false;
        loop {
            let name = if *internal { "endinternal" } else { "internal" };
            let Some(found) = find_command(line, name) else {
                if !(split && line.trim().is_empty()) {
                    self.push((at, line), *internal);
                }
                break;
            };
            self.push((at, line[..found].trim_end()), *internal);
            split = true;
            *internal = !*internal;
            let end = found + 1 + name.len();
            (at, line) = (at + end, &line[end..]);
        }
    }

    /// Adds a line, unless a `\cond` hides it.
    fn push(&mut self, line: Line<'a>, internal: bool) {
        if self.conds == 0 {
            self.lines.push((line, internal));
        }
    }

    /// The lines to show, with the internal ones if `internal`.
    fn shown(self, internal: bool) -> Vec<Line<'a>> {
        self.lines
            .into_iter()
            .filter(|&(_, is_internal)| internal || !is_internal)
            .map(|(line, _)| line)
            .collect()
    }
}

/// Whether the comment `raw` makes its declaration `name` private: by a line
/// starting with `\private`, or with `\internal` if there is no text
/// before or none after it, which then is about the declaration itself.
pub(crate) fn is_private(raw: &str, name: Option<&str>) -> bool {
    let own = Own::read(raw, name);
    let says = |internal: bool| {
        own.lines.iter().any(|((_, line), of)| {
            let text = line.trim_start();
            *of == internal
                && !text.is_empty()
                && !command(text).is_some_and(|name| NO_PROSE.contains(&name))
        })
    };
    own.private || own.internal && !(says(false) && says(true))
}

/// The commands whose comment documents what they name: a file, a page, a
/// group.
const ELSEWHERE: [&str; 8] = [
    "file",
    "dir",
    "mainpage",
    "page",
    "defgroup",
    "addtogroup",
    "weakgroup",
    "name",
];

/// The commands that start a line saying nothing of the item: its groups.
/// Those naming it ([`naming`]) are left out already.
const NO_PROSE: [&str; 3] = ["ingroup", "group", "headerfile"];

/// Where the command `name` is in `line`: a word of its own, not in
/// inline code.
fn find_command(line: &str, name: &str) -> Option<usize> {
    let mut at = 0;
    while let Some(found) = line[at..].find(['`', '\\', '@']) {
        let start = at + found;
        let rest = &line[start..];
        let ticks = rest.len() - rest.trim_start_matches('`').len();
        if ticks > 0 {
            at = start + ticks;
            // To the next run of as many; without one they are text.
            let mut from = at;
            while let Some(next) = line[from..].find('`') {
                let run = &line[from + next..];
                let len = run.len() - run.trim_start_matches('`').len();
                from += next + len;
                if len == ticks {
                    at = from;
                    break;
                }
            }
            continue;
        }
        if command(rest) == Some(name)
            && (start == 0 || line[..start].ends_with(char::is_whitespace))
        {
            return Some(start);
        }
        at = start + 1;
    }
    None
}

/// The comment `raw` without its markers (see [`comments`]), dedented.
#[cfg(test)]
fn strip(raw: &str) -> String {
    let lines: Vec<Line<'_>> = comments(raw).into_iter().flatten().collect();
    dedent(&lines)
}

/// The comment `raw` of the declaration `name` (see [`Own`]) without its
/// markers, dedented, with its internal text if `internal`.
pub(crate) fn strip_own(raw: &str, name: Option<&str>, internal: bool) -> String {
    dedent(&Own::read(raw, name).shown(internal))
}

/// `lines` joined, without the indentation all share and blank lines
/// around them.
fn dedent(mut lines: &[Line<'_>]) -> String {
    while let [(_, first), rest @ ..] = lines
        && first.trim().is_empty()
    {
        lines = rest;
    }
    while let [rest @ .., (_, last)] = lines
        && last.trim().is_empty()
    {
        lines = rest;
    }
    let margin = lines
        .iter()
        .filter(|(_, l)| !l.trim().is_empty())
        .map(|(_, l)| indent(l))
        .min()
        .unwrap_or(0);
    lines
        .iter()
        .map(|(_, l)| l.get(margin..).unwrap_or_default())
        .collect::<Vec<_>>()
        .join("\n")
}

/// A doc comment's text with Doxygen's references taken out: each is a
/// placeholder in `docs` and a node in `nodes`.
#[derive(Debug, Default)]
pub(crate) struct Converted {
    /// The text, a token where a reference was.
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

/// Doxygen's references in a stripped comment taken out as nodes (see
/// [`Converted`]): `\ref name` (or `\ref name "title"`),
/// `\link name text \endlink` and `#name`,
/// each a [`DocNode::Role`] of `domain`. Everything else stays: sections
/// (`\param`, `@return`, ...) are the docstring parser's, and markup
/// (`\c`, `\code`) the markup parser's. Code is left as written: in
/// backticks, fences, `\code` and `\verbatim`.
pub(crate) fn convert(text: &str, domain: &str) -> Converted {
    let mut b = Builder {
        domain,
        out: Converted::default(),
    };
    let mut code = Code::default();
    let mut at = 0;
    // Up to where nothing closes a link that is open.
    let mut open_to = 0;
    while let Some(rest) = text.get(at..) {
        if at > 0 {
            b.out.docs.push('\n');
        }
        let line = rest.split('\n').next().unwrap_or_default();
        let len = if code.holds(line) {
            b.plain(line, at);
            line.len()
        } else {
            let len = if at < open_to {
                line.len()
            } else {
                match with_links(rest) {
                    Ok(len) => len,
                    Err(searched) => {
                        open_to = at + searched;
                        line.len()
                    }
                }
            };
            b.inline(&rest[..len], at);
            len
        };
        at += len + 1;
    }
    b.out
}

/// How long the first line of `text` is, with the lines the text of a
/// `\link` in it goes on over. If nothing closes it, how long the paragraph
/// is, as an error.
fn with_links(text: &str) -> Result<usize, usize> {
    let mut open = false;
    let mut end = 0;
    for (i, line) in text.split('\n').enumerate() {
        let is_text = |c| matches!(c, "endlink" | "c" | "p" | "b" | "e" | "em" | "a" | "link");
        // Its text ends with the paragraph.
        if i > 0
            && (line.trim().is_empty()
                || command(line.trim_start()).is_some_and(|c| !is_text(c))
                || Code::default().holds(line))
        {
            break;
        }
        end += line.len() + usize::from(i > 0);
        let mut rest = line;
        loop {
            let next = find_command(rest, "link");
            let close = end_of_link(rest).filter(|_| open);
            match (next, close) {
                (Some(next), None) => {
                    open = true;
                    rest = &rest[next + 1..];
                }
                (next, Some(close)) if next.is_none_or(|next| close < next) => {
                    open = false;
                    rest = &rest[close + 1..];
                }
                // Another link starts first.
                (Some(next), Some(_)) => rest = &rest[next + 1..],
                _ => break,
            }
        }
        if !open {
            return Ok(end);
        }
    }
    Err(end)
}

/// Where the first `\endlink` is in `text`, which may follow a word
/// directly.
fn end_of_link(text: &str) -> Option<usize> {
    text.match_indices(['\\', '@'])
        .map(|(at, _)| at)
        .find(|&at| command(&text[at..]) == Some("endlink"))
}

/// What closes a code block.
#[derive(Debug, Clone, Copy)]
enum CodeEnd {
    /// A fence such as this.
    Fence((char, usize)),
    /// This command, anywhere in a line.
    Command(&'static str),
}

/// Finds the lines that are code, read in order.
#[derive(Debug, Default)]
pub(crate) struct Code {
    /// The end of the block around the next line, and where the content of
    /// the list item it started begins.
    open: Option<(CodeEnd, usize)>,
}

impl Code {
    /// Whether `line`, the next one, is in a code block opened before it.
    fn around(&self, line: &str) -> bool {
        self.open.is_some_and(|(_, item)| !leaves_item(item, line))
    }

    /// Whether a code block is open.
    fn open(&self) -> bool {
        self.open.is_some()
    }

    /// Whether `line`, the next one, is in a code block, or opens or
    /// closes one.
    pub fn holds(&mut self, line: &str) -> bool {
        if self.open.is_some_and(|(_, item)| leaves_item(item, line)) {
            self.open = None;
        }
        if let Some((end, _)) = self.open {
            let closed = match end {
                CodeEnd::Fence(open) => closes(open, line.trim_start()),
                CodeEnd::Command(name) => has_command(line, name),
            };
            if closed {
                self.open = None;
            }
            return true;
        }
        // A block may start after a list marker, or after a section tag.
        let item = item_content(line);
        let mut content = line[item..].trim_start();
        if code_end(content).is_none()
            && command(content).is_some()
            && let Some((_, rest)) = content.split_once(char::is_whitespace)
        {
            content = rest.trim_start();
        }
        let Some(end) = code_end(content) else {
            return false;
        };
        if !matches!(end, CodeEnd::Command(name) if has_command(content, name)) {
            self.open = Some((end, item));
        }
        true
    }
}

/// [`list_content`], for Doxygen's `-#` items too.
fn item_content(line: &str) -> usize {
    let at = list_content(line);
    let rest = line[at..].trim_start();
    match rest.strip_prefix("-#") {
        Some(text) if text.starts_with(char::is_whitespace) => line.len() - text.len(),
        _ => at,
    }
}

/// The end of the code block `content` opens.
fn code_end(content: &str) -> Option<CodeEnd> {
    match command(content) {
        Some("code") => Some(CodeEnd::Command("endcode")),
        Some("verbatim") => Some(CodeEnd::Command("endverbatim")),
        _ => fence(content).map(CodeEnd::Fence),
    }
}

/// The name of the command `text` starts with (`\name`, `@name`).
pub(crate) fn command(text: &str) -> Option<&str> {
    let rest = text.strip_prefix(['\\', '@'])?;
    let end = rest
        .find(|c: char| !(c.is_alphanumeric() || c == '_'))
        .unwrap_or(rest.len());
    Some(&rest[..end])
}

/// Whether the command `name` is in `line`.
fn has_command(line: &str, name: &str) -> bool {
    line.match_indices(['\\', '@'])
        .any(|(at, _)| command(&line[at..]) == Some(name))
}

/// What [`convert`] builds.
struct Builder<'a> {
    domain: &'a str,
    out: Converted,
}

impl Builder<'_> {
    /// Text taken as it is from the stripped comment at `stripped`.
    fn plain(&mut self, text: &str, stripped: usize) {
        if let Some((line, rest)) = text.split_once('\n') {
            // Each line has its own place in the source.
            self.plain(line, stripped);
            self.out.docs.push('\n');
            self.plain(rest, stripped + line.len() + 1);
            return;
        }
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

    /// The text of a line (or more, see [`with_links`]), with the references
    /// in it made nodes.
    fn inline(&mut self, line: &str, line_at: usize) {
        let mut words: Vec<(usize, &str)> = Vec::new();
        let mut at = 0;
        for word in line.split([' ', '\n']) {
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
            (Some("ref"), Some(&(at, arg))) => {
                let (name, _) = split_punct(arg);
                if name.is_empty() {
                    return None;
                }
                let end = at + name.len();
                // `\ref name "title"`.
                if let Some(quoted) = line[end..].strip_prefix(" \"")
                    && let Some((title, _)) = quoted.split_once('"')
                    && !title.trim().is_empty()
                    && !title.contains('\n')
                {
                    let used = 2 + title.split(' ').count();
                    let end = end + title.len() + 3;
                    let title = Some(title.trim().to_owned());
                    return Some((end, reference(without_parameters(name), title), used));
                }
                let target = without_parameters(name);
                let title = (target != name).then(|| name.to_owned());
                Some((end, reference(target, title), 2))
            }
            (Some("link"), Some(&(at, target))) => {
                // The text runs to `\endlink`, before another link.
                let close = at + end_of_link(&line[at..])?;
                if find_command(&line[at..close], "link").is_some() {
                    return None;
                }
                let target = &line[at..close.min(at + target.len())];
                if target.is_empty() {
                    return None;
                }
                let title: Vec<&str> = line[at + target.len()..close].split_whitespace().collect();
                let title = (!title.is_empty()).then(|| title.join(" "));
                let end = close + "\\endlink".len();
                let used = words[i..].iter().take_while(|(at, _)| *at < end).count();
                Some((end, reference(target, title), used))
            }
            _ => {
                let name = word.strip_prefix('#')?;
                if !name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') {
                    return None;
                }
                let (name, _) = split_punct(name);
                // `#move(Vec, bool)`: its parameters are text after it.
                let name = match name.split_once('(') {
                    Some((before, inside)) if !inside.contains(')') => before,
                    _ => name,
                };
                Some((start + 1 + name.len(), reference(name, None), 1))
            }
        }
    }
}

/// The name `name` without the parameters of an overload (`f(int)`).
fn without_parameters(name: &str) -> &str {
    if name.ends_with("()") || !name.ends_with(')') {
        return name;
    }
    let from = name.find("operator()").map_or(0, |at| at + 10);
    name[from..].find('(').map_or(name, |at| &name[..from + at])
}

/// A word without its trailing punctuation, and that punctuation.
fn split_punct(word: &str) -> (&str, &str) {
    let base = word.trim_end_matches(['.', ',', ';', ':', '!', '?']);
    // `name()` keeps its parentheses; a closing one of a parenthesis
    // around it does not.
    let mut end = base.len();
    let count = |text: &str, c| text.matches(c).count();
    while word[..end].ends_with(')') && count(&word[..end], ')') > count(&word[..end], '(') {
        end -= 1;
    }
    (&word[..end], &word[end..])
}

/// The doc comment just above line `line` (from 1) of `source`: a block
/// comment (`/**`, `/*!`) ending on the line before, or a run of `///` or
/// `//!` lines. With it, the number of its first line. libclang does not
/// attach comments to macros.
pub(crate) fn comment_above(source: &str, line: u32) -> Option<(String, u32)> {
    let lines: Vec<&str> = source.lines().collect();
    let mut i = (line as usize).checked_sub(2)?;
    let last = lines.get(i)?.trim();
    if last.ends_with("*/") {
        let end = i;
        loop {
            let l = lines.get(i)?.trim_start();
            if i < end && l.contains("*/") {
                // The last line's is the comment of a declaration on it.
                return None;
            }
            if l.starts_with("/**") || l.starts_with("/*!") {
                return Some((lines[i..=end].join("\n"), u32::try_from(i + 1).ok()?));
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
    Some((lines[i..=end].join("\n"), u32::try_from(i + 1).ok()?))
}

/// The file's documentation: the doc comment holding `@file` (or
/// `\file`), without that line.
pub(crate) fn file_comment(source: &str, internal: bool) -> Option<String> {
    let lines: Vec<&str> = source.lines().collect();
    let at = lines
        .iter()
        .position(|l| is_file_line(l.trim_start().trim_start_matches(['/', '*', '!'])))?;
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
    let block = block.join("\n");
    let mut lines: Vec<Line<'_>> = comments(&block).into_iter().flatten().collect();
    lines.remove(lines.iter().position(|(_, l)| is_file_line(l))?);
    let mut own = Own::default();
    own.add(lines);
    let text = dedent(&own.shown(internal));
    (!text.is_empty()).then_some(text)
}

/// Whether `line`, without comment markers, is a `@file` command.
fn is_file_line(line: &str) -> bool {
    matches!(line.split_whitespace().next(), Some("@file" | "\\file"))
}

/// Where each line of `docs`, the doc comment of `name` after [`strip_own`],
/// starts in the comment at `from..to` of `source`. Each line must be, in
/// order, the stripped content of a comment line there; empty otherwise:
/// the text isn't the source's.
pub(crate) fn place(
    source: &str,
    (from, to): (usize, usize),
    name: Option<&str>,
    docs: &str,
    internal: bool,
) -> Vec<u32> {
    let Some(region) = source.get(from..to) else {
        return Vec::new();
    };
    let mut lines = Own::read(region, name).shown(internal).into_iter();
    let mut out = Vec::new();
    for want in docs.lines() {
        let Some((at, line)) = lines.find(|(_, l)| l.trim() == want.trim()) else {
            return Vec::new();
        };
        let Ok(offset) = u32::try_from(from + at + line.len() - line.trim_start().len()) else {
            return Vec::new();
        };
        out.push(offset);
    }
    out
}

/// Where each run of `converted.docs` comes from in the comment of `name` at
/// `range` of `source`, whose stripped text is `stripped`: a run taken
/// as it is maps byte for byte, and a token to the whole construct it
/// replaced. Empty when the comment's lines cannot be found in `source`
/// (see [`place`]).
pub(crate) fn map(
    source: &str,
    range: (usize, usize),
    name: Option<&str>,
    stripped: &str,
    internal: bool,
    converted: &Converted,
) -> Vec<DocSpan> {
    let placed = place(source, range, name, stripped, internal);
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
        let found = place(
            source,
            (0, source.len()),
            None,
            "Options:\n* fast\n* *",
            false,
        );
        assert_eq!(found, [7, 19, 29]);
        assert_eq!(&source[19..25], "* fast");
        // A rule of stars: `find` would match the marker's `*` first.
        assert_eq!(&source[29..32], "* *");
    }

    #[test]
    fn indentation_is_kept_without_stars() {
        for (raw, expected) in [
            // The first line's text is not the others' margin.
            (
                "/** Sums:\n        - one\n          - two\n\n        \\code\n        if (a) {\n            b(); // c\n        // d\n        }\n        \\endcode */",
                "Sums:\n- one\n  - two\n\n\\code\nif (a) {\n    b(); // c\n// d\n}\n\\endcode",
            ),
            // Its stars are the text's.
            (
                "/*!\n  Sums:\n  * one\n    * two\n  **Bold**\n*/",
                "Sums:\n* one\n  * two\n**Bold**",
            ),
            ("/*!\n  **Bold**\n  * one\n*/", "**Bold**\n* one"),
            // With stars, a line that lacks one is placed by its column.
            (
                "/**\n * Sums:\n   \\code\n     x\n   \\endcode\n */",
                "Sums:\n\\code\n  x\n\\endcode",
            ),
            ("/** One.\n * Two.\n *   - a\n */", "One.\nTwo.\n  - a"),
            ("/**\r\n  One.\r\n    two\r\n*/", "One.\n  two"),
            // More stars may close it.
            ("/**\n    One.\n\n    Two.\n**/", "One.\n\nTwo."),
            ("/**\n * One.\n **/", "One."),
            ("/**\n ** One.\n ***/", "** One."),
            ("/** One. **/", "One."),
            ("/** One **two***/", "One **two**"),
        ] {
            let stripped = strip(raw);
            assert_eq!(stripped, expected);
            // Every line is found where it is.
            let source = format!("int a;\n{raw}\nint b;");
            let placed = place(&source, (7, 7 + raw.len()), None, &stripped, false);
            assert_eq!(placed.len(), stripped.lines().count(), "{raw}");
            for (line, at) in stripped.lines().zip(placed) {
                assert!(source[at as usize..].starts_with(line.trim_start()));
            }
        }
        assert_eq!(
            file_comment("/** @file\n   Sums:\n     x\n*/\nint y;\n", false).as_deref(),
            Some("Sums:\n  x")
        );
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
            "Use \\c foo and @ref Baz. (see \\ref g)\nSee #VEC_MAX or `#x`.\n@param x - The x.",
            "c",
        );
        let t = placeholder;
        assert_eq!(
            converted.docs,
            format!(
                "Use \\c foo and {}. (see {})\nSee {} or `#x`.\n@param x - The x.",
                t(0),
                t(1),
                t(2)
            )
        );
        assert_eq!(converted.nodes[0].original, "@ref Baz");
        assert_eq!(converted.nodes[2].original, "#VEC_MAX");
        let source = "int a;\n/** Doc\n * more. */\n#define X 1\n/// One\n/// two\n#define Y 2\n";
        assert_eq!(
            comment_above(source, 4),
            Some(("/** Doc\n * more. */".to_owned(), 2))
        );
        assert_eq!(
            comment_above(source, 7),
            Some(("/// One\n/// two".to_owned(), 5))
        );
        assert_eq!(comment_above(source, 1), None);
        assert_eq!(
            file_comment("/**\n * @file\n * The file.\n */\nint x;\n", false).as_deref(),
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
