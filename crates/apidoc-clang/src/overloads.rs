//! What tells the overloads of a function apart: the types of their
//! parameters, as libclang has them and as comments write them.

use clang::token::TokenKind;
use clang::{Entity, EntityKind};
use lsdocs_apidoc::{Item, Param, ParamKind};

use crate::text;

/// The parameters of the function `entity`, with their types as written.
pub(crate) fn parameters(entity: &Entity) -> Vec<Param> {
    let mut out: Vec<Param> = own_parameters(entity)
        .iter()
        .map(|c| {
            let name = c.get_name().unwrap_or_default();
            Param {
                ty: Some(type_of(c, &name)),
                name,
                default: None,
                kind: ParamKind::Normal,
            }
        })
        .collect();
    if entity.is_variadic() {
        out.push(Param {
            name: String::new(),
            ty: Some("...".to_owned()),
            default: None,
            kind: ParamKind::Variadic,
        });
    }
    out
}

/// The parameters of the function `entity`, not those of a function type
/// in what it returns.
fn own_parameters<'tu>(entity: &Entity<'tu>) -> Vec<Entity<'tu>> {
    if let Some(own) = entity.get_arguments().filter(|own| !own.is_empty()) {
        return own;
    }
    // libclang gives none for a template: they are the first ones after
    // its name.
    let types = entity.get_type().and_then(|t| t.get_argument_types());
    let count = types.map_or(0, |t| t.len());
    let at = |e: &Entity| e.get_location().map(|l| l.get_expansion_location().offset);
    let name = at(entity);
    let mut own: Vec<Entity> = entity
        .get_children()
        .into_iter()
        .filter(|c| c.get_kind() == EntityKind::ParmDecl && at(c) > name)
        .collect();
    own.sort_by_key(|c| at(c));
    own.truncate(count);
    own
}

/// The type of `parameter`, called `name`, as written.
fn type_of(parameter: &Entity, name: &str) -> String {
    let tokens = text::written(parameter)
        .map(|r| r.tokenize())
        .unwrap_or_default();
    let words = tokens
        .iter()
        .filter(|t| t.get_kind() != TokenKind::Comment)
        .map(|t| t.get_spelling());
    let mut ty: Vec<String> = words.take_while(|w| w != "=").collect();
    if let Some(at) = ty.iter().rposition(|w| w == name) {
        ty.remove(at);
    }
    // A macro before it (`_In_ int`) is none of it, but the macro may be
    // the type (`UINT const`).
    let from_macro = parameter.get_range().is_some_and(|r| {
        let start = r.get_start();
        start.get_spelling_location() != start.get_expansion_location()
    });
    let is_word = |w: &String| w.starts_with(|c: char| c.is_alphabetic() || c == '_');
    let names = |w: &String| is_word(w) && w != "const" && w != "volatile";
    if from_macro {
        let after = 1 + arguments(&ty[1.min(ty.len())..]);
        if ty.get(after).is_some_and(is_word) && ty[after..].iter().any(names) {
            ty.drain(..after);
        }
    }
    if ty.is_empty() {
        return parameter
            .get_type()
            .map_or_else(String::new, |t| t.get_display_name());
    }
    ty.join(" ")
}

/// How many words the arguments of a macro are that `words` start with.
fn arguments(words: &[String]) -> usize {
    let mut depth = 0usize;
    for (i, word) in words.iter().enumerate() {
        match word.as_str() {
            "(" => depth += 1,
            ")" => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth == 0 {
            return if i == 0 { 0 } else { i + 1 };
        }
    }
    0
}

/// The parameters a comment names a function with, and the qualifiers
/// after them (`const`, `&&`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Written {
    parameters: Vec<Vec<String>>,
    qualifiers: Vec<String>,
}

impl Written {
    /// What `declaration` of a function `name` (its own name) has: `void
    /// f(int a = 1) const`. None without parentheses.
    pub fn read(declaration: &str, name: &str) -> Option<Self> {
        let words = words(declaration);
        let name = self::words(name);
        let at = (0..words.len()).find(|&i| {
            words[i..].starts_with(&name) && words.get(i + name.len()).is_some_and(|w| w == "(")
        })?;
        let mut parameters = vec![Vec::new()];
        let mut depth = 0usize;
        let mut rest = words[at + name.len() + 1..].iter();
        for word in rest.by_ref() {
            match word.as_str() {
                ")" if depth == 0 => break,
                "," if depth == 0 => {
                    parameters.push(Vec::new());
                    continue;
                }
                "(" | "<" | "[" | "{" => depth += 1,
                ")" | ">" | "]" | "}" => depth = depth.saturating_sub(1),
                _ => {}
            }
            if let Some(last) = parameters.last_mut() {
                last.push(word.clone());
            }
        }
        for parameter in &mut parameters {
            if let Some(default) = parameter.iter().position(|w| w == "=") {
                parameter.truncate(default);
            }
        }
        if parameters == [Vec::<String>::new()] || parameters == [["void"]] {
            parameters.clear();
        }
        let qualifiers = rest
            .take_while(|w| ["const", "volatile", "&"].contains(&w.as_str()))
            .cloned()
            .collect();
        Some(Self {
            parameters,
            qualifiers,
        })
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.parameters.is_empty()
    }

    /// Whether they are those of `item`, a function.
    pub fn are_of(&self, item: &Item) -> bool {
        self.fit(item, <[String]>::to_vec)
    }

    /// [`Written::are_of`], the types as `simplify` leaves them.
    fn fit(&self, item: &Item, simplify: fn(&[String]) -> Vec<String>) -> bool {
        let params = item.signature.as_ref().map_or(&[][..], |s| &s.params);
        if params.len() != self.parameters.len() {
            return false;
        }
        let text = item.signature.as_ref().and_then(|s| s.text.as_deref());
        let shown = text.and_then(|text| Self::read(text, item.name()));
        params
            .iter()
            .zip(&self.parameters)
            .enumerate()
            .all(|(i, (own, given))| {
                let given = simplify(given);
                let ty = words(own.ty.as_deref().unwrap_or_default());
                // Or as the declaration has it, macros included.
                let as_shown = || {
                    let shown = shown.as_ref().and_then(|s| s.parameters.get(i));
                    shown.is_some_and(|shown| {
                        let mut shown = shown.clone();
                        if let Some(at) = shown.iter().rposition(|w| *w == own.name) {
                            shown.remove(at);
                        }
                        is_type(&simplify(&shown), &given)
                    })
                };
                is_type(&simplify(&ty), &given) || as_shown()
            })
    }

    /// Which of the overloads of `item` has them: of those that differ in
    /// their qualifiers, the one that is as written. If none has, the only
    /// one that does but for `const` and the scopes of types.
    pub fn overload(&self, item: &Item) -> Option<usize> {
        let fitting = |simplify: fn(&[String]) -> Vec<String>| -> Vec<usize> {
            (0..item.overloads.len())
                .filter(|&i| self.fit(&item.overloads[i], simplify))
                .collect()
        };
        let mut found = fitting(<[String]>::to_vec);
        if found.is_empty() {
            found = fitting(const_first);
        }
        if found.is_empty() {
            return <[usize; 1]>::try_from(fitting(unqualified))
                .ok()
                .map(|[only]| only);
        }
        let as_written = |i: &&usize| {
            let text = item.overloads[**i].signature.as_ref();
            let text = text.and_then(|s| s.text.as_deref()).unwrap_or_default();
            Self::read(text, item.name()).is_some_and(|own| own.qualifiers == self.qualifiers)
        };
        found.iter().find(as_written).or(found.first()).copied()
    }
}

/// The words and signs of C++ code.
fn words(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut in_word = false;
    for c in text.chars() {
        let word = c.is_alphanumeric() || c == '_';
        match out.last_mut() {
            Some(last) if word && in_word => last.push(c),
            _ if c.is_whitespace() => {}
            _ => out.push(c.to_string()),
        }
        in_word = word;
    }
    out
}

/// The words of a type with the `const` of what it is or points to first
/// (`char const *`).
fn const_first(ty: &[String]) -> Vec<String> {
    let end = ty.iter().position(|w| w == "*" || w == "&");
    let (base, rest) = ty.split_at(end.unwrap_or(ty.len()));
    let (mut out, others): (Vec<String>, Vec<String>) =
        base.iter().cloned().partition(|w| w == "const");
    out.extend(others);
    out.extend_from_slice(rest);
    out
}

/// The words of a type without `const` and the scopes of names.
fn unqualified(ty: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < ty.len() {
        let scope =
            ty.get(i + 1).is_some_and(|w| w == ":") && ty.get(i + 2).is_some_and(|w| w == ":");
        if scope {
            i += 3;
            continue;
        }
        if ty[i] == ":" {
            i += 1; // `::name`
            continue;
        }
        if ty[i] != "const" {
            out.push(ty[i].clone());
        }
        i += 1;
    }
    out
}

/// The words of types that name no parameter.
const TYPE_WORDS: [&str; 14] = [
    "auto", "bool", "char", "const", "double", "float", "int", "long", "short", "signed",
    "unsigned", "void", "volatile", "wchar_t",
];

/// Whether `given` is the type `own`, but for one word: its name.
fn is_type(own: &[String], given: &[String]) -> bool {
    if own == given {
        return true;
    }
    let at = own.iter().zip(given).take_while(|(a, b)| a == b).count();
    given.len() == own.len() + 1
        && at > 0
        && given[at].starts_with(|c: char| c.is_alphabetic() || c == '_')
        && !TYPE_WORDS.contains(&given[at].as_str())
        && own[at..] == given[at + 1..]
}
