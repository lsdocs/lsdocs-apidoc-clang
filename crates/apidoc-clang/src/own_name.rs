//! Where an item's own name is in its signature, as clang and the headers
//! write it.

use lsdocs_apidoc::{Item, SignatureLink};
use lsdocs_apidoc_plugin::OwnName;

use crate::{Lang, obj_c};

/// The bytes of `item`'s own name in `signature`, but for the `links` in it.
/// Of a specialization that is the template's (`Vec` of `Vec<bool>`, whose
/// arguments may be written in another way), of a category the one in
/// parentheses, and of a selector each of its parts.
pub(crate) fn own_name(
    lang: Lang,
    item: &Item,
    signature: &str,
    links: &[SignatureLink],
) -> Vec<[u32; 2]> {
    let name = item.path.last().map_or("", String::as_str);
    let find = |signature: &str, name: &str| {
        let search = OwnName {
            signature,
            name,
            separators: &["::", "."],
            links,
            is_reexport: false,
        };
        search.find()
    };
    match lang {
        Lang::Cpp if is_operator(name) => match find(signature, name) {
            // A type clang writes in another way (`operator T *`).
            none if none.is_empty() => find(signature, "operator"),
            found => found,
        },
        Lang::Cpp => find(signature, name.split('<').next().unwrap_or(name)),
        Lang::C => find(signature, name),
        Lang::ObjC => {
            if let Some((_, category)) = obj_c::category(name) {
                let start = signature.find('(').unwrap_or(0);
                return find(&blank(signature, start), category);
            }
            let start = type_end(signature);
            if name.contains(':') {
                return selector(signature, start, name, find);
            }
            find(&blank(signature, start), name)
        }
    }
}

/// `operator==` and `operator bool`, not `operators`.
fn is_operator(name: &str) -> bool {
    let rest = name.strip_prefix("operator");
    rest.is_some_and(|rest| !rest.starts_with(|c: char| c.is_alphanumeric() || c == '_'))
}

/// The parts of the selector `name` from `from` on, each before its colon
/// and after the one before.
fn selector(
    signature: &str,
    mut from: usize,
    name: &str,
    find: impl Fn(&str, &str) -> Vec<[u32; 2]>,
) -> Vec<[u32; 2]> {
    let mut out = Vec::new();
    for part in name.split(':').filter(|part| !part.is_empty()) {
        let found = find(&blank(signature, from), &format!("{part}:"));
        let Some(&[start, end]) = found.first() else {
            continue;
        };
        let length = u32::try_from(part.len()).unwrap_or(0);
        out.push([start, start + length]);
        from = end as usize;
    }
    out
}

/// Where the parentheses before a name end: the attributes of a property
/// (`@property (readonly)`), or what a method returns (`- (id)`).
fn type_end(signature: &str) -> usize {
    let declaration = signature.strip_prefix("@optional").unwrap_or(signature);
    let declaration = declaration.trim_start();
    let rest = ["@property", "-", "+"]
        .iter()
        .find_map(|start| declaration.strip_prefix(start));
    let Some(rest) = rest.map(str::trim_start).filter(|r| r.starts_with('(')) else {
        return 0;
    };
    let mut depth = 0usize;
    for (at, c) in rest.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return signature.len() - rest.len() + at + 1;
        }
    }
    0
}

/// `signature` with nothing but spaces up to `end`, so that what comes after
/// stays where it is.
fn blank(signature: &str, end: usize) -> String {
    let rest = signature.get(end..).unwrap_or_default();
    " ".repeat(signature.len() - rest.len()) + rest
}
