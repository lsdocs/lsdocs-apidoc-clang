//! The items of Objective-C: classes, protocols and what is in them.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;

use clang::{Availability, Entity, EntityKind, TranslationUnit};
use lsdocs_apidoc::{DocNode, Item, ItemKind, RecordedNode, Signature, Visibility};

use lsdocs_apidoc::index::split_name;
use lsdocs_apidoc_plugin::GroupDocs;

use super::{Lists, Walker, add_lists, in_header, may_be_concept, take_docs};
use crate::macros::Says;
use crate::obj_c;
use crate::text;

/// The mark (in [`Item::extra`]) of an item that is C's too.
pub(crate) const IN_C: &str = "in_c";

/// The domain of Objective-C.
const DOMAIN: &str = "obj-c";

/// The construct of a class extension, until [`settle`] has its members.
const EXTENSION: &str = "extension";

/// The name of the category or class extension `entity`: `Shape(Area)`,
/// `Shape()`. As written: clang has no class it does not know.
pub(super) fn category_name(entity: &Entity) -> Option<String> {
    let start = text::written(entity)?.get_start().get_expansion_location();
    let source = text::contents(&start.file?)?;
    let (_, name) = obj_c::begins(source.get(start.offset as usize..)?)?;
    Some(name)
}

/// Those of `headers` that hold Objective-C.
fn own(headers: &[Item]) -> impl Iterator<Item = &Item> {
    headers.iter().filter(|h| is_own(h))
}

/// [`own`], to change them.
fn own_mut(headers: &mut [Item]) -> impl Iterator<Item = &mut Item> {
    headers.iter_mut().filter(|h| is_own(h))
}

fn is_own(header: &Item) -> bool {
    header.domain.as_deref() == Some(DOMAIN)
}

/// Gives each class of `headers` the members of its extensions, whatever
/// header they are in, makes the categories of one name one, and leaves out
/// what a category declares again.
pub(super) fn settle(headers: &mut [Item]) {
    let is = |item: &Item, construct: &str| item.construct.as_deref() == Some(construct);
    // The parts of what is elsewhere: extensions, and the categories of a
    // name after the first.
    let mut parts = Vec::new();
    let mut categories = HashSet::new();
    for header in own_mut(headers) {
        parts.extend(header.members.extract_if(.., |i| {
            is(i, EXTENSION) || is(i, "category") && !categories.insert(i.path.clone())
        }));
    }
    for mut part in parts {
        let construct = if is(&part, EXTENSION) {
            "class"
        } else {
            "category"
        };
        let mut items = own_mut(headers).flat_map(|h| &mut h.members);
        let whole = items.find(|i| is(i, construct) && i.path == part.path);
        let Some(whole) = whole else {
            continue;
        };
        if construct == "category" && whole.docs.is_none() {
            take_docs(whole, &mut part);
        }
        for mut member in part.members {
            if part.visibility == Visibility::Private {
                member.visibility = Visibility::Private;
            }
            for group in &part.groups {
                if !member.groups.contains(group) {
                    member.groups.push(group.clone());
                }
            }
            member.groups.retain(|g| !whole.groups.contains(g));
            // A property may be `readwrite` here.
            match whole.members.iter_mut().find(|m| is_same(m, &member)) {
                Some(known) => take_missing_docs(known, member),
                None => whole.members.push(member),
            }
        }
    }
    // What a category has that its class has too.
    let mut again = Vec::new();
    let classes = own(headers).flat_map(|h| &h.members);
    let known: HashSet<(Option<String>, Vec<String>)> = classes
        .filter(|i| is(i, "class"))
        .flat_map(|c| &c.members)
        .map(|m| (m.construct.clone(), m.path.clone()))
        .collect();
    let mut in_categories = HashSet::new();
    for item in own_mut(headers).flat_map(|h| &mut h.members) {
        if is(item, "category") {
            again.extend(item.members.extract_if(.., |m| {
                let key = (m.construct.clone(), m.path.clone());
                known.contains(&key) || !in_categories.insert(key)
            }));
        }
    }
    for member in again {
        let scopes = own_mut(headers).flat_map(|h| &mut h.members);
        let scopes = scopes.filter(|i| is(i, "class") || is(i, "category"));
        let mut members = scopes.flat_map(|c| &mut c.members);
        if let Some(known) = members.find(|m| is_same(m, &member)) {
            take_missing_docs(known, member);
        }
    }
}

/// Whether `a` and `b` are declarations of one item.
fn is_same(a: &Item, b: &Item) -> bool {
    a.construct == b.construct && a.path == b.path
}

/// Gives `known` the doc comment of `again`, another declaration of it, if
/// it has none.
fn take_missing_docs(known: &mut Item, mut again: Item) {
    if known.docs.is_none() {
        take_docs(known, &mut again);
    }
}

/// Lists the categories of each class of `headers` below its doc comment,
/// hidden ones only if `private`.
pub(super) fn list_categories(headers: &mut [Item], private: bool) {
    let mut lists = Lists::new();
    for item in own(headers).flat_map(|h| &h.members) {
        if item.construct.as_deref() == Some("category")
            && (private || item.visibility != Visibility::Private)
            && let Some((class, _)) = obj_c::category(item.name())
        {
            let list = lists.entry(vec![class.to_owned()]).or_default();
            list.push(item.name().to_owned());
        }
    }
    for item in own_mut(headers).flat_map(|h| &mut h.members) {
        if item.construct.as_deref() == Some("class") {
            let of = |name| DocNode::Role {
                domain: DOMAIN.to_owned(),
                role: "category".to_owned(),
                target: name,
                title: None,
            };
            add_lists(std::slice::from_mut(item), "Categories", &mut lists, &of);
        }
    }
}

/// The categories in the translation unit `root`, by their class.
fn categories<'tu>(root: &Entity<'tu>) -> HashMap<String, Vec<Entity<'tu>>> {
    let mut out: HashMap<String, Vec<Entity<'tu>>> = HashMap::new();
    let all = root.get_children();
    let is_one = |c: &Entity| c.get_kind() == EntityKind::ObjCCategoryDecl;
    for category in all.into_iter().filter(is_one) {
        let children = category.get_children();
        let class = children
            .iter()
            .find(|c| c.get_kind() == EntityKind::ObjCClassRef);
        if let Some(class) = class.and_then(Entity::get_name) {
            out.entry(class).or_default().push(category);
        }
    }
    out
}

/// The members a class, category or protocol takes from others, by name.
type Before<'tu> = HashMap<String, Vec<Entity<'tu>>>;

/// The classes, or else protocols, that `scope` names as what it takes from.
/// `files` holds the text of those already read.
fn bases<'tu>(
    scope: &Entity<'tu>,
    are_protocols: bool,
    files: &mut HashMap<PathBuf, String>,
) -> Vec<Entity<'tu>> {
    let children = scope.get_children();
    if !are_protocols {
        // Of a category, the first is its class.
        let class = children.into_iter().find(|c| match c.get_kind() {
            EntityKind::ObjCSuperClassRef => true,
            EntityKind::ObjCClassRef => scope.get_kind() == EntityKind::ObjCCategoryDecl,
            _ => false,
        });
        return class.into_iter().collect();
    }
    let refs = children
        .into_iter()
        .filter(|c| c.get_kind() == EntityKind::ObjCProtocolRef);
    let refs: Vec<_> = refs.collect();
    if refs.is_empty() {
        return refs;
    }
    let named = text::written(scope).and_then(|range| {
        let start = range.get_start().get_expansion_location();
        let file = start.file?;
        let text = files
            .entry(file.get_path())
            .or_insert_with(|| text::contents(&file).unwrap_or_default());
        let from = start.offset as usize;
        let (at, _) = obj_c::begins(text.get(from..)?)?;
        let named = obj_c::protocols(&text[from + at..]).into_iter();
        Some(named.map(|n| n + from + at).collect::<Vec<_>>())
    });
    let named = named.unwrap_or_default();
    let is_named = |r: &Entity| {
        let at = r.get_location().map(|l| l.get_expansion_location().offset);
        at.is_some_and(|at| named.contains(&(at as usize)))
    };
    refs.into_iter().filter(is_named).collect()
}

/// What the classes and protocols declare that `scope`, a class, category or
/// protocol, takes from: classes first, then protocols, then the `categories`
/// of the classes and the protocols of these; of each the nearest first.
fn declared_before<'tu>(
    scope: &Entity<'tu>,
    categories: &HashMap<String, Vec<Entity<'tu>>>,
    files: &mut HashMap<PathBuf, String>,
) -> Before<'tu> {
    let mut scopes = vec![*scope];
    let mut seen = HashSet::from([scope.get_usr().map(|usr| usr.0)]);
    for (are_protocols, with_categories) in [(false, false), (true, false), (true, true)] {
        if with_categories {
            let classes = scopes
                .iter()
                .filter(|s| s.get_kind() == EntityKind::ObjCInterfaceDecl);
            let of = classes.filter_map(|class| categories.get(&class.get_name()?));
            let of: Vec<_> = of.flatten().copied().collect();
            let mut new = of.into_iter();
            scopes.extend(
                new.by_ref()
                    .filter(|c| seen.insert(c.get_usr().map(|usr| usr.0))),
            );
        }
        let mut at = 0;
        while let Some(scope) = scopes.get(at).copied() {
            at += 1;
            for base in bases(&scope, are_protocols, files) {
                let base = base.get_definition().or_else(|| base.get_reference());
                if let Some(base) = base
                    && seen.insert(base.get_usr().map(|usr| usr.0))
                {
                    scopes.push(base);
                }
            }
        }
    }
    let mut out = Before::new();
    for member in scopes.iter().skip(1).flat_map(Entity::get_children) {
        if let Some(name) = member.get_name() {
            out.entry(name).or_default().push(member);
        }
    }
    out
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
pub(super) fn refer_exactly(items: &mut [Item], groups: &mut [GroupDocs]) {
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
        for group in groups {
            refer_in(&mut group.docs_nodes, &methods, &categories);
        }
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
        refer_in(&mut item.docs_nodes, methods, categories);
        refer(&mut item.overloads, methods, categories);
        refer(&mut item.members, methods, categories);
    }
}

/// [`refer`] in one comment, whose references are `nodes`.
fn refer_in(nodes: &mut [RecordedNode], methods: &Methods, categories: &HashSet<String>) {
    for recorded in nodes {
        if let DocNode::Role {
            domain,
            role,
            target,
            title,
            ..
        } = &mut recorded.node
            && let Some(name) = referred(&recorded.original)
            && categories.contains(name)
        {
            // It may be a comment of C++.
            DOMAIN.clone_into(domain);
            "category".clone_into(role);
            name.clone_into(target);
            title.take_if(|title| title == name);
            continue;
        }
        let (target, title) = match &recorded.node {
            DocNode::Role { target, title, .. } => (target, title.clone()),
            DocNode::Mention { target, .. } => (target, None),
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
                domain: DOMAIN.to_owned(),
                role: role.to_owned(),
                target: target.clone(),
                title,
            };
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
        // The categories of one name are put together later: see `settle`.
        if entity.get_kind() != EntityKind::ObjCCategoryDecl && self.seen(entity) {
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
        let signature = start.and_then(|at| obj_c::signature(entity, self.active, at));
        let mut item = self.item(entity, kind, full.clone(), signature);
        item.construct = Some(construct.to_owned());
        let children = entity.get_children();
        let mut files = HashMap::new();
        let mut named = match construct {
            "class" => bases(entity, false, &mut files),
            _ => Vec::new(),
        };
        named.extend(bases(entity, true, &mut files));
        item.bases = named.iter().filter_map(Entity::get_name).collect();
        self.scoped(entity, &members_of);
        let visibilities = start
            .and_then(|at| Some((at, self.active.get(at..)?)))
            .map(|(at, text)| (at, obj_c::visibilities(text)))
            .unwrap_or_default();
        item.members = self.obj_c_members(entity, &children, &members_of, &visibilities);
        if construct != EXTENSION {
            super::ungroup(&mut item.members, &item.groups);
        }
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
        // Read for the first member without a comment.
        let mut before: Option<Before> = None;
        let mut out = Vec::new();
        for child in children {
            if !(in_header(child) || self.is_from_macro(child)) {
                continue;
            }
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
            let signature = match self.above_macro(child) {
                Some(_) => Some(text::printed(child)),
                None => obj_c::signature(child, self.active, start),
            };
            let mut item = self.item(child, kind, full, signature);
            item.construct = Some(construct.to_owned());
            if item.docs.is_none() {
                let before = before.get_or_insert_with(|| {
                    let root = scope.get_translation_unit().get_entity();
                    declared_before(scope, &categories(&root), &mut HashMap::new())
                });
                let same = before.get(item.name()).into_iter().flatten();
                let same = same.filter(|m| m.get_kind() == child.get_kind());
                self.inherit(&mut item, same.copied());
            }
            out.push(item);
        }
        out
    }

    /// Why `entity` is deprecated by an attribute, if it is: empty if that
    /// does not say.
    pub(super) fn deprecated(&self, entity: &Entity) -> Option<String> {
        // `API_TO_BE_DEPRECATED` is version 100000.
        let platforms = entity.get_platform_availability().unwrap_or_default();
        let on_some = platforms
            .iter()
            .find(|p| p.deprecated.is_some_and(|version| version.x < 100_000));
        if let Some(message) = on_some.and_then(|p| p.message.clone())
            && !message.is_empty()
        {
            return Some(message);
        }
        let children = entity.get_children();
        let attributes: Vec<_> = children.iter().filter(|c| c.is_attribute()).collect();
        let mut say: Vec<Says> = attributes
            .iter()
            .filter_map(|a| self.attribute_says(a))
            .collect();
        // clang gives none of the template of an alias or a variable.
        if entity.get_kind() == EntityKind::TypeAliasTemplateDecl || may_be_concept(entity) {
            let text = place(entity).and_then(|(start, _)| self.active.get(start..));
            say.extend(text.into_iter().flat_map(|text| self.macros.all_say(text)));
        }
        let mut reasons = say.iter().filter_map(|says| match says {
            Says::Deprecated(why) => Some(why),
            _ => None,
        });
        let first = reasons.next();
        let given = first.into_iter().chain(reasons).find(|why| !why.is_empty());
        if let Some(why) = given.or(first) {
            return Some(why.clone());
        }
        // By a macro this header does not use: that of another one. clang says
        // it of all in an enum that is.
        let is_known = !attributes.is_empty()
            && entity.get_availability() == Availability::Deprecated
            && !say.contains(&Says::NotYet);
        (on_some.is_some() || is_known).then(String::new)
    }

    /// What `attribute` says, where it is written.
    fn attribute_says(&self, attribute: &Entity) -> Option<Says> {
        let start = attribute.get_range()?.get_start().get_expansion_location();
        let file = start.file?;
        let at = start.offset as usize;
        if file.get_offset_location(start.offset).is_in_main_file() {
            return Some(self.macros.says(self.active.get(at..)?));
        }
        // Of an earlier declaration.
        Some(self.macros.says(text::contents(&file)?.get(at..)?))
    }

    /// The enums without a name among `children` that a macro declares
    /// with a type, by where it is used, and that type. In C++ `NS_OPTIONS`
    /// is `NSUInteger Edge; enum : Edge`.
    pub(super) fn options<'tu>(&self, children: &[Entity<'tu>]) -> HashMap<u32, Entity<'tu>> {
        let used = |kind| {
            let of_kind = children.iter().filter(move |c| c.get_kind() == kind);
            of_kind.filter_map(|c| {
                let name = c.get_location()?;
                let used = name.get_expansion_location();
                (text::in_macro(&name) && self.in_header(c)).then_some((used.offset, *c))
            })
        };
        if !self.obj_c {
            return HashMap::new();
        }
        let enums: HashSet<u32> = used(EntityKind::EnumDecl)
            .filter(|(_, e)| super::anonymous_enum(e))
            .map(|(at, _)| at)
            .collect();
        used(EntityKind::TypedefDecl)
            .filter(|(at, _)| enums.contains(at))
            .collect()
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
