//! What the comments of a header say of other lines than the declaration
//! below them: what a comment documents by name (`\fn`), the lines to leave
//! out (`\cond`), and those in a group (`@{`).

use lsdocs_apidoc::index::{end_of_arguments, split_name};
use lsdocs_apidoc::{Item, ItemKind};

use crate::obj_c;
use crate::overloads::Written;
use crate::text::{self, Code, command};

/// The commands that name the item their comment is for.
pub(crate) const NAMING: [&str; 13] = [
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
    "protocol",
    "category",
    "property",
];

/// The name of a declaration as comments write it: libclang names the
/// constructor of a template `Vec<T>`.
pub(crate) fn bare(name: &str) -> &str {
    if name.starts_with("operator") || !name.ends_with('>') {
        return name;
    }
    name.split('<').next().unwrap_or(name)
}

/// Whether a comment that names `written` may be that of the declaration
/// `name`: `Vec` names `Vec<bool>` above it, but `Vec<bool>` not `Vec`.
pub(crate) fn may_name(written: &str, name: &str) -> bool {
    written == name || written == bare(name)
}

/// What a header's comments say of its lines.
#[derive(Debug, Clone, Default)]
pub(crate) struct Marks {
    /// The lines between `\cond` and `\endcond`, first and last.
    hidden: Vec<(u32, u32)>,
    /// The lines between `@{` and `@}`, and the groups they are in.
    groups: Vec<((u32, u32), Vec<String>)>,
    /// The comments that name what they document.
    pub named: Vec<Named>,
    /// The comments that define a group.
    pub defined: Vec<Defined>,
}

/// A comment that defines a group.
#[derive(Debug, Clone)]
pub(crate) struct Defined {
    pub name: String,
    /// Which of those of its comment it is, from 0.
    pub nth: usize,
    /// Where the comment is in the header.
    pub range: (usize, usize),
    /// The line of the command, from 1.
    pub line: u32,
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
    /// The parameters it is named with, for a function.
    pub parameters: Option<Written>,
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
        // `\fn +[Shape count]` is not `-[Shape count]`.
        let sign = self.written.split_whitespace().nth(1);
        let is_other = match sign.and_then(|s| s.chars().next()) {
            Some('+') => item.kind == ItemKind::Method,
            Some('-') => item.kind == ItemKind::Function,
            _ => false,
        };
        match self.command {
            "fn" => item.kind.is_callable() && !is_other,
            "class" | "struct" | "union" => record,
            "enum" => item.kind == ItemKind::Enum,
            "namespace" => item.kind == ItemKind::Namespace,
            "protocol" => item.kind == ItemKind::Interface,
            "category" => item.construct.as_deref() == Some("category"),
            "var" | "property" => !item.kind.is_callable() && !record,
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
    if let Some(path) = obj_c::named(rest, *name == "fn") {
        return Some((name, split_name(&path)));
    }
    // `Shape (Area)`.
    if *name == "category"
        && let Some((class, rest)) = rest.split_once('(')
        && let Some((category, _)) = rest.split_once(')')
    {
        let path = format!("{}({})", class.trim(), category.trim());
        return Some((name, vec![path]));
    }
    let path = match *name {
        "fn" | "var" | "def" | "typedef" | "property" => {
            let path = declared(rest);
            let last = matches!(*name, "var" | "property");
            with_arguments(rest, &path, last).unwrap_or(path)
        }
        _ => {
            // `\enum class Color`.
            let keyword = ["class", "struct"].into_iter().find_map(|word| {
                let rest = rest.strip_prefix(word)?;
                let name = rest.trim_start();
                (name.len() < rest.len() && !name.is_empty()).then_some(name)
            });
            first_name(keyword.unwrap_or(rest)).to_owned()
        }
    };
    Some((name, split_name(&path)))
}

/// The name `text` starts with, up to a space that is not in its arguments:
/// `Map<K, V>` of `Map<K, V> map.h`.
fn first_name(text: &str) -> &str {
    let mut at = 0;
    while let Some(c) = text[at..].chars().next() {
        match c {
            c if c.is_whitespace() => break,
            '<' => match end_of_arguments(&text[at..]) {
                Some(end) => at += end,
                None => break,
            },
            c => at += c.len_utf8(),
        }
    }
    &text[..at]
}

/// The qualified `name`, which the declaration `text` declares, with the
/// arguments its scopes have there, and those of its last part if `last`:
/// `Vec::push` in `void Vec<bool>::push(bool)` is `Vec<bool>::push`.
fn with_arguments(text: &str, name: &str, last: bool) -> Option<String> {
    let parts: Vec<&str> = name.split("::").filter(|p| !p.is_empty()).collect();
    let (first, others) = parts.split_first()?;
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    text.match_indices(first).find_map(|(at, _)| {
        if text[..at].ends_with(|c| is_word(c) || c == ':') {
            return None;
        }
        let mut out = (*first).to_owned();
        let mut rest = &text[at + first.len()..];
        for part in others.iter().map(Some).chain([None]) {
            if rest.starts_with('<')
                && (part.is_some() || last)
                && let Some(end) = end_of_arguments(rest)
            {
                out.push_str(&rest[..end]);
                rest = &rest[end..];
            }
            let Some(part) = part else {
                break;
            };
            rest = rest.strip_prefix("::")?.strip_prefix(part)?;
            out.push_str("::");
            out.push_str(part);
        }
        (!rest.starts_with(is_word)).then_some(out)
    })
}

/// What may stand before a macro that takes arguments, or an attribute.
const SPECIFIERS: [&str; 9] = [
    "static",
    "extern",
    "inline",
    "virtual",
    "explicit",
    "constexpr",
    "friend",
    "typedef",
    "const",
];

/// The attributes written as calls.
const ATTRIBUTES: [&str; 3] = ["__attribute__", "__declspec", "alignas"];

/// The qualified name the declaration `text` declares.
fn declared(text: &str) -> String {
    if let Some(at) = operator(text) {
        return operator_name(text, at);
    }
    let mut text = without_arguments(text);
    // `[[nodiscard]]`.
    while let Some((before, rest)) = text.split_once("[[")
        && let Some((_, after)) = rest.split_once("]]")
    {
        text = format!("{before} {after}");
    }
    let mut rest = text.as_str();
    loop {
        let Some(open) = rest.find('(').filter(|&at| at < end_of_name(rest)) else {
            return last_word(&rest[..end_of_name(rest)]).to_owned();
        };
        let close = closing(rest, open);
        let inside = rest[open + 1..close].trim();
        // `void (*name)(int)`, `int (S::*name)`, `void (*f(int))(char)`.
        if inside.starts_with(['*', '&', '^']) || inside.contains("::*") {
            let name = inside.rsplit("::*").next().unwrap_or(inside);
            return last_word(&name[..end_of_name(name)]).to_owned();
        }
        let before = rest[..open].trim_end();
        let name = last_word(before);
        let after = rest.get(close + 1..).unwrap_or_default().trim_start();
        let is_specifier = |word: &str| SPECIFIERS.contains(&word);
        let is_macro = ATTRIBUTES.contains(&name)
            || before
                .strip_suffix(name)
                .is_some_and(|b| b.split_whitespace().all(is_specifier));
        let more = after.starts_with(|c: char| c.is_alphabetic() || matches!(c, '_' | '~' | ':'));
        let trailing = after
            .split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .next()
            .is_some_and(|word| {
                matches!(
                    word,
                    "const" | "volatile" | "noexcept" | "override" | "final" | "requires" | "throw"
                ) || ATTRIBUTES.contains(&word) && !ATTRIBUTES.contains(&name)
            });
        if is_macro && more && !trailing {
            rest = after;
            continue;
        }
        return name.to_owned();
    }
}

/// Where the name in the declaration `text` ends at the latest: before its
/// parameters, size, value or width.
fn end_of_name(text: &str) -> usize {
    let mut depth = 0i32;
    let bytes = text.as_bytes();
    text.char_indices()
        .find(|&(at, c)| {
            match c {
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }
            let colon =
                c == ':' && bytes.get(at + 1) != Some(&b':') && (at == 0 || bytes[at - 1] != b':');
            depth == 0 && (matches!(c, '[' | '=' | ';' | '{') || colon)
        })
        .map_or(text.len(), |(at, _)| at)
}

/// The end of `text` that is a name: what is after spaces, `*` and `&`.
fn last_word(text: &str) -> &str {
    let text = text.trim_end();
    let text = text.split('(').next().unwrap_or(text).trim_end();
    text.rsplit(|c: char| c.is_whitespace() || matches!(c, '*' | '&' | '^'))
        .next()
        .unwrap_or_default()
}

/// Where the parenthesis at `open` in `text` is closed.
fn closing(text: &str, open: usize) -> usize {
    let mut depth = 0i32;
    text[open..]
        .char_indices()
        .find(|&(_, c)| {
            match c {
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }
            depth == 0
        })
        .map_or(text.len(), |(at, _)| open + at)
}

/// `text` without what is in angle brackets.
fn without_arguments(text: &str) -> String {
    let mut depth = 0usize;
    let mut before = ' ';
    text.chars()
        .filter(|&c| {
            let arrow = c == '>' && before == '-';
            before = c;
            match c {
                '<' => depth += 1,
                '>' if !arrow => {
                    let inside = depth > 0;
                    depth = depth.saturating_sub(1);
                    return !inside;
                }
                _ => {}
            }
            depth == 0
        })
        .collect()
}

/// Where the declaration `text` declares an operator: the word `operator`
/// before any parameters.
fn operator(text: &str) -> Option<usize> {
    const WORD: &str = "operator";
    let of_name = |c: char| c.is_alphanumeric() || c == '_';
    let (at, _) = text.match_indices(WORD).find(|(at, _)| {
        !text[..*at].ends_with(of_name) && !text[at + WORD.len()..].starts_with(of_name)
    })?;
    let opened = text[..at].matches('(').count();
    (opened == text[..at].matches(')').count()).then_some(at)
}

/// The qualified name of the operator at `at` in the declaration `text`,
/// as clang writes it: `V::operator==`, `V::operator bool`.
fn operator_name(text: &str, at: usize) -> String {
    let scope = without_arguments(&text[..at]);
    let scope = if scope.ends_with(char::is_whitespace) {
        ""
    } else {
        last_word(&scope)
    };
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
    format!("{scope}operator{space}{symbol}")
}

/// Whether a formula is open after `line`, if `open` says whether one is
/// before it: `\f$ ... \f$`, `\f[ ... \f]`.
fn formula(line: &str, open: bool) -> bool {
    let mut open = open;
    for (at, _) in line.match_indices(['\\', '@']) {
        let mut next = line[at + 1..].chars();
        if next.next() == Some('f') {
            match next.next() {
                Some('[' | '{' | '(') => open = true,
                Some(']' | '}' | ')') => open = false,
                Some('$') => open = !open,
                _ => {}
            }
        }
    }
    open
}

/// Whether `text`, a line of a comment, has the brace that opens a group.
fn opens(text: &str) -> bool {
    let ends = |brace: &str| {
        text.strip_suffix(brace)
            .is_some_and(|t| t.is_empty() || t.ends_with(char::is_whitespace))
    };
    let groups = matches!(
        command(text),
        Some("defgroup" | "addtogroup" | "weakgroup" | "ingroup" | "name")
    );
    text.starts_with("@{")
        || ends("@{")
        || text == "\\{"
        || groups && ends("\\{")
        || text::group_defined(text).is_some_and(|group| group.opens)
}

/// Whether `text`, a line of a comment, has the brace that closes a group:
/// what it closes may follow.
fn closes(text: &str) -> bool {
    text.starts_with("@}") || text.starts_with("\\}")
}

impl Marks {
    /// Reads the comments of `source`, but not those in `inactive` runs of
    /// it, which the preprocessor leaves out.
    pub fn read(source: &str, inactive: &[(usize, usize)]) -> Self {
        let mut marks = Self::default();
        let starts: Vec<usize> = std::iter::once(0)
            .chain(source.match_indices('\n').map(|(at, _)| at + 1))
            .collect();
        let line_of = |at: usize| {
            u32::try_from(starts.partition_point(|&start| start <= at)).unwrap_or(u32::MAX)
        };
        let mut conds: Vec<u32> = Vec::new();
        let mut open: Vec<(u32, Vec<String>)> = Vec::new();
        for comment in comments(source) {
            let (from, to) = (comment.from, comment.to);
            if inactive.iter().any(|&(a, b)| a <= from && from < b) {
                continue;
            }
            // Code before it on its first line is not after its marks.
            let first = line_of(from);
            let line_start = starts.get(first as usize - 1).copied().unwrap_or(0);
            let after_code = !source[line_start..from].trim().is_empty();
            let starting = |line: u32| line + u32::from(line == first && after_code);
            let ending = |line: u32| line - u32::from(!(line == first && after_code));
            let mut code = Code::default();
            let mut in_formula = false;
            // A group's `\ingroup` is the group's own.
            let mut defined: Vec<String> = Vec::new();
            let mut within: Vec<String> = Vec::new();
            for (at, text) in text::comments(&source[from..to]).into_iter().flatten() {
                if code.holds(text) {
                    continue;
                }
                let text = text.trim();
                let line = line_of(from + at);
                let was_formula = in_formula;
                in_formula = formula(text, was_formula);
                if !was_formula && closes(text) {
                    if let Some((start, groups)) = open.pop() {
                        marks.groups.push(((start, ending(line)), groups));
                    }
                    continue;
                }
                if comment.doc {
                    let words = || text.split_whitespace().skip(1).map(str::to_owned);
                    match command(text) {
                        Some("cond") => conds.push(starting(line)),
                        Some("endcond") => {
                            if let Some(start) = conds.pop() {
                                marks.hidden.push((start, ending(line)));
                            }
                        }
                        Some(name) if text::GROUPS.contains(&name) => {
                            let Some(group) = text::group_defined(text) else {
                                continue;
                            };
                            let nth = defined.len();
                            defined.push(group.name.to_owned());
                            if conds.is_empty() {
                                marks.defined.push(Defined {
                                    name: group.name.to_owned(),
                                    nth,
                                    range: (from, to),
                                    line,
                                });
                            }
                        }
                        Some("ingroup") => {
                            within.extend(words().filter(|w| w != "@{" && w != "\\{"));
                        }
                        _ => {}
                    }
                    if conds.is_empty()
                        && let Some((command, path)) = naming(text)
                        && !path.is_empty()
                    {
                        marks.named.push(Named {
                            written: text.to_owned(),
                            command,
                            parameters: path.last().and_then(|name| Written::read(text, name)),
                            path,
                            range: (from, to),
                            line,
                        });
                    }
                }
                if !was_formula && !in_formula && opens(text) {
                    let within = std::mem::take(&mut within);
                    let defined = std::mem::take(&mut defined);
                    let groups = if defined.is_empty() { within } else { defined };
                    open.push((starting(line), groups));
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

    /// The groups `line` is in: those of the innermost braces around it.
    pub fn groups(&self, line: u32) -> Vec<String> {
        self.groups
            .iter()
            .rev()
            .find(|((a, b), groups)| *a <= line && line <= *b && !groups.is_empty())
            .map(|(_, groups)| groups.clone())
            .unwrap_or_default()
    }

    /// Whether a comment names something `name`.
    pub fn names(&self, name: &str) -> bool {
        self.named
            .iter()
            .any(|n| n.path.last().is_some_and(|last| last == name))
    }
}

/// A comment that may say something of other lines.
struct Comment {
    from: usize,
    to: usize,
    /// Whether it is a doc comment; else it is one of a group's braces
    /// (`/*@}*/`).
    doc: bool,
}

/// The doc comments of `source`, a run of `///` or `//!` lines with nothing
/// between them as one, and the comments that are braces of groups.
fn comments(source: &str) -> Vec<Comment> {
    let mut out: Vec<Comment> = Vec::new();
    // Whether the last one is a run of lines.
    let mut run = false;
    let mut at = 0;
    let is_brace = |text: &str| {
        let text = text.trim_start();
        ["@{", "@}", "\\{", "\\}"]
            .iter()
            .any(|b| text.starts_with(b))
    };
    while let Some(c) = source[at..].chars().next() {
        let rest = &source[at..];
        if let Some(text) = rest.strip_prefix("//") {
            let len = rest.find('\n').unwrap_or(rest.len());
            let to = at + len;
            if text.starts_with(['/', '!']) {
                match out.last_mut() {
                    Some(last) if run && source[last.to..at].trim().is_empty() => last.to = to,
                    _ => out.push(Comment {
                        from: at,
                        to,
                        doc: true,
                    }),
                }
                run = true;
            } else if is_brace(text) {
                out.push(Comment {
                    from: at,
                    to,
                    doc: false,
                });
                run = false;
            }
            at = to;
        } else if let Some(block) = rest.strip_prefix("/*") {
            let to = at + block.find("*/").map_or(rest.len(), |end| end + 4);
            let doc = block.starts_with(['*', '!']);
            if doc || is_brace(block) {
                out.push(Comment { from: at, to, doc });
                run = false;
            }
            at = to;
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
