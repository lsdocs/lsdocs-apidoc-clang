//! The items of Objective-C: classes, protocols and what is in them.

use std::collections::{BTreeSet, HashSet};

use clang::{Availability, Entity, EntityKind, TranslationUnit};
use lsdocs_apidoc::{DocNode, Item, ItemKind, Signature, Visibility};

use lsdocs_apidoc::index::split_name;

use super::{Lists, Walker, add_lists, in_header};
use crate::obj_c::{self, End};
use crate::text;

/// The mark (in [`Item::extra`]) of an item that is C's too.
pub(crate) const IN_C: &str = "in_c";

/// The construct of a class extension, until [`settle`] has its members.
const EXTENSION: &str = "extension";

/// The name of the category or class extension `entity`: `Shape(Area)`,
/// `Shape()`. As written: clang has no class it does not know.
pub(super) fn category_name(entity: &Entity) -> Option<String> {
    let start = text::written(entity)?.get_start().get_expansion_location();
    let source = start.file?.get_contents()?;
    let (_, name) = obj_c::begins(source.get(start.offset as usize..)?)?;
    Some(name)
}

/// Gives each class of `headers` the members of its extensions, whatever
/// header they are in, and leaves out what a category declares again.
pub(super) fn settle(headers: &mut [Item]) {
    type Key = (Option<String>, Vec<String>);
    let is = |item: &Item, construct: &str| item.construct.as_deref() == Some(construct);
    let key = |item: &Item| -> Key { (item.construct.clone(), item.path.clone()) };
    let mut extensions = Vec::new();
    for header in headers.iter_mut() {
        extensions.extend(header.members.extract_if(.., |i| is(i, EXTENSION)));
    }
    for extension in extensions {
        let mut classes = headers.iter_mut().flat_map(|h| &mut h.members);
        let class = classes.find(|i| is(i, "class") && i.path == extension.path);
        let Some(class) = class else {
            continue;
        };
        for mut member in extension.members {
            // A property may be `readwrite` here.
            if class.members.iter().any(|m| key(m) == key(&member)) {
                continue;
            }
            if extension.visibility == Visibility::Private {
                member.visibility = Visibility::Private;
            }
            class.members.push(member);
        }
    }
    let all = || headers.iter().flat_map(|h| &h.members);
    let classes = all().filter(|i| is(i, "class"));
    let mut known: HashSet<Key> = classes.flat_map(|c| &c.members).map(key).collect();
    for item in headers.iter_mut().flat_map(|h| &mut h.members) {
        if is(item, "category") {
            item.members.retain(|m| known.insert(key(m)));
        }
    }
}

/// Lists the categories of each class of `headers` below its doc comment,
/// hidden ones only if `private`.
pub(super) fn list_categories(headers: &mut [Item], private: bool) {
    let mut lists = Lists::new();
    for item in headers.iter().flat_map(|h| &h.members) {
        if item.construct.as_deref() == Some("category")
            && (private || item.visibility != Visibility::Private)
            && let Some((class, _)) = obj_c::category(item.name())
        {
            let list = lists.entry(vec![class.to_owned()]).or_default();
            list.push(item.name().to_owned());
        }
    }
    for item in headers.iter_mut().flat_map(|h| &mut h.members) {
        if item.construct.as_deref() == Some("class") {
            let of = |name| DocNode::Role {
                domain: "obj-c".to_owned(),
                role: "category".to_owned(),
                target: name,
                title: None,
            };
            add_lists(std::slice::from_mut(item), "Categories", &mut lists, &of);
        }
    }
}

/// What is declared as `member` is in the classes and protocols that
/// `scope`, a class, category or protocol, takes from: classes first, then
/// protocols, of each the nearest first.
fn declared_before<'tu>(scope: &Entity<'tu>, member: &Entity) -> Vec<Entity<'tu>> {
    let bases = |scope: &Entity<'tu>, are_protocols: bool| -> Vec<Entity<'tu>> {
        let children = scope.get_children().into_iter();
        let bases = children.filter(|c| match c.get_kind() {
            EntityKind::ObjCClassRef | EntityKind::ObjCSuperClassRef => !are_protocols,
            EntityKind::ObjCProtocolRef => are_protocols,
            _ => false,
        });
        bases
            .filter_map(|c| c.get_definition().or_else(|| c.get_reference()))
            .collect()
    };
    let mut scopes = vec![*scope];
    for are_protocols in [false, true] {
        let mut at = 0;
        while let Some(scope) = scopes.get(at).copied() {
            at += 1;
            for base in bases(&scope, are_protocols) {
                if !scopes.contains(&base) {
                    scopes.push(base);
                }
            }
        }
    }
    let members = scopes.iter().skip(1).flat_map(Entity::get_children);
    members
        .filter(|c| c.get_kind() == member.get_kind() && c.get_name() == member.get_name())
        .collect()
}

/// Marks what is C of `items`, with its members.
pub(super) fn mark_c(items: &mut [Item]) {
    for item in items {
        let own = matches!(
            item.construct.as_deref(),
            Some("class" | "protocol" | "category" | EXTENSION)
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
/// instance's method they mean (`+[Shape count]`) lead to that, and those
/// to a category (`\ref Shape(Area)`) not to its class.
pub(super) fn refer_exactly(items: &mut [Item]) {
    let all = items.iter().flat_map(Item::walk);
    let categories: HashSet<String> = all
        .filter(|i| i.construct.as_deref() == Some("category"))
        .map(|i| i.name().to_owned())
        .collect();
    let methods: Methods = items
        .iter()
        .flat_map(Item::walk)
        .filter(|i| matches!(i.construct.as_deref(), Some("method" | "class-method")))
        .map(|i| (i.kind.clone(), i.path.clone()))
        .collect();
    if !(methods.is_empty() && categories.is_empty()) {
        refer(items, &methods, &categories);
    }
}

/// Methods, by whether they are a class's, and their paths.
type Methods = HashSet<(ItemKind, Vec<String>)>;

/// The name in the reference `original`, up to a parenthesis that ends it:
/// `Shape(Area)` in `\ref Shape(Area) "the area"`.
fn referred(original: &str) -> Option<&str> {
    let name = match original.strip_prefix('#') {
        Some(name) => name,
        None => original.split_once(' ')?.1,
    };
    Some(&name[..=name.find(')')?])
}

fn refer(items: &mut [Item], methods: &Methods, categories: &HashSet<String>) {
    for item in items {
        for recorded in &mut item.docs_nodes {
            if let DocNode::Role {
                role,
                target,
                title,
                ..
            } = &mut recorded.node
                && let Some(name) = referred(&recorded.original)
                && categories.contains(name)
            {
                "category".clone_into(role);
                name.clone_into(target);
                title.take_if(|title| title == name);
                continue;
            }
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
        refer(&mut item.members, methods, categories);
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
    /// The class, protocol or category `entity`.
    pub(super) fn obj_c(&mut self, entity: &Entity, path: &[String]) -> Option<Item> {
        // An attribute may be before it.
        let begins = place(entity).and_then(|(from, _)| {
            let (at, name) = obj_c::begins(self.active.get(from..)?)?;
            Some((from + at, name))
        });
        let start = begins.as_ref().map(|(at, _)| *at);
        let (kind, construct, name) = match entity.get_kind() {
            EntityKind::ObjCProtocolDecl => (ItemKind::Interface, "protocol", entity.get_name()?),
            EntityKind::ObjCCategoryDecl => match begins?.1 {
                name if name.ends_with("()") => (ItemKind::Class, EXTENSION, name),
                name => (ItemKind::Class, "category", name),
            },
            _ => (ItemKind::Class, "class", entity.get_name()?),
        };
        if self.seen(entity) {
            return None;
        }
        // What is in a category is its class's.
        let class = obj_c::category(&name).map_or(name.as_str(), |(class, _)| class);
        let mut members_of = path.to_vec();
        members_of.push(class.to_owned());
        let mut full = path.to_vec();
        full.push(match construct {
            EXTENSION => class.to_owned(),
            _ => name.clone(),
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
        self.scoped(entity, &members_of);
        let visibilities = start
            .and_then(|at| Some((at, self.active.get(at..)?)))
            .map(|(at, text)| (at, obj_c::visibilities(text)))
            .unwrap_or_default();
        item.members = self.obj_c_members(entity, &children, &members_of, &visibilities);
        super::ungroup(&mut item.members, &item.groups);
        Some(item)
    }

    /// The members among `children` of `scope`, named as those of `path`,
    /// whose [`obj_c::visibilities`] are counted from an offset.
    fn obj_c_members(
        &mut self,
        scope: &Entity,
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
            // The class itself may come later: see `settle`.
            if scope.get_kind() != EntityKind::ObjCCategoryDecl && self.seen(child) {
                continue;
            }
            let mut full = path.to_vec();
            full.push(name);
            let signature = obj_c::signature(child, &self.active, start);
            let mut item = self.item(child, kind, full, signature);
            item.construct = Some(construct.to_owned());
            if item.docs.is_none() {
                self.inherit(&mut item, declared_before(scope, child).into_iter());
            }
            out.push(item);
        }
        out
    }

    /// Why `entity` is deprecated by an attribute, if it is: empty if that
    /// does not say.
    pub(super) fn deprecated(&self, entity: &Entity) -> Option<String> {
        let kind = entity.get_kind();
        // clang says it of all in an enum that is.
        if kind == EntityKind::EnumConstantDecl
            && !entity.get_children().iter().any(|c| c.is_attribute())
        {
            return None;
        }
        // `API_TO_BE_DEPRECATED` is version 100000.
        let platforms = entity.get_platform_availability().unwrap_or_default();
        let on_some = platforms
            .iter()
            .find(|p| p.deprecated.is_some_and(|version| version.x < 100_000));
        if on_some.is_none() && entity.get_availability() != Availability::Deprecated {
            return None;
        }
        let message = on_some.and_then(|p| p.message.clone());
        let message = message.filter(|m| !m.is_empty()).or_else(|| {
            let (start, _) = place(entity)?;
            let text = self.active.get(start..)?;
            let (text, end) = match kind {
                EntityKind::ObjCInterfaceDecl
                | EntityKind::ObjCProtocolDecl
                | EntityKind::ObjCCategoryDecl => {
                    (text.get(..obj_c::begins(text)?.0)?, End::Semicolon)
                }
                EntityKind::EnumConstantDecl => (text, End::Comma),
                EntityKind::FunctionDecl => (text, End::Body),
                _ => (text, End::Semicolon),
            };
            let after = obj_c::why_deprecated(text, end);
            after.or_else(|| {
                // It may be before the declaration, a few lines at most.
                let lines = self.active[..start].rmatch_indices('\n');
                let from = lines.map(|(at, _)| at).nth(20).unwrap_or(0);
                obj_c::why_deprecated(
                    obj_c::unended(self.active.get(from..start)?),
                    End::Semicolon,
                )
            })
        });
        Some(message.unwrap_or_default())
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
