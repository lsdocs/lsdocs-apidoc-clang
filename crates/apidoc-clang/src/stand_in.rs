//! Objective-C headers without those of Apple they include: a small
//! stand-in is parsed before them, from memory.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use clang::{EntityKind, TranslationUnit};
use lsdocs_apidoc::Item;

use crate::obj_c;

/// Its name, in the project directory: there is no such file.
const NAME: &str = "lsdocs-stand-in.h";

/// What it may declare: macros, each on a line, then types.
const TEXT: &str = include_str!("stand_in.h");

/// How the names of Apple's macros start.
const APPLES: [&str; 11] = [
    "NS_", "CF_", "CG_", "CA_", "UI_", "AV_", "API_", "OBJC_", "__IOS_", "__OSX_", "__TVOS_",
];

/// What it declares for the header `source`, first parsed as `tu`: what
/// that lacks. Of macros it does not know, those named like Apple's stand
/// for nothing, and those named like one that exports for `extern`, or for
/// nothing if a type has it too.
pub(crate) fn text(tu: &TranslationUnit, source: &str) -> String {
    let children = tu.get_entity().get_children();
    let of_kind = |kind| {
        let of_kind = children.iter().filter(move |e| e.get_kind() == kind);
        of_kind.filter_map(|e| e.get_name())
    };
    let mut defined: HashSet<String> = of_kind(EntityKind::MacroDefinition).collect();
    // The root class: some of Foundation's headers are there.
    let has_types = of_kind(EntityKind::ObjCInterfaceDecl).any(|name| name == "NSObject");
    let mut out = String::new();
    for line in TEXT.lines() {
        let name = line.strip_prefix("#define ").map(|rest| {
            let end = rest.find(|c: char| !(c.is_alphanumeric() || c == '_'));
            &rest[..end.unwrap_or(rest.len())]
        });
        let is_lacking = match name {
            Some(name) => defined.insert(name.to_owned()),
            None => !has_types,
        };
        if is_lacking {
            out.push_str(line);
            out.push('\n');
        }
    }
    // One that a condition asks for is to stay undefined.
    let conditions: Vec<&str> = source
        .lines()
        .filter(|l| l.trim_start().starts_with('#'))
        .collect();
    let active = obj_c::active(source, &[]);
    let of_types = obj_c::after_type_words(&active);
    for (name, has_arguments) in obj_c::macros(&active) {
        let exports = name.ends_with("_EXTERN") || name.ends_with("_EXPORT");
        let is_apples = APPLES.iter().any(|start| name.starts_with(start));
        if !(exports || is_apples)
            || conditions.iter().any(|l| l.contains(name))
            || !defined.insert(name.to_owned())
        {
            continue;
        }
        let arguments = if has_arguments { "(...)" } else { "" };
        let is_extern = exports && !of_types.contains(name);
        let value = if is_extern { " extern" } else { "" };
        out.push_str(&format!("#define {name}{arguments}{value}\n"));
    }
    out
}

/// The path it is given to clang by.
pub(crate) fn path(root: &Path) -> PathBuf {
    root.join(NAME)
}

/// Whether `path` is that of the stand-in.
pub(crate) fn is(path: &Path) -> bool {
    path.file_name().is_some_and(|name| name == NAME)
}

/// What `tu` includes in angle brackets, or imports, that was not found.
pub(crate) fn missing(tu: &TranslationUnit) -> Vec<String> {
    let children = tu.get_entity().get_children();
    let includes = children
        .iter()
        .filter(|e| e.get_kind() == EntityKind::InclusionDirective && e.get_file().is_none())
        .filter(|e| {
            let tokens = e.get_range().map(|r| r.tokenize()).unwrap_or_default();
            tokens.iter().any(|t| t.get_spelling() == "<")
        })
        .filter_map(|e| e.get_name());
    // `@import UIKit.UIView;` needs `-fmodules`.
    let modules = tu.get_diagnostics();
    let modules = modules.iter().filter_map(|d| {
        let at = d.get_location().get_file_location();
        let text = crate::text::contents(&at.file?)?;
        let line = text.lines().nth((at.line as usize).checked_sub(1)?)?;
        let name = line.trim_start().strip_prefix("@import")?;
        let name = name.split([';', '.']).next()?.trim();
        Some(name.to_owned())
    });
    includes
        .chain(modules)
        .map(|name| format!("<{name}>"))
        .collect()
}

/// Takes from `items` the types clang says they have: it takes one it does
/// not know for another.
pub(crate) fn forget_types(items: &mut [Item]) {
    for item in items {
        item.ty = None;
        forget_types(&mut item.overloads);
        forget_types(&mut item.members);
    }
}
