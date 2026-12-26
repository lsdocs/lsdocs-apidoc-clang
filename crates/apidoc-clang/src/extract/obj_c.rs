//! The items of Objective-C: classes, protocols and what is in them.

use std::collections::BTreeSet;

use clang::{Entity, EntityKind, TranslationUnit};
use lsdocs_apidoc::{Item, ItemKind, Signature, Visibility};

use super::{Walker, in_header};
use crate::obj_c;
use crate::text;

/// The mark (in [`Item::extra`]) of an item that is C's too.
pub(crate) const IN_C: &str = "in_c";

/// Marks what is C of `items`, with its members.
pub(super) fn mark_c(items: &mut [Item]) {
    for item in items {
        let own = matches!(
            item.construct.as_deref(),
            Some("class" | "protocol" | "category")
        );
        if !own {
            item.extra.insert(IN_C.to_owned(), "yes".to_owned());
            mark_c(&mut item.members);
        }
    }
}

/// The selectors with parameters that `tu` declares, but for those of the
/// system's headers.
pub(super) fn selectors(tu: &TranslationUnit) -> BTreeSet<String> {
    let is_scope = |e: &Entity| {
        matches!(
            e.get_kind(),
            EntityKind::ObjCInterfaceDecl
                | EntityKind::ObjCProtocolDecl
                | EntityKind::ObjCCategoryDecl
        ) && !e.is_in_system_header()
    };
    let scopes = tu.get_entity().get_children().into_iter().filter(is_scope);
    scopes
        .flat_map(|scope| scope.get_children())
        .filter(|e| {
            matches!(
                e.get_kind(),
                EntityKind::ObjCInstanceMethodDecl | EntityKind::ObjCClassMethodDecl
            )
        })
        .filter_map(|method| method.get_name())
        .filter(|name| name.ends_with(':'))
        .collect()
}

/// Where `entity` is written: where it starts, and its name.
fn place(entity: &Entity) -> Option<(usize, usize)> {
    let start = text::written(entity)?.get_start();
    let start = start.get_expansion_location().offset as usize;
    let name = entity.get_location()?.get_expansion_location().offset;
    Some((start, name as usize))
}

impl Walker<'_> {
    /// The class or protocol `entity`.
    pub(super) fn obj_c(&mut self, entity: &Entity, path: &[String]) -> Option<Item> {
        let mut full = path.to_vec();
        full.push(entity.get_name()?);
        if self.seen(entity) {
            return None;
        }
        let (kind, construct) = match entity.get_kind() {
            EntityKind::ObjCProtocolDecl => (ItemKind::Interface, "protocol"),
            _ => (ItemKind::Class, "class"),
        };
        // An attribute may be before it.
        let start = place(entity).and_then(|(start, _)| {
            let text = self.source.get(start..)?;
            Some(start + text.find('@')?)
        });
        let signature = start.and_then(|at| obj_c::signature(entity, self.source, at));
        let mut item = self.item(entity, kind, full.clone(), signature);
        item.construct = Some(construct.to_owned());
        let children = entity.get_children();
        let is_base = |e: &&Entity| {
            matches!(
                e.get_kind(),
                EntityKind::ObjCSuperClassRef | EntityKind::ObjCProtocolRef
            )
        };
        let bases = children.iter().filter(is_base);
        item.bases = bases.filter_map(Entity::get_name).collect();
        self.scoped(entity, &full);
        let visibilities = start
            .and_then(|at| Some((at, self.source.get(at..)?)))
            .map(|(at, text)| (at, obj_c::visibilities(text)))
            .unwrap_or_default();
        item.members = self.obj_c_members(&children, &full, &visibilities);
        super::ungroup(&mut item.members, &item.groups);
        Some(item)
    }

    /// The members among `children` of the class or protocol at `path`,
    /// whose [`obj_c::visibilities`] are counted from an offset.
    fn obj_c_members(
        &mut self,
        children: &[Entity],
        path: &[String],
        visibilities: &(usize, Vec<(usize, Visibility)>),
    ) -> Vec<Item> {
        let properties = children
            .iter()
            .filter(|c| c.get_kind() == EntityKind::ObjCPropertyDecl);
        let properties: Vec<_> = properties.filter_map(place).collect();
        let mut out = Vec::new();
        for child in children.iter().filter(|c| in_header(c)) {
            let Some((start, at)) = place(child) else {
                continue;
            };
            let (kind, construct) = match child.get_kind() {
                EntityKind::ObjCIvarDecl => {
                    let Some(mut item) = self.variable(child, path, true) else {
                        continue;
                    };
                    item.construct = Some("ivar".to_owned());
                    // clang's is another for a type it does not know.
                    item.ty = None;
                    let (from, changes) = visibilities;
                    let last = changes.iter().rfind(|(change, _)| from + change < at);
                    // One its comment makes private stays so.
                    if item.visibility == Visibility::Public {
                        item.visibility = last.map_or(Visibility::Protected, |(_, v)| *v);
                    }
                    out.push(item);
                    continue;
                }
                EntityKind::ObjCPropertyDecl => (ItemKind::Property, "property"),
                kind @ (EntityKind::ObjCInstanceMethodDecl | EntityKind::ObjCClassMethodDecl) => {
                    // The accessors clang makes are at their property.
                    if properties.iter().any(|(a, b)| *a <= at && at <= *b) {
                        continue;
                    }
                    match kind {
                        EntityKind::ObjCInstanceMethodDecl => (ItemKind::Method, "method"),
                        _ => (ItemKind::Function, "class-method"),
                    }
                }
                _ => continue,
            };
            let Some(name) = child.get_name() else {
                continue;
            };
            if self.seen(child) {
                continue;
            }
            let mut full = path.to_vec();
            full.push(name);
            let signature = obj_c::signature(child, self.source, start);
            let mut item = self.item(child, kind, full, signature);
            item.construct = Some(construct.to_owned());
            out.push(item);
        }
        out
    }

    /// Puts `typedef` before the signature of an enum that a macro declares
    /// after it: `typedef NS_ENUM(NSInteger, Side)`.
    pub(super) fn typedef_first(&self, entity: &Entity, signature: &mut Option<Signature>) {
        const WORD: &str = "typedef ";
        let before = place(entity).and_then(|(start, _)| self.source.get(..start));
        let Some(signature) = signature else {
            return;
        };
        if let Some(text) = &mut signature.text
            && !text.starts_with("enum")
            && before.is_some_and(|b| b.trim_end().ends_with(WORD.trim_end()))
        {
            text.insert_str(0, WORD);
            for link in &mut signature.links {
                link.at = link.at.map(|at| at + WORD.len() as u32);
            }
        }
    }
}
