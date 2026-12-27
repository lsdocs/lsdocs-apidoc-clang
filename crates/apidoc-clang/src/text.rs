//! Declarations as written, and the references in Doxygen comments.

use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap};

use crate::extract::{declares_concept, may_be_concept, path_of};
use crate::macros::Macros;
use crate::marks::{may_name, naming};
use crate::obj_c::is_bracketed;
use clang::source::{File, SourceLocation, SourceRange};
use clang::token::TokenKind;
use clang::{Entity, EntityKind, EntityVisitResult, ObjCAttributes, PrintingPolicyFlag};
use lsdocs_apidoc::docstring::{
    closes, fence, is_name, is_url, leaves_item, list_content, without_parameters,
};
use lsdocs_apidoc::index::{end_of_arguments, split_name};
use lsdocs_apidoc::{DocNode, DocSpan, RecordedNode, Signature, SignatureLink, placeholder};

/// Declarations longer than this put each parameter on its own line.
pub(crate) const MAX_LINE: usize = 100;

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
pub(crate) struct Piece {
    pub text: String,
    pub space: bool,
    /// Where the token starts in the source; 0 for one that is not there.
    pub at: u32,
}

/// Whether what is at `location` comes from a macro. Its spelling location
/// does not tell: before LLVM 18, that is in the file.
pub(crate) fn in_macro(location: &SourceLocation) -> bool {
    let used = location.get_expansion_location();
    used.file
        .is_some_and(|file| file.get_offset_location(used.offset) != *location)
}

/// Where `entity` is written. libclang's range starts in the definition of
/// a macro that starts the declaration (`API int f(void)`), and it has none
/// for a function with an `auto` parameter.
pub(crate) fn written<'tu>(entity: &Entity<'tu>) -> Option<SourceRange<'tu>> {
    written_with(entity, &Macros::default())
}

/// [`written`], up to where it ends if what `macros` stand for is read: only
/// that differs.
fn written_with<'tu>(entity: &Entity<'tu>, macros: &Macros) -> Option<SourceRange<'tu>> {
    let Some(range) = entity.get_range() else {
        return around_name(entity, macros);
    };
    let range = whole_head(entity, range, macros);
    let start = range.get_start();
    if !in_macro(&start) {
        return Some(range);
    }
    let used = start.get_expansion_location();
    let end = range.get_end().get_expansion_location();
    let from = used.file?.get_offset_location(used.offset);
    let to = end.file?.get_offset_location(end.offset);
    Some(SourceRange::new(from, to))
}

/// `range`, where `entity` is written by libclang, with the end of a
/// function's head it leaves out: all after the name if it returns a
/// `decltype`, and in libclang 10 what is after `requires`.
fn whole_head<'tu>(
    entity: &Entity<'tu>,
    range: SourceRange<'tu>,
    macros: &Macros,
) -> SourceRange<'tu> {
    let is_function = matches!(
        entity.get_kind(),
        EntityKind::FunctionDecl
            | EntityKind::FunctionTemplate
            | EntityKind::Method
            | EntityKind::Constructor
            | EntityKind::Destructor
            | EntityKind::ConversionFunction
    );
    let whole = || {
        let end = range.get_end().get_expansion_location();
        let file = end.file?;
        let source = contents(&file)?;
        let after = source.get(end.offset as usize..)?;
        let rest = after_comments(after);
        let word = rest.find(|c| !is_letter(c)).unwrap_or(rest.len());
        let is_condition = macros.is_condition(&rest[..word]);
        if !(is_condition || rest.starts_with('(') || rest.starts_with("->")) {
            return None;
        }
        let end = end_of_function(entity, &source, end.offset, macros)?;
        Some(SourceRange::new(
            range.get_start(),
            file.get_offset_location(end),
        ))
    };
    is_function.then(whole).flatten().unwrap_or(range)
}

/// Where the head of the function `entity` ends, which goes on at `from` in
/// `source`: before what is declared next, if its body or `;` is a macro's.
fn end_of_function(entity: &Entity, source: &str, from: u32, macros: &Macros) -> Option<u32> {
    let head = source.get(from as usize..)?;
    let (length, may_be_two) = read_head(head, macros);
    let end = from + u32::try_from(length).ok()?;
    if !may_be_two {
        return Some(end);
    }
    let file = entity.get_location()?.get_expansion_location().file;
    let children = entity.get_lexical_parent().map(|p| p.get_children());
    let starts = children.into_iter().flatten().filter_map(|child| {
        if child.is_preprocessing() {
            return None;
        }
        let start = match child.get_range() {
            Some(range) => range.get_start(),
            None => child.get_location()?,
        };
        let start = start.get_expansion_location();
        (start.file == file).then_some(start.offset)
    });
    let next = starts.filter(|start| (from + 1..end).contains(start)).min();
    let Some(next) = next else {
        return Some(end);
    };
    // libclang takes the word that starts at the end too.
    let own = source.get(from as usize..next as usize)?.trim_end();
    Some(from + u32::try_from(own.len()).ok()?)
}

/// `text` from its first word on.
fn after_comments(mut text: &str) -> &str {
    loop {
        text = text.trim_start();
        match comment(text) {
            0 => return text,
            length => text = &text[length..],
        }
    }
}

/// How long the comment is that `text` starts with.
fn comment(text: &str) -> usize {
    let comments = [("/*", "*/"), ("//", "\n")];
    let of = comments.iter().find(|(start, _)| text.starts_with(start));
    of.map_or(0, |(start, end)| {
        let inside = &text[start.len()..];
        let length = inside.find(end).map(|at| start.len() + at + end.len());
        length.unwrap_or(text.len())
    })
}

/// How long the string or character literal is that `text` starts with, a
/// raw one (`R"x(a)x"`) from its `"` on if `is_raw`.
pub(crate) fn literal(text: &str, is_raw: bool) -> usize {
    let Some(quote) = text.chars().next().filter(|c| matches!(c, '"' | '\'')) else {
        return 0;
    };
    if is_raw {
        let end = text.find('(').and_then(|open| {
            let close = format!("){}\"", &text[1..open]);
            Some(open + text[open..].find(&close)? + close.len())
        });
        return end.unwrap_or(text.len());
    }
    let mut escaped = false;
    let end = text.char_indices().skip(1).find(|&(_, c)| {
        let ends = c == quote && !escaped || c == '\n';
        escaped = c == '\\' && !escaped;
        ends
    });
    end.map_or(text.len(), |(at, _)| at + 1)
}

/// The text of `file`, with a `?` for each byte that is not UTF-8, so that
/// what follows stays where libclang says it is. Its own function panics if
/// there is one.
pub(crate) fn contents(file: &File) -> Option<String> {
    // The header that is read is known to be UTF-8, and may have more lines
    // than are on disk.
    if file.get_offset_location(0).is_in_main_file() {
        return file.get_contents();
    }
    let Ok(bytes) = std::fs::read(file.get_path()) else {
        return file.get_contents();
    };
    let replaced = |bytes: &[u8]| {
        let mut out = String::with_capacity(bytes.len());
        for chunk in bytes.utf8_chunks() {
            out.push_str(chunk.valid());
            out.extend(chunk.invalid().iter().map(|_| '?'));
        }
        out
    };
    Some(String::from_utf8(bytes).unwrap_or_else(|e| replaced(e.as_bytes())))
}

/// Where the function `entity` is written, by its name and parameters: from
/// the end of what is before it to its body or `;`.
fn around_name<'tu>(entity: &Entity<'tu>, macros: &Macros) -> Option<SourceRange<'tu>> {
    let name = entity.get_location()?.get_expansion_location();
    let file = name.file?;
    let source = contents(&file)?;
    let parameters = entity.get_children().into_iter();
    let last = parameters
        .filter(|c| c.get_kind() == EntityKind::ParmDecl)
        .filter_map(|c| Some(c.get_range()?.get_end().get_expansion_location().offset))
        .fold(name.offset, u32::max);
    let end = end_of_function(entity, &source, last, macros)?;
    let is_directive = |line: u32| {
        let line = source.lines().nth((line as usize).saturating_sub(1));
        line.is_some_and(|l| l.trim_start().starts_with('#'))
    };
    // What it is in starts before it: no need to read the file from its start.
    let around = entity.get_lexical_parent().and_then(|parent| {
        let start = parent.get_range()?.get_start().get_expansion_location();
        (start.file == Some(file) && start.offset < name.offset).then_some(start.offset)
    });
    let around = file.get_offset_location(around.unwrap_or(0));
    let before = SourceRange::new(around, name_location(entity)?);
    let tokens = before.tokenize();
    let mut start = name.offset;
    let mut depth = 0usize;
    for token in tokens.iter().rev() {
        let at = token.get_location().get_expansion_location();
        if at.offset >= name.offset {
            continue;
        }
        match token.get_spelling().as_str() {
            ")" | "]" => depth += 1,
            "(" | "[" => depth = depth.saturating_sub(1),
            // `:` is that of `public:`.
            ";" | "{" | "}" | ":" if depth == 0 => break,
            _ => {}
        }
        if token.get_kind() == TokenKind::Comment || is_directive(at.line) {
            break;
        }
        start = at.offset;
    }
    Some(SourceRange::new(
        file.get_offset_location(start),
        file.get_offset_location(end),
    ))
}

/// Where the body or `;` is that ends the declaration `text` is the rest of,
/// or else what it is in, or a line of the preprocessor.
fn end_of_head(text: &str) -> usize {
    read_head(text, &Macros::default()).0
}

/// Whether `c` may be in a name.
fn is_letter(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Tells the braces of requires-expressions from that of a body, in the words
/// and signs of a declaration.
#[derive(Default)]
struct Requires {
    /// Whether what is read is of a condition or of a value, which may have
    /// such expressions.
    is_open: bool,
    /// Whether only `&&` or `||` goes on with it: another word is of the
    /// declaration.
    is_whole: bool,
    /// In brackets, in angle brackets of the condition, and in the braces of
    /// an expression.
    brackets: usize,
    angles: usize,
    braces: usize,
    /// After the `requires` of an expression.
    is_expression: bool,
    last: String,
}

impl Requires {
    /// [`Requires::read`] of what `word` stands for.
    fn read_as(&mut self, word: &str, macros: &Macros) -> bool {
        let mut is_in = false;
        for word in macros.condition(word) {
            is_in = self.read(word);
        }
        is_in
    }

    /// Reads `word`, and says whether it is in the braces of an expression,
    /// or is one of them.
    fn read(&mut self, word: &str) -> bool {
        if self.braces > 0 {
            match word {
                "{" => self.braces += 1,
                "}" => self.braces -= 1,
                _ => {}
            }
            self.is_whole = true;
            return true;
        }
        match word {
            "(" | "[" => self.brackets += 1,
            ")" | "]" => {
                self.brackets = self.brackets.saturating_sub(1);
                self.is_whole = true;
            }
            _ if self.brackets > 0 => {}
            "{" if self.is_expression || self.is_open && self.angles > 0 => {
                self.is_expression = false;
                self.braces = 1;
                return true;
            }
            "requires" => {
                let goes_on = self.is_open && (self.angles > 0 || !self.is_whole);
                self.is_expression = goes_on || matches!(self.last.as_str(), "<" | ",");
                if !self.is_expression {
                    self.angles = 0;
                }
                self.is_open = true;
                self.is_whole = false;
            }
            // Not of `operator=`.
            "=" if self.last != "operator" && self.last.ends_with(|c| is_letter(c) || c == '>') => {
                self.is_open = true;
                self.is_whole = false;
                self.angles = 0;
            }
            "<" => self.angles += 1,
            ">" | ">>" => {
                self.angles = self.angles.saturating_sub(word.len());
                self.is_whole = true;
            }
            _ if self.angles > 0 => {}
            "&&" | "||" | "!" | "::" | "and" | "or" | "not" => self.is_whole = false,
            "template" | "typename" if !self.is_whole => {}
            _ if word.starts_with(is_letter) => {
                self.is_open &= !self.is_whole;
                self.is_whole = true;
            }
            _ => {}
        }
        word.clone_into(&mut self.last);
        false
    }
}

/// [`end_of_head`], and whether a line before it may start another
/// declaration.
fn read_head(text: &str, macros: &Macros) -> (usize, bool) {
    const GO_ON: [&str; 13] = [
        "->", "&", "|", ",", ")", "=", ":", "requires", "noexcept", "const", "volatile",
        "override", "final",
    ];
    let mut at = 0;
    let mut depth = 0usize;
    let mut may_be_two = false;
    let mut requires = Requires::default();
    while let Some(c) = text[at..].chars().next() {
        let (before, rest) = text.split_at(at);
        // `1'000`.
        let is_separator = c == '\''
            && before.ends_with(|c: char| c.is_ascii_hexdigit())
            && rest[1..].starts_with(|c: char| c.is_ascii_hexdigit())
            && !rest[2..].starts_with('\'');
        let skipped = match comment(rest) {
            0 if !is_separator => literal(rest, before.ends_with('R')),
            length => length,
        };
        if skipped > 0 {
            at += skipped;
            continue;
        }
        let letters = rest.find(|c| !is_letter(c)).unwrap_or(rest.len());
        let sign = ["&&", "||", "::", "->"]
            .iter()
            .find(|sign| rest.starts_with(**sign));
        let length = match sign {
            Some(sign) => sign.len(),
            None => letters.max(c.len_utf8()),
        };
        if !c.is_whitespace() && requires.read_as(&rest[..length], macros) {
            at += length;
            continue;
        }
        match c {
            ';' | '{' if depth == 0 => return (at, may_be_two),
            '}' if depth == 0 => return (before.trim_end().len(), may_be_two),
            _ => {}
        }
        if !c.is_whitespace() && before.trim_end_matches([' ', '\t']).ends_with('\n') {
            if c == '#' {
                return (before.trim_end().len(), may_be_two);
            }
            may_be_two |= depth == 0 && !GO_ON.iter().any(|word| rest.starts_with(word));
        }
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = depth.saturating_sub(1),
            _ => {}
        }
        at += length;
    }
    (text.len(), may_be_two)
}

/// Where the name of `entity` is.
fn name_location<'tu>(entity: &Entity<'tu>) -> Option<SourceLocation<'tu>> {
    let name = entity.get_location()?.get_expansion_location();
    Some(name.file?.get_offset_location(name.offset))
}

/// The arguments in angle brackets the declaration of `entity` writes after
/// its name (`<bool>`), if any: it is a specialization. If nothing seems to
/// close them (`<1 < 2>`), with what follows.
pub(crate) fn arguments(entity: &Entity) -> Option<String> {
    let range = written(entity)?;
    // They seldom go past the head (`<X{}>`), and a body may be long.
    let head = head(entity, &range);
    head.and_then(|head| arguments_in(entity, head))
        .filter(|(_, closed)| *closed)
        .or_else(|| arguments_in(entity, range))
        .map(|(arguments, _)| arguments)
}

/// The part of `range`, where `entity` is written, before its body.
fn head<'tu>(entity: &Entity<'tu>, range: &SourceRange<'tu>) -> Option<SourceRange<'tu>> {
    let name = entity.get_location()?.get_expansion_location();
    let file = name.file?;
    let source = contents(&file)?;
    let length = end_of_head(source.get(name.offset as usize..)?);
    let end = name.offset + u32::try_from(length).ok()?;
    (end < range.get_end().get_expansion_location().offset)
        .then(|| SourceRange::new(range.get_start(), file.get_offset_location(end)))
}

/// The arguments after the name of `entity` in `range`, and whether they
/// are closed there.
fn arguments_in(entity: &Entity, range: SourceRange) -> Option<(String, bool)> {
    let name = entity.get_location()?.get_expansion_location().offset;
    let tokens = range.tokenize();
    let mut after = tokens
        .iter()
        .filter(|t| t.get_kind() != TokenKind::Comment)
        .skip_while(|t| t.get_location().get_expansion_location().offset <= name)
        .map(|t| t.get_spelling())
        .peekable();
    after.next_if(|t| t == "<")?;
    let mut out = String::from("<");
    let mut angles = 1usize;
    let mut others = 0usize;
    for token in after {
        match token.as_str() {
            "(" | "[" | "{" => others += 1,
            ")" | "]" | "}" => others = others.saturating_sub(1),
            "<" if others == 0 => angles += 1,
            ">" if others == 0 => angles -= 1,
            ">>" if others == 0 => angles = angles.saturating_sub(2),
            _ => {}
        }
        out.push(' ');
        out.push_str(&token);
        if angles == 0 {
            return Some((out, true));
        }
    }
    Some((out, false))
}

/// Whether the declaration of `entity` starts with `template <`: that of a
/// template or a specialization, and not of an instantiation.
pub(crate) fn has_template_head(entity: &Entity) -> bool {
    let Some(range) = written(entity) else {
        return false;
    };
    let tokens = range.tokenize();
    let mut words = tokens.iter().map(|t| t.get_spelling());
    words.next().as_deref() == Some("template") && words.next().as_deref() == Some("<")
}

/// An entity's declaration as the source writes it, from its first token
/// to where `stop` says, whitespace and comments collapsed; a `template
/// <...>` head on a line of its own, and without the attributes that
/// deprecate it. With links to the types it names.
pub(crate) fn declaration(entity: &Entity, stop: Stop, macros: &Macros) -> Option<Signature> {
    let tokens = written_with(entity, macros)?.tokenize();
    let mut pieces: Vec<Piece> = Vec::new();
    let mut depth = 0usize;
    let mut params_seen = false;
    let mut requires = Requires::default();
    // After the `=` of a variable or concept, whose braces are not shown.
    let mut is_value = false;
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
        is_value |= text == "="
            && depth == 0
            && stop == Stop::Whole
            && (pieces.first().is_none_or(|p| p.text != "template")
                || end_of_template_head(&pieces).is_some());
        let is_in_requires = !is_value && requires.read_as(&text, macros);
        match text.as_str() {
            _ if is_in_requires => {}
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
                    at: 0,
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
        pieces.push(Piece {
            text,
            space,
            at: start,
        });
        last_end = Some(end);
        i += 1;
    }
    if pieces.is_empty() {
        return None;
    }
    let pieces = macros.without_deprecated(pieces);
    let head_end = end_of_template_head(&pieces);
    let end = last_end.unwrap_or_default();
    Some(laid_out(entity, &pieces, head_end, end, wrap))
}

/// The piece at which the template head ends that `pieces` start with, if
/// they do: the `>` closing its `<`. One in brackets compares.
fn end_of_template_head(pieces: &[Piece]) -> Option<usize> {
    if pieces.first()?.text != "template" {
        return None;
    }
    let mut angles = 0i32;
    let mut brackets = 0i32;
    for (j, piece) in pieces.iter().enumerate().skip(1) {
        match piece.text.as_str() {
            "(" | "[" | "{" => brackets += 1,
            ")" | "]" | "}" => brackets -= 1,
            _ if brackets > 0 => {}
            "<" => angles += 1,
            ">" => angles -= 1,
            ">>" => angles -= 2,
            _ => {}
        }
        if angles <= 0 && j > 1 {
            return Some(j);
        }
    }
    None
}

/// The signature of `entity` made of `pieces`, which end at `end` in the
/// source, a line break after the one at `head_end`. `wrap` breaks lines,
/// adding whitespace only.
pub(crate) fn laid_out(
    entity: &Entity,
    pieces: &[Piece],
    head_end: Option<usize>,
    end: u32,
    wrap: fn(&str) -> String,
) -> Signature {
    let mut types = types(entity, end);
    // The types named, by where in `out`.
    let mut named = Vec::new();
    let mut out = String::new();
    for (j, piece) in pieces.iter().enumerate() {
        if j > 0 && head_end == Some(j - 1) {
            out.push('\n');
        } else if piece.space && j > 0 {
            out.push(' ');
        }
        if let Some(link) = types.remove(&piece.at)
            && link.name == piece.text
        {
            named.push((out.len(), link));
        }
        out.push_str(&piece.text);
    }
    let text = wrap(&out);
    let links = named.into_iter().filter_map(|(at, mut link)| {
        let end = at + link.name.len();
        let arguments = &out[end..];
        if link.is_template
            && arguments.trim_start().starts_with('<')
            && let Some(length) = end_of_arguments(arguments.trim_start())
            && let Some(last) = link.target.last_mut()
        {
            let arguments = &arguments.trim_start()[..length];
            *last = split_name(&format!("{last}{arguments}")).pop()?;
        }
        let at = in_layout(&out, &text, at)?;
        let start = u32::try_from(at).ok()?;
        let end = u32::try_from(at + link.name.len()).ok()?;
        Some(SignatureLink {
            at: [start, end],
            target: link.target,
            role: link.role.to_owned(),
        })
    });
    Signature {
        links: links.collect(),
        text: Some(text),
        ..Signature::default()
    }
}

/// The declaration of `entity` as libclang prints it: for what a macro
/// declares, which is written nowhere.
pub(crate) fn printed(entity: &Entity) -> Signature {
    let printer = entity.get_pretty_printer();
    printer
        .set_flag(PrintingPolicyFlag::UseTerseOutput, true)
        .set_flag(PrintingPolicyFlag::PolishForDeclaration, true);
    let mut text = printer.print();
    text.truncate(text.trim_end().trim_end_matches(';').len());
    // As libclang 10 prints a function with an `auto` parameter.
    if let Some(rest) = text.strip_prefix("template <>") {
        text = rest.trim_start().to_owned();
    }
    without_repetition(&mut text);
    // With ARC, clang adds what it takes them for.
    for word in ["__strong", "__autoreleasing"] {
        text = text.replace(&format!("{word} "), "").replace(word, "");
    }
    if entity.get_kind() == EntityKind::ObjCPropertyDecl {
        text = property(entity, &text);
    }
    // The head of a template is on a line of its own.
    let mut depths = (0usize, 0usize);
    let head = text.char_indices().find(|(_, c)| {
        let (brackets, angles) = &mut depths;
        match c {
            '(' | '[' | '{' => *brackets += 1,
            ')' | ']' | '}' => *brackets = brackets.saturating_sub(1),
            '<' if *brackets == 0 => *angles += 1,
            '>' if *brackets == 0 => *angles = angles.saturating_sub(1),
            _ => {}
        }
        *c == '>' && depths == (0, 0)
    });
    if let Some((at, _)) = head
        && text.starts_with("template ")
        && text[at + 1..].starts_with(' ')
    {
        text.replace_range(at + 1..at + 2, "\n");
    }
    Signature {
        text: Some(wrap(&text)),
        ..Signature::default()
    }
}

/// Corrects how libclang 10 prints a function with a condition in its
/// `noexcept`: `void f() noexcept(truef() noexcept(true)`.
fn without_repetition(text: &mut String) {
    let word = " noexcept(";
    let Some(first) = text.find(word) else {
        return;
    };
    let again = text[first + 1..].rfind(word).map(|at| first + 1 + at);
    // What is after the first one is the condition, then all from the name.
    if let Some(again) = again
        && let Some((condition, _)) = text[again + word.len()..].rsplit_once(')')
        && let Some(head) = text[first + word.len()..again].strip_prefix(condition)
        && !head.is_empty()
        && text[..first].ends_with(head)
    {
        text.replace_range(first..again, "");
    }
}

/// The declaration of the property `entity` as libclang prints it, with the
/// attributes that are written only, and the name of a block in it.
fn property(entity: &Entity, printed: &str) -> String {
    let written = entity.get_objc_attributes();
    let is_written = |attribute: &str| {
        let of = |is: fn(&ObjCAttributes) -> bool| written.as_ref().is_some_and(is);
        match attribute {
            "assign" => of(|w| w.assign),
            "unsafe_unretained" => of(|w| w.unsafe_retained),
            "strong" => of(|w| w.strong),
            "readwrite" => of(|w| w.readwrite),
            "atomic" => of(|w| w.atomic),
            _ => true,
        }
    };
    let mut attributes = String::new();
    let mut rest = printed.strip_prefix("@property").unwrap_or(printed);
    if let Some((said, after)) = rest.strip_prefix('(').and_then(|r| r.split_once(')')) {
        let said: Vec<_> = said
            .split(", ")
            .filter(|s| is_written(s))
            .map(|s| s.replace(" = ", "="))
            .collect();
        if !said.is_empty() {
            attributes = format!(" ({})", said.join(", "));
        }
        rest = after;
    }
    let mut rest = rest.to_owned();
    if let Some(name) = entity.get_name()
        && let Some(block) = rest.find("(^)")
        && let Some(before) = rest.strip_suffix(&name)
    {
        rest = before.trim_end().to_owned();
        rest.insert_str(block + 2, &name);
    }
    format!("@property{attributes}{rest}")
}

/// Where what is at `at` in `text` is in `laid_out`, which differs from it
/// in whitespace only.
fn in_layout(text: &str, laid_out: &str, at: usize) -> Option<usize> {
    let before = text[..at].chars().filter(|c| !c.is_whitespace()).count();
    let mut written = laid_out.char_indices().filter(|(_, c)| !c.is_whitespace());
    written.nth(before).map(|(at, _)| at)
}

/// A type a declaration names.
struct Named {
    name: String,
    /// Its full path, without the arguments written after it.
    target: Vec<String>,
    role: &'static str,
    /// Whether arguments after it may make it another item.
    is_template: bool,
}

/// The types and concepts `entity` names before `end`, by where in the
/// source. Not its template's parameters.
fn types(entity: &Entity, end: u32) -> HashMap<u32, Named> {
    let mut out = HashMap::new();
    let Some(file) = entity
        .get_location()
        .and_then(|l| l.get_expansion_location().file)
    else {
        return out;
    };
    entity.visit_children(|child, _| {
        let from = child
            .get_range()
            .map(|r| r.get_start().get_expansion_location().offset);
        // A body, or a member.
        if from.is_some_and(|from| from >= end) || child.get_kind() == EntityKind::CompoundStmt {
            return EntityVisitResult::Continue;
        }
        if matches!(
            child.get_kind(),
            EntityKind::TypeRef
                | EntityKind::TemplateRef
                | EntityKind::ObjCClassRef
                | EntityKind::ObjCSuperClassRef
                | EntityKind::ObjCProtocolRef
        ) && let Some(at) = child.get_location().map(|l| l.get_file_location())
            && at.file == Some(file)
            && let Some(named) = child.get_reference().and_then(|r| named(&r))
        {
            out.insert(at.offset, named);
        }
        EntityVisitResult::Recurse
    });
    out
}

/// `entity`, which a declaration names, if it can be documented.
fn named(entity: &Entity) -> Option<Named> {
    if matches!(
        entity.get_kind(),
        EntityKind::TemplateTypeParameter
            | EntityKind::TemplateTemplateParameter
            | EntityKind::NonTypeTemplateParameter
    ) {
        return None;
    }
    let name = entity.get_name()?;
    // A word of Objective-C, though clang has it as a typedef of its own.
    if matches!(name.as_str(), "instancetype" | "id" | "Class" | "SEL")
        && entity
            .get_location()
            .is_none_or(|at| at.get_expansion_location().file.is_none())
    {
        return None;
    }
    let mut target = path_of(entity);
    let last = target.pop()?;
    // `struct tag` in a function's parameters may be its first mention.
    let parent = entity.get_semantic_parent();
    if parent.is_some_and(|p| p.get_result_type().is_some()) {
        target.pop();
    }
    // `std::__1::string` is `std::string` to everybody.
    if target.first().is_some_and(|first| first == "std") {
        target.retain(|part| !part.starts_with("__"));
    }
    target.push(last);
    // Which reads all of the declaration: not for each mention of a class.
    let role = match entity.get_kind() {
        EntityKind::ObjCInterfaceDecl => "class",
        EntityKind::ObjCProtocolDecl => "protocol",
        _ if may_be_concept(entity) && declares_concept(entity) => "concept",
        _ => "type",
    };
    let is_template = !matches!(
        entity.get_kind(),
        EntityKind::ObjCInterfaceDecl | EntityKind::ObjCProtocolDecl
    );
    Some(Named {
        name,
        target,
        role,
        is_template,
    })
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

/// Whether libclang may have one USR for the function declared by `text` and
/// another: it has an expression, a `requires`, an `auto` after a name, or a
/// template parameter that starts with none of the words for types.
pub(crate) fn may_share_usr(text: &str) -> bool {
    let words: Vec<(usize, &str)> = text
        .split(|c| !is_letter(c))
        .filter(|w| !w.is_empty())
        .map(|w| (w.as_ptr() as usize - text.as_ptr() as usize, w))
        .collect();
    words.iter().enumerate().any(|(i, &(at, word))| {
        let after = text[at + word.len()..].trim_start();
        match word {
            "requires" | "decltype" | "sizeof" | "alignof" | "noexcept" | "enable_if"
            | "enable_if_t" => true,
            "auto" => {
                let before = text[..at].trim_end();
                let last = i.checked_sub(1).map(|i| words[i]);
                before.ends_with('>')
                    || last.is_some_and(|(at, w)| {
                        at + w.len() == before.len()
                            && !matches!(
                                w,
                                "const"
                                    | "volatile"
                                    | "static"
                                    | "inline"
                                    | "constexpr"
                                    | "consteval"
                                    | "extern"
                                    | "virtual"
                                    | "friend"
                                    | "explicit"
                                    | "register"
                                    | "operator"
                            )
                    })
            }
            "template" if after.starts_with('<') => {
                let mut depth = 0i32;
                let end = after.find(|c| {
                    depth += match c {
                        '<' | '(' => 1,
                        '>' | ')' => -1,
                        _ => 0,
                    };
                    depth == 0
                });
                let parameters = split_top(&after[1..end.unwrap_or(after.len())]);
                parameters.iter().any(|p| {
                    let first = p.split(|c| !is_letter(c)).next().unwrap_or_default();
                    !matches!(
                        first,
                        "class"
                            | "typename"
                            | "template"
                            | "int"
                            | "unsigned"
                            | "bool"
                            | "long"
                            | "char"
                            | "auto"
                            | "size_t"
                    )
                })
            }
            _ => false,
        }
    })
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

/// `signature`, its text cut as [`cut`] does.
pub(crate) fn cut_signature(mut signature: Signature) -> Signature {
    if let Some(text) = &mut signature.text {
        let shown = cut(text);
        if shown != *text {
            let end = shown.len() - "...".len();
            signature.links.retain(|link| link.at[1] as usize <= end);
            *text = shown;
        }
    }
    signature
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

/// A line of a comment, or part of one that is internal in part.
#[derive(Debug)]
struct Part<'a> {
    line: Line<'a>,
    internal: bool,
    /// Whether it goes on the line of the part before it.
    goes_on: bool,
}

/// The comments of a declaration.
#[derive(Debug, Default)]
struct Own<'a> {
    /// Their lines.
    lines: Vec<Part<'a>>,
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
            let of_other = names.peek().is_some()
                && name.is_some_and(|name| !names.any(|n| may_name(&n, name)));
            let mut code = Code::default();
            if !of_other && !lines.iter().any(|(_, l)| !code.holds(l) && elsewhere(l)) {
                own.add(lines);
            }
        }
        own
    }

    /// The title of the `nth` group the comment `raw` defines, and the lines
    /// about it: up to what else the comment documents, and for the first of
    /// all, those before it. `None` if it is hidden.
    fn of_group(raw: &'a str, nth: usize, internal: bool) -> Option<(&'a str, Self)> {
        let lines: Vec<Line<'a>> = comments(raw).into_iter().flatten().collect();
        let mut code = Code::default();
        let parts: Vec<(usize, bool)> = lines
            .iter()
            .filter(|(_, line)| !code.holds(line))
            .filter_map(|(at, line)| {
                let is_group = group_defined(line).is_some();
                let is_part = is_group
                    || naming(line).is_some()
                    || command(line.trim_start()).is_some_and(|name| ELSEWHERE.contains(&name));
                is_part.then_some((*at, is_group))
            })
            .collect();
        let part = (0..parts.len()).filter(|&i| parts[i].1).nth(nth)?;
        let line = parts[part].0;
        let from = if part == 0 { 0 } else { line };
        let to = parts.get(part + 1).map_or(raw.len() + 1, |(at, _)| *at);
        let mut own = Self::default();
        own.add(lines);
        if own.private && !internal {
            return None;
        }
        own.lines.retain(|p| from <= p.line.0 && p.line.0 < to);
        let at = own.lines.iter().position(|p| p.line.0 == line)?;
        let defined = &mut own.lines[at];
        if defined.internal && !internal {
            return None;
        }
        let text = defined.line.1;
        let group = group_defined(text)?;
        defined.line = (line + group.rest, &text[group.rest..]);
        if defined.line.1.is_empty() {
            own.lines.remove(at);
        }
        Some((group.title, own))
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
                self.push((at, &line[..end]), *internal, false);
                self.add_line((at + end, &line[end..]), code, internal);
                return;
            }
            self.push((at, line), *internal, false);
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
            self.push((at, line), false, false);
            return;
        }
        // What follows a command starts a line, except in a table's row.
        let in_row = line.trim_start().starts_with('|');
        let mut split = false;
        loop {
            let name = if *internal { "endinternal" } else { "internal" };
            let Some(found) = find_command(line, name) else {
                if !(split && line.trim().is_empty()) {
                    self.push((at, line), *internal, split && in_row);
                }
                break;
            };
            self.push((at, line[..found].trim_end()), *internal, split && in_row);
            split = true;
            *internal = !*internal;
            let end = found + 1 + name.len();
            (at, line) = (at + end, &line[end..]);
        }
    }

    /// Adds a line or part of one, unless a `\cond` hides it.
    fn push(&mut self, line: Line<'a>, internal: bool, goes_on: bool) {
        if self.conds == 0 {
            self.lines.push(Part {
                line,
                internal,
                goes_on,
            });
        }
    }

    /// The lines to show, in parts, with the internal ones if `internal`.
    fn shown(self, internal: bool) -> Vec<Vec<Line<'a>>> {
        let mut out: Vec<Vec<Line<'a>>> = Vec::new();
        // Whether a part of the current line is shown already.
        let mut started = false;
        for part in self.lines {
            started &= part.goes_on;
            if part.internal && !internal {
                continue;
            }
            match out.last_mut() {
                Some(line) if started => line.push(part.line),
                _ => out.push(vec![part.line]),
            }
            started = true;
        }
        out
    }
}

/// Whether the comment `raw` makes its declaration `name` private: by a line
/// starting with `\private`, or with `\internal` if there is no text
/// before or none after it, which then is about the declaration itself.
pub(crate) fn is_private(raw: &str, name: Option<&str>) -> bool {
    let own = Own::read(raw, name);
    let says = |internal: bool| {
        own.lines.iter().any(|part| {
            let text = part.line.1.trim_start();
            part.internal == internal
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

/// The commands that define a group.
pub(crate) const GROUPS: [&str; 3] = ["defgroup", "addtogroup", "weakgroup"];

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
    let lines = comments(raw).into_iter().flatten().map(|line| vec![line]);
    Stripped::dedent(&lines.collect::<Vec<_>>()).text
}

/// What a comment documents.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Of<'a> {
    /// The declaration of this name, if it is known (see [`Own`]).
    Item(Option<&'a str>),
    /// Its file (see [`file_comment`]).
    File,
    /// The group it defines, of several that at this place.
    Group(usize),
}

/// The text of a comment without its markers, and where it is in it.
#[derive(Debug, Default)]
struct Stripped {
    text: String,
    /// In order, without the line ends.
    runs: Vec<Run>,
}

/// `len` bytes from `text` on in [`Stripped::text`], which are those from
/// `source` on in the comment.
#[derive(Debug)]
struct Run {
    text: usize,
    source: usize,
    len: usize,
}

/// The comment `raw` of the declaration `name` (see [`Own`]) without its
/// markers, dedented, with its internal text if `internal`.
pub(crate) fn strip_own(raw: &str, name: Option<&str>, internal: bool) -> String {
    Stripped::read(raw, Of::Item(name), internal).text
}

impl Stripped {
    /// The comment `raw` of `of`, with its internal text if `internal`.
    fn read(raw: &str, of: Of<'_>, internal: bool) -> Self {
        let own = match of {
            Of::Item(name) => Own::read(raw, name),
            Of::Group(nth) => match Own::of_group(raw, nth, internal) {
                Some((_, own)) => own,
                None => return Self::default(),
            },
            Of::File => {
                let mut lines: Vec<Line<'_>> = comments(raw).into_iter().flatten().collect();
                let Some(at) = lines.iter().position(|(_, l)| is_file_line(l)) else {
                    return Self::default();
                };
                lines.remove(at);
                let mut own = Own::default();
                own.add(lines);
                // Its comment only: what the header declares is shown.
                if own.private && !internal {
                    return Self::default();
                }
                own
            }
        };
        Self::dedent(&own.shown(internal))
    }

    /// `lines`, each in parts, joined, without the indentation all share
    /// and blank lines around them.
    fn dedent(mut lines: &[Vec<Line<'_>>]) -> Self {
        let is_blank = |line: &[Line<'_>]| line.iter().all(|(_, l)| l.trim().is_empty());
        while let [first, rest @ ..] = lines
            && is_blank(first)
        {
            lines = rest;
        }
        while let [rest @ .., last] = lines
            && is_blank(last)
        {
            lines = rest;
        }
        let margin = lines
            .iter()
            .filter(|line| !is_blank(line))
            .filter_map(|line| Some(indent(line.first()?.1)))
            .min()
            .unwrap_or(0);
        let mut out = Self::default();
        for (i, line) in lines.iter().enumerate() {
            if i > 0 {
                out.text.push('\n');
            }
            for (j, &(at, part)) in line.iter().enumerate() {
                let skip = if j == 0 { margin.min(part.len()) } else { 0 };
                let part = part.get(skip..).unwrap_or_default();
                if part.is_empty() {
                    continue;
                }
                out.runs.push(Run {
                    text: out.text.len(),
                    source: at + skip,
                    len: part.len(),
                });
                out.text.push_str(part);
            }
        }
        out
    }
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
    parts: Vec<Taken>,
    /// The names of the sections and anchors in the text, for `\ref`.
    pub labels: Vec<String>,
}

/// A run of [`Converted::docs`] and the run of the stripped comment it
/// was taken from, as `[start, end)` byte offsets in each.
#[derive(Debug, Clone, Copy)]
struct Taken {
    docs: [usize; 2],
    stripped: [usize; 2],
    /// Whether it is a token: not the same bytes.
    token: bool,
}

/// Doxygen's references in a stripped comment taken out as nodes (see
/// [`Converted`]): `\ref name` (or `\ref name "title"`),
/// `\link name text \endlink` and `#name`, each a [`DocNode::Role`] of
/// `domain`, and what may be one (`name()`, `a::b`), a
/// [`DocNode::Mention`]. Everything else stays: sections
/// (`\param`, `@return`, ...) are the docstring parser's, and markup
/// (`\c`, `\code`) the markup parser's. Code is left as written: in
/// backticks, fences, `\code` and `\verbatim`. In Objective-C, a name may
/// also be one of its methods, of which `selectors` are known.
pub(crate) fn convert(text: &str, domain: &str, selectors: Option<&BTreeSet<String>>) -> Converted {
    let mut b = Builder {
        domain,
        selectors,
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
            b.out.labels.extend(labels(line));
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

/// `text`, a stripped comment, with HeaderDoc's `@abstract` and
/// `@discussion` as `@brief` and `@details`, all else in its place.
pub(crate) fn header_doc(text: &str) -> Cow<'_, str> {
    // Each as long as what it is read as, with the spaces after that.
    const COMMANDS: [(&str, &str); 2] = [("abstract", "brief   "), ("discussion", "details   ")];
    let mut code = Code::default();
    let mut out = Cow::Borrowed(text);
    let mut at = 0;
    for line in text.split('\n') {
        let content = line.trim_start();
        let name = command(content).filter(|_| !code.holds(line));
        if let Some((name, read)) = COMMANDS.iter().find(|(c, _)| Some(*c) == name) {
            let from = at + line.len() - content.len() + 1;
            out.to_mut().replace_range(from..from + name.len(), read);
            // `@abstract Short. @discussion Long`: a line of its own.
            let rest = &content[1..];
            let next = find_command(rest, "discussion")
                .filter(|&to| *name == "abstract" && rest[..to].matches('`').count() % 2 == 0);
            if let Some(to) = next {
                let from = from + to;
                let read = format!("\n{}details  ", &rest[to..=to]);
                out.to_mut()
                    .replace_range(from..from + "@discussion".len(), &read);
            }
        }
        at += line.len() + 1;
    }
    out
}

/// The names of the section `line` starts and of the anchors in it.
fn labels(line: &str) -> Vec<String> {
    let label = |rest: &str| rest.split_whitespace().next().map(str::to_owned);
    let text = line.trim_start();
    let section = command(text)
        .filter(|name| SECTIONS.contains(name))
        .and_then(|name| label(&text[1 + name.len()..]));
    let mut out = Vec::from_iter(section);
    let mut rest = line;
    while let Some(at) = find_command(rest, "anchor") {
        rest = &rest[at + "\\anchor".len()..];
        // As the parser reads it.
        out.extend(label(rest).map(|name| {
            let name = name.trim_end_matches(['.', ',', ';', ':', '!', '?']);
            if name.ends_with("()") {
                name.to_owned()
            } else {
                name.trim_end_matches(')').to_owned()
            }
        }));
    }
    out
}

/// The commands that name a section.
const SECTIONS: [&str; 4] = ["section", "subsection", "subsubsection", "paragraph"];

/// Whether `line` is a "see also" of nothing but names, which the framework
/// reads.
fn lists_names(line: &str) -> bool {
    let line = line.trim();
    let Some(name @ ("see" | "sa")) = command(line) else {
        return false;
    };
    split_top(&line[1 + name.len()..])
        .iter()
        .all(|item| is_name(item) || is_url(item))
}

/// The commands the next word is text after. Others take it: a name, or a
/// word to style.
const TEXT_AFTER: [&str; 36] = [
    "arg",
    "attention",
    "author",
    "authors",
    "brief",
    "bug",
    "copyright",
    "date",
    "deprecated",
    "details",
    "endcode",
    "endinternal",
    "endlink",
    "endverbatim",
    // The end of `\f$x\f$`.
    "f",
    "internal",
    "invariant",
    "li",
    "n",
    "note",
    "par",
    "post",
    "pre",
    "remark",
    "remarks",
    "result",
    "return",
    "returns",
    "sa",
    "see",
    "short",
    "since",
    "test",
    "todo",
    "version",
    "warning",
];

/// The name `word`, without its punctuation, starts with if it is one that
/// Doxygen makes a link of: `name()`, `::name`, `a::b`, `a::b(int)`; `name`
/// is it without the punctuation. A `selector` may be in it.
fn mentioned(name: &str, selector: bool) -> Option<&str> {
    let name = match name.find('(') {
        Some(at) if &name[at..] != "()" => &name[..at],
        _ => name,
    };
    let path = name.strip_suffix("()").unwrap_or(name);
    let is_part = |part: &str| {
        let part = part.strip_prefix('~').unwrap_or(part);
        part.starts_with(|c: char| c.is_alphabetic() || c == '_')
            && part
                .chars()
                .all(|c| c.is_alphanumeric() || c == '_' || selector && c == ':')
    };
    ((path.len() < name.len() || path.contains("::"))
        && path
            .strip_prefix("::")
            .unwrap_or(path)
            .split("::")
            .all(is_part))
    .then_some(name)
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
    /// The selectors a name may end in, in Objective-C.
    selectors: Option<&'a BTreeSet<String>>,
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
        self.out.parts.push(Taken {
            docs: [from, from + text.len()],
            stripped: [stripped, stripped + text.len()],
            token: false,
        });
    }

    /// A token for `node`, standing for the construct `original` at
    /// `stripped` in the comment.
    fn token(&mut self, node: DocNode, original: &str, stripped: [usize; 2]) {
        let token = placeholder(self.out.nodes.len());
        let from = self.out.docs.len();
        self.out.docs.push_str(&token);
        self.out.parts.push(Taken {
            docs: [from, from + token.len()],
            stripped,
            token: true,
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
            // `-[Shape drawIn:at:]` is one word.
            match words.last_mut() {
                Some((from, last))
                    if self.selectors.is_some()
                        && is_bracketed(last.trim_start_matches('('))
                        && !last.contains(']')
                        && word.contains(']') =>
                {
                    *last = &line[*from..at + word.len()];
                }
                _ => words.push((at, word)),
            }
            at += word.len() + 1;
        }
        let names = !lists_names(line);
        // Where the text not yet written starts.
        let mut run = 0;
        let mut in_code = false;
        let mut i = 0;
        while i < words.len() {
            let (_, word) = words[i];
            // Backtick code spans pass through.
            if word.matches('`').count() % 2 == 1 {
                in_code = !in_code;
            }
            if in_code || word.contains('`') {
                i += 1;
                continue;
            }
            // It may be in parentheses.
            let word = word.trim_start_matches('(');
            let start = words[i].0 + words[i].1.len() - word.len();
            words[i] = (start, word);
            let found = self.construct(line, &words, i).or_else(|| {
                let taken = i > 0
                    && command(words[i - 1].1).is_some_and(|name| !TEXT_AFTER.contains(&name));
                let name = self.mention(word).filter(|_| names && !taken)?;
                let node = DocNode::Mention {
                    domain: self.domain.to_owned(),
                    target: name.trim_start_matches("::").to_owned(),
                    scope: None,
                };
                Some((start + name.len(), node, 1))
            });
            let Some((end, node, used)) = found else {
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

    /// `word` without its trailing punctuation, which the last `:` of a
    /// selector is not: `drawIn:at:`, or `drawIn:` if that is known.
    fn name<'w>(&self, word: &'w str) -> &'w str {
        let (name, rest) = split_punct(word);
        let Some(selectors) = self.selectors.filter(|_| rest.starts_with(':')) else {
            return name;
        };
        let whole = &word[..=name.len()];
        let selector = whole.rsplit("::").next().unwrap_or(whole);
        let selector = selector.rsplit('.').next().unwrap_or(selector);
        let inner = selector.trim_end_matches(':');
        match inner.contains(':') || selectors.contains(selector) {
            true => whole,
            false => name,
        }
    }

    /// The name `word` starts with, if it is to be a link (see
    /// [`mentioned`]).
    fn mention<'w>(&self, word: &'w str) -> Option<&'w str> {
        if self.selectors.is_some() && is_bracketed(word) {
            let end = word.find(']')? + 1;
            return word.contains(' ').then_some(&word[..end]);
        }
        mentioned(self.name(word), self.selectors.is_some())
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
        // Shown as written.
        let untitled = |name: &str| {
            let target = without_parameters(name);
            reference(target, (target != name).then(|| name.to_owned()))
        };
        match (command, argument) {
            (Some("ref"), Some(&(at, arg))) => {
                let name = self.name(arg);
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
                Some((end, untitled(name), 2))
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
                let node = if title.is_empty() {
                    untitled(target)
                } else {
                    reference(without_parameters(target), Some(title.join(" ")))
                };
                let end = close + "\\endlink".len();
                let used = words[i..].iter().take_while(|(at, _)| *at < end).count();
                Some((end, node, used))
            }
            _ => {
                let name = word.strip_prefix('#')?;
                if !name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') {
                    return None;
                }
                let name = self.name(name);
                // `#move(Vec, bool)`: its parameters are text after it.
                let name = match name.split_once('(') {
                    Some((before, inside)) if !inside.contains(')') => before,
                    _ => name,
                };
                // Its parameters say which overload to copy.
                let copied =
                    i > 0 && self::command(words[i - 1].1).is_some_and(|c| c.starts_with("copy"));
                let node = if copied {
                    reference(name, None)
                } else {
                    untitled(name)
                };
                Some((start + 1 + name.len(), node, 1))
            }
        }
    }
}

/// A word without its trailing punctuation, and that punctuation.
fn split_punct(word: &str) -> (&str, &str) {
    let base = word.trim_end_matches(['.', ',', ';', ':', '!', '?']);
    // `name()` keeps its parentheses; a closing one of a parenthesis
    // around it does not.
    let ends = base.len() - base.trim_end_matches(')').len();
    let extra = base
        .matches(')')
        .count()
        .saturating_sub(base.matches('(').count());
    let end = base.len() - ends.min(extra);
    (&word[..end], &word[end..])
}

/// `text` without the comments it ends with that are no doc comments.
fn before_plain_comments(text: &str) -> &str {
    let mut text = text.trim_end();
    loop {
        let line = text.rfind('\n').map_or(0, |i| i + 1);
        let block = text.strip_suffix("*/").and_then(|t| t.rfind("/*"));
        // Not in a string, such as that of a URL.
        let in_line = || {
            let mut starts = text[line..].match_indices("//").map(|(i, _)| line + i);
            starts.find(|&at| text[line..at].matches('"').count().is_multiple_of(2))
        };
        let Some(start) = block.or_else(in_line) else {
            return text;
        };
        let is_doc = ["/**", "/*!", "///", "//!"].iter();
        if is_doc.clone().any(|m| text[start..].starts_with(m)) {
            return text;
        }
        text = text[..start].trim_end();
    }
}

/// Where the attributes (`[[nodiscard]]`) and the linkage (`extern "C"`)
/// before `offset` of `source` start, which libclang does not take for a
/// part of what they are of.
pub(crate) fn before_attributes(source: &str, offset: usize) -> usize {
    let mut at = offset;
    while let Some(text) = source.get(..at).map(before_plain_comments) {
        let linkage = ["\"C\"", "\"C++\""]
            .iter()
            .find_map(|l| text.strip_suffix(l)?.trim_end().strip_suffix("extern"));
        let start = linkage.map(str::len).or_else(|| {
            let mut open = 0usize;
            let mut in_string = false;
            let attributes = text.ends_with("]]").then_some(text)?;
            let (start, _) = attributes.rmatch_indices(['[', ']', '"']).find(|(at, c)| {
                let before = &attributes[..*at];
                let escapes = before.len() - before.trim_end_matches('\\').len();
                match *c {
                    "\"" if escapes.is_multiple_of(2) => in_string = !in_string,
                    "]" if !in_string => open += 1,
                    "[" if !in_string => open = open.saturating_sub(1),
                    _ => {}
                }
                open == 0
            })?;
            text[start..].starts_with("[[").then_some(start)
        });
        let Some(start) = start else {
            break;
        };
        at = start;
    }
    at
}

/// Where the doc comment that ends just before `offset` of `source` is, with
/// those directly above it, which libclang joins.
pub(crate) fn comment_before(source: &str, offset: usize) -> Option<(usize, usize)> {
    let before = |end: usize| -> Option<usize> {
        let text = source.get(..end)?;
        let is_doc = |start: usize, markers: [&str; 2]| {
            markers.iter().any(|m| {
                let rest = text[start..].strip_prefix(m);
                rest.is_some_and(|r| !r.starts_with(['<', '/']))
            })
        };
        if let Some(inside) = text.strip_suffix("*/") {
            // After what the comment before it ends with.
            let from = inside.rfind("*/").map_or(0, |i| i + 2);
            let mut starts = inside[from..].match_indices("/*").map(|(i, _)| from + i);
            return starts.find(|&start| {
                let line = text[..start].rfind('\n').map_or(0, |i| i + 1);
                is_doc(start, ["/**", "/*!"]) && !text[line..start].contains("//")
            });
        }
        let line = text.rfind('\n').map_or(0, |i| i + 1);
        let start = line + indent(&text[line..]);
        is_doc(start, ["///", "//!"]).then_some(start)
    };
    let end = source.get(..offset)?.trim_end().len();
    let mut start = before(end)?;
    loop {
        let above = source[..start].trim_end().len();
        if source[above..start].matches('\n').count() > 1 {
            break;
        }
        let Some(next) = before(above) else {
            break;
        };
        start = next;
    }
    Some((start, end))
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
/// `\file`), without that line, and where that comment is.
pub(crate) fn file_comment(source: &str, internal: bool) -> Option<(String, (usize, usize))> {
    let mut starts = vec![0];
    starts.extend(source.match_indices('\n').map(|(at, _)| at + 1));
    let lines: Vec<&str> = source.split('\n').collect();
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
    let end = end.min(lines.len() - 1);
    let range = (starts[start], starts[end] + lines[end].len());
    let text = Stripped::read(source.get(range.0..range.1)?, Of::File, internal).text;
    (!text.is_empty()).then_some((text, range))
}

/// A line of a comment that defines a group.
#[derive(Debug)]
pub(crate) struct GroupLine<'a> {
    pub name: &'a str,
    /// Its title, maybe empty.
    pub title: &'a str,
    /// Whether the brace that opens the group is on the line.
    pub opens: bool,
    /// Where what follows the title starts in the line.
    rest: usize,
}

/// What `line` of a comment says of the group it defines.
pub(crate) fn group_defined(line: &str) -> Option<GroupLine<'_>> {
    let start = indent(line);
    let command = command(&line[start..]).filter(|c| GROUPS.contains(c))?;
    let after = |at: usize| at + indent(&line[at..]);
    let from = after(start + 1 + command.len());
    let is_brace = |at: usize| {
        let is_word = line[..at].ends_with([' ', '\t']);
        is_word && (line[at..].starts_with("@{") || line[at..].starts_with("\\{"))
    };
    let brace = (from..line.len()).find(|&at| line.is_char_boundary(at) && is_brace(at));
    let head = &line[..brace.unwrap_or(line.len())];
    let length = head[from..].find([' ', '\t']);
    let name = &head[from..length.map_or(head.len(), |length| from + length)];
    (!name.is_empty()).then(|| GroupLine {
        name,
        title: head[from + name.len()..].trim(),
        opens: brace.is_some(),
        rest: brace.map_or(line.len(), |at| after(at + 2)),
    })
}

/// What a comment says of a group it defines.
#[derive(Debug, Default)]
pub(crate) struct GroupComment {
    pub title: String,
    pub text: String,
}

/// What the comment `raw` says of the `nth` group it defines, with its
/// internal text if `internal`; `None` if it is hidden.
pub(crate) fn group_comment(raw: &str, nth: usize, internal: bool) -> Option<GroupComment> {
    let (title, own) = Own::of_group(raw, nth, internal)?;
    Some(GroupComment {
        title: title.to_owned(),
        text: Stripped::dedent(&own.shown(internal)).text,
    })
}

/// Whether `line`, without comment markers, is a `@file` command.
fn is_file_line(line: &str) -> bool {
    matches!(line.split_whitespace().next(), Some("@file" | "\\file"))
}

/// Where each run of `converted.docs` comes from in the comment at `from..to`
/// of `source`, that of `of`, whose stripped text is `stripped`: a run taken
/// as it is maps byte for byte, and a token to the whole construct it
/// replaced. Empty when the text there is another.
pub(crate) fn map(
    source: &str,
    (from, to): (usize, usize),
    of: Of<'_>,
    stripped: &str,
    internal: bool,
    converted: &Converted,
) -> Vec<DocSpan> {
    let Some(region) = source.get(from..to) else {
        return Vec::new();
    };
    let found = Stripped::read(region, of, internal);
    if found.text != stripped {
        return Vec::new();
    }
    let span = |docs: [usize; 2], source: [usize; 2]| {
        Some(DocSpan {
            text: [u32::try_from(docs[0]).ok()?, u32::try_from(docs[1]).ok()?],
            source: [
                u32::try_from(from + source[0]).ok()?,
                u32::try_from(from + source[1]).ok()?,
            ],
        })
    };
    let mut out = Vec::new();
    for part in &converted.parts {
        let [start, end] = part.stripped;
        // The runs of the comment it is from: more than one if something in
        // between is left out.
        let first = found
            .runs
            .partition_point(|run| run.text + run.len <= start);
        let runs = found.runs[first..]
            .iter()
            .take_while(|run| run.text < end)
            .map(|run| {
                let (a, b) = (start.max(run.text), end.min(run.text + run.len));
                (a, [run.source + a - run.text, run.source + b - run.text])
            });
        if !part.token {
            out.extend(runs.filter_map(|(a, source)| {
                let docs = part.docs[0] + a - start;
                span([docs, docs + source[1] - source[0]], source)
            }));
        } else {
            let whole = runs
                .map(|(_, source)| source)
                .reduce(|first, last| [first[0], last[1]]);
            out.extend(whole.and_then(|source| span(part.docs, source)));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn place_skips_the_comment_marker() {
        let source = "/**\n * Options:\n * * fast\n * * *\n */\n";
        let found = Stripped::read(source, Of::Item(None), false);
        assert_eq!(found.text, "Options:\n* fast\n* *");
        let at: Vec<usize> = found.runs.iter().map(|run| run.source).collect();
        assert_eq!(at, [7, 19, 29]);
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
            let found = Stripped::read(raw, Of::Item(None), false);
            assert_eq!(found.text, stripped);
            let lines = stripped.lines().filter(|l| !l.is_empty());
            assert_eq!(found.runs.len(), lines.clone().count(), "{raw}");
            for (line, run) in lines.zip(&found.runs) {
                assert_eq!(&raw[run.source..run.source + run.len], line);
                assert_eq!(&found.text[run.text..run.text + run.len], line);
            }
        }
        assert_eq!(
            file_comment("/** @file\n   Sums:\n     x\n*/\nint y;\n", false)
                .map(|(text, _)| text)
                .as_deref(),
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
            None,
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
            file_comment("/**\n * @file\n * The file.\n */\nint x;\n", false)
                .map(|(text, _)| text)
                .as_deref(),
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
