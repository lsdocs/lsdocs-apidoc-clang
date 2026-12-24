//! What tells the overloads of a function apart: the types of their
//! parameters, as libclang has them and as comments write them.

use clang::token::TokenKind;
use clang::{Entity, EntityKind};
use lsdocs_apidoc::{Item, Param, ParamKind};

/// The parameters of the function `entity`, with their types as written.
pub(crate) fn parameters(entity: &Entity) -> Vec<Param> {
    let mut out: Vec<Param> = entity
        .get_children()
        .iter()
        .filter(|c| c.get_kind() == EntityKind::ParmDecl)
        .map(|c| {
            let name = c.get_name().unwrap_or_default();
            let tokens = c.get_range().map(|r| r.tokenize()).unwrap_or_default();
            let words = tokens
                .iter()
                .filter(|t| t.get_kind() != TokenKind::Comment)
                .map(|t| t.get_spelling());
            let mut ty: Vec<String> = words.take_while(|w| w != "=").collect();
            if let Some(at) = ty.iter().rposition(|w| *w == name) {
                ty.remove(at);
            }
            Param {
                name,
                ty: Some(ty.join(" ")),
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

/// The parameters a comment names a function with, and whether that is a
/// `const` one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Written {
    parameters: Vec<Vec<String>>,
    is_const: bool,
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
        let is_const = rest.any(|w| w == "const");
        Some(Self {
            parameters,
            is_const,
        })
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.parameters.is_empty()
    }

    /// Whether they are those of `item`, a function.
    pub fn are_of(&self, item: &Item) -> bool {
        let params = item.signature.as_ref().map_or(&[][..], |s| &s.params);
        params.len() == self.parameters.len()
            && params
                .iter()
                .zip(&self.parameters)
                .all(|(own, given)| is_type(&words(own.ty.as_deref().unwrap_or_default()), given))
    }

    /// Which of the overloads of `item` has them: of a `const` and
    /// another one, the one that is as written.
    pub fn overload(&self, item: &Item) -> Option<usize> {
        let found: Vec<usize> = (0..item.overloads.len())
            .filter(|&i| self.are_of(&item.overloads[i]))
            .collect();
        let as_written = |i: &&usize| {
            let text = item.overloads[**i].signature.as_ref();
            let text = text.and_then(|s| s.text.as_deref()).unwrap_or_default();
            Self::read(text, item.name()).is_some_and(|own| own.is_const == self.is_const)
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
