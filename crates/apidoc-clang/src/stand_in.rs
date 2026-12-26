//! Objective-C headers without those of Apple they include: a small
//! stand-in is parsed before them, from memory.

use std::path::{Path, PathBuf};

use clang::{EntityKind, TranslationUnit};
use lsdocs_apidoc::Item;

/// Its name, in the project directory: there is no such file.
const NAME: &str = "lsdocs-stand-in.h";

/// What it declares.
pub(crate) const TEXT: &str = include_str!("stand_in.h");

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
        let text = at.file?.get_contents()?;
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

/// Whether `tu` has the root class, so Foundation's headers.
pub(crate) fn is_needed(tu: &TranslationUnit) -> bool {
    let children = tu.get_entity().get_children();
    !children.iter().any(|e| {
        e.get_kind() == EntityKind::ObjCInterfaceDecl && e.get_name().as_deref() == Some("NSObject")
    })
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
