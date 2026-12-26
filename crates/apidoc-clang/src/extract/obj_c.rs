//! The items of Objective-C: classes, protocols and what is in them.

use std::collections::{BTreeSet, HashSet};

use clang::{Entity, EntityKind, TranslationUnit};
use lsdocs_apidoc::{DocNode, Item, ItemKind, Signature, Visibility};

use lsdocs_apidoc::index::split_name;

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

/// Puts each class before the protocol of its name: a reference leads to
/// the first of them.
pub(super) fn classes_first(items: &mut Vec<Item>) {
    let is = |item: &Item, construct: &str| item.construct.as_deref() == Some(construct);
    for at in 0..items.len() {
        if !is(&items[at], "protocol") {
            continue;
        }
        let class = (at + 1..items.len())
            .find(|&i| is(&items[i], "class") && items[i].path == items[at].path);
        if let Some(class) = class {
            let class = items.remove(class);
            items.insert(at, class);
        }
    }
}

/// Makes the references in comments that say which of a class's and an
/// instance's method they mean (`+[Shape count]`) lead to that.
pub(super) fn refer_by_sign(items: &mut [Item]) {
    let methods: HashSet<(ItemKind, Vec<String>)> = items
        .iter()
        .flat_map(Item::walk)
        .filter(|i| matches!(i.construct.as_deref(), Some("method" | "class-method")))
        .map(|i| (i.kind.clone(), i.path.clone()))
        .collect();
    if !methods.is_empty() {
        refer(items, &methods);
    }
}

fn refer(items: &mut [Item], methods: &HashSet<(ItemKind, Vec<String>)>) {
    for item in items {
        for recorded in &mut item.docs_nodes {
            let (domain, target, title) = match &recorded.node {
                DocNode::Role {
                    domain,
                    target,
                    title,
                    ..
                } => (domain, target, title.clone()),
                DocNode::Mention { domain, target, .. } => (domain, target, None),
                _ => continue,
            };
            if !obj_c::is_bracketed(target) {
                continue;
            }
            let (kind, role) = match target.starts_with('+') {
                true => (ItemKind::Function, "class-meth"),
                false => (ItemKind::Method, "instance-meth"),
            };
            if methods.contains(&(kind, split_name(&obj_c::read_name(target)))) {
                recorded.node = DocNode::Role {
                    domain: domain.clone(),
                    role: role.to_owned(),
                    target: target.clone(),
                    title,
                };
            }
        }
        refer(&mut item.members, methods);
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
            let text = self.active.get(start..)?;
            Some(start + text.find('@')?)
        });
        let signature = start.and_then(|at| obj_c::signature(entity, &self.active, at));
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
            .and_then(|at| Some((at, self.active.get(at..)?)))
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
            let signature = obj_c::signature(child, &self.active, start);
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
