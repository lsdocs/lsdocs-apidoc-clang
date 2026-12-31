//! The first-party plugin documenting C, C++ and Objective-C APIs from
//! their headers, with libclang.
//!
//! libclang is loaded when the plugin runs, not linked: building lsdocs
//! needs no LLVM, using this plugin needs libclang 10 or later installed
//! (see the README). Headers are parsed as a compiler would (with the
//! `args` given: include directories, defines), so types and templates
//! are clang's; nothing is compiled or run.
//!
//! One plugin, `apidoc-clang`, for these languages, each with its domain:
//! `c` and `cpp`, as Sphinx has them, and `obj-c`:
//!
//! ```toml
//! [[plugins]]
//! name = "clang"
//! builtin = "apidoc-clang"
//! ```
//!
//! with its settings in `.config/lsdocs/clang/settings.toml`:
//!
//! ```toml
//! paths = ["include/mylib", { path = "include/compat", language = "cpp" }]
//! args = ["-DMYLIB_API="]
//! extensions = { h = "cpp" }
//! ```
//!
//! - **Paths** (relative to the project directory): a header is a module
//!   item named by its file name with its extension (`geo.hpp`, apart
//!   from a namespace `geo`); a directory documents every header below it
//!   (named by their paths in it, `sub/geo.hpp`), and is an include
//!   directory (`-I`) for them all. `{ path, module }` names a header
//!   (or prefixes a directory's); `{ path, language }` sets the language
//!   of every header at or below the path; `{ path, doc_format,
//!   doc_style }` sets the syntax of the doc comments of the headers at
//!   or below it. An entry inside another's path documents nothing new:
//!   its keys override the outer entry's for the headers under it, a
//!   header is named from the outermost entry holding it, and a nested
//!   directory is no include directory of its own.
//! - **A header's language** is the one its extension maps to: `.h` is
//!   C; `.hh`, `.hpp`, `.hxx`, `.h++`, `.ipp` and `.tpp` are C++. None is
//!   Objective-C (`obj-c`) or Objective-C++ (`obj-cpp`) unless a setting
//!   says so.
//!   `extensions` changes or adds mappings (`{ h = "cpp" }` for a C++
//!   project whose headers are `.h`); a `paths` entry's `language` wins
//!   over it. In a directory, only files whose extension is mapped are
//!   headers: others (`README.md`, `.c` sources) are skipped silently,
//!   but header-like ones (`.inl`, `.inc`, `.ixx`, `.cppm`, `.tcc`,
//!   `.txx`, `.icc`) with a warning, and an entry's `language` does not
//!   make them headers. A file listed on its own is documented if its
//!   extension is mapped or its entry names a `language`; else it is
//!   skipped, with a warning.
//!   Each header is parsed once, in its language (`-x c
//!   -std=c17`, `-x c++ -std=c++20` or `-x objective-c`, then `args`, then
//!   `c_args`, `cpp_args` or `obj_c_args`), and its items are that
//!   language's domain's. An Objective-C++ one is parsed once too (`-x
//!   objective-c++ -std=c++20`, then `args`, `cpp_args` and `obj_c_args`):
//!   its classes, protocols and categories are `obj-c`'s, all else `cpp`'s.
//! - **Names** carry no header: C has one global namespace and C++
//!   qualifies names by namespaces and classes only, so `add` declared in
//!   `mylib/foo.h` is `add` (anchor `c.add`), and `ns::f` is `ns::f`. A
//!   namespace opened in several headers is one namespace.
//! - **C linkage:** an item in an `extern "C"` block of a C++ header (in
//!   a namespace there too, but not a record's members, nor an inner
//!   `extern "C++"` block's items) is documented as a `cpp` item and is
//!   also `c`'s, by its unqualified name, at the same place, so `c` roles
//!   and other projects' C references find it.
//! - **Objective-C:** a method is named by its class and selector,
//!   `Shape.drawIn:at:`, which may be written `-[Shape drawIn:at:]` too.
//!   What is C in such a header is documented as `obj-c`'s, and is also
//!   `c`'s. A category is an item, `Shape(Area)`, whose methods are its
//!   class's; a class extension is part of its class. A member without a
//!   comment has that of what it overrides. Without Apple's headers, a
//!   small stand-in for them is parsed first, and a warning says which were
//!   not found.
//! - **Constructs:** methods, constructors, destructors and conversion
//!   functions are `function`s to directives and roles
//!   (`cpp:auto-function`, `cpp:func`), constants `variable`s, and an
//!   anonymous enum's enumerators `enumerator`s.
//! - **What is documented:** what each header declares itself:
//!   namespaces, classes, structs and unions with their members (fields,
//!   methods, constructors, nested types), enums and their enumerators,
//!   functions and function templates, concepts, variables and constants, type
//!   aliases and typedefs (a typedef of an anonymous struct is that
//!   struct), and macros (include guards aside). Private and protected
//!   members are private or protected; so are `detail` namespaces and
//!   items whose comment has `\private`, or is all `\internal`, or that
//!   are between `\cond` and `\endcond`. Overloads are one item with the
//!   signature and the comment of each; those that are private are left
//!   out.
//!   What a macro declares (`NAMED(add);`) is documented if there is a doc
//!   comment above it, as clang prints it: functions, methods, variables
//!   and typedefs, not types with members.
//!   What an attribute deprecates (`[[deprecated("Use f.")]]`, or a macro
//!   that stands for one) is marked so, with the reason, and its signature
//!   does not show that attribute.
//! - **Doc comments** (`/** */`, `///`, `//!`, `///<`) are Doxygen's
//!   (`doc_style = "doxygen"`): Markdown by default, with `\param`,
//!   `\return`, `\throws` and the like as sections and Doxygen's markup
//!   (`\c`, `\b`, `\code`, `-#` lists, `\section`), both also with `@`. The markup is
//!   read by parser-myst; with another parser it is text. The references
//!   `\ref name`, `\link name text \endlink` and `#name` are links in the
//!   header's domain with any parser; so are `name()`, `::name` and `a::b`
//!   if they name an item in scope. The first two also link to a section or
//!   `\anchor` of the headers' comments. A code block without a language is
//!   in the header's. A header's `@file` comment documents the
//!   header, which `c:auto-header` and `cpp:auto-header` place. A C++ reference the `cpp` domain lacks falls back to `c`.
//!   The text from `\internal` to `\endinternal`, or to the end of the
//!   comment, is shown only with the setting `private`.
//! - **Documentation from elsewhere:** a comment with `\fn`, `\var`,
//!   `\def`, `\typedef`, `\class`, `\struct`, `\union`, `\enum`,
//!   `\namespace` or `\concept` documents the item it names, wherever it
//!   is in the header. `\copydoc name`, `\copybrief name` and
//!   `\copydetails name` put in another item's documentation. Both kinds
//!   name one overload by its parameters (`\copydoc move(Vec, bool)`).
//! - **Groups:** `\ingroup a b` (or `\group name`, for a name with spaces)
//!   on a line of its own puts the item in groups, and so does being
//!   between the `@{` and `@}` of a `\defgroup` or `\addtogroup`.
//!   `c:auto-group` and `cpp:auto-group` place them, each those of its
//!   domain, after the title and text of the `\defgroup`, `\addtogroup` or
//!   `\weakgroup`.
//! - **The `c` domain:** directives `c:header`, `c:function`,
//!   `c:struct`, `c:union`, `c:enum`, `c:enumerator`, `c:member`,
//!   `c:variable` (alias `c:var`), `c:type-alias` (alias `c:type`) and
//!   `c:macro`, each with its `c:auto-<construct>`; roles
//!   `c:func`, `c:member`, `c:var`, `c:data`, `c:macro`, `c:struct`,
//!   `c:union`, `c:enum`, `c:enumerator`, `c:type` and `c:obj`. C names
//!   are global: there is no scope directive.
//! - **The `cpp` domain:** C's directives, plus `cpp:namespace`,
//!   `cpp:class`, `cpp:enum-class`, `cpp:enum-struct` and `cpp:concept`
//!   (with their auto directives), and `cpp:current-namespace`, which
//!   sets the current namespace; C's roles, plus `cpp:class`,
//!   `cpp:concept` and `cpp:any`. Its references fall back to `c`.
//! - **The `obj-c` domain** (or `obj-cpp`): C's directives and roles, plus
//!   `obj-c:class`, `obj-c:protocol`, `obj-c:category`, `obj-c:method`,
//!   `obj-c:class-method`, `obj-c:property` and `obj-c:ivar` (with their
//!   auto directives), and the roles `obj-c:class`, `obj-c:protocol`, `obj-c:category`,
//!   `obj-c:meth`, `obj-c:instance-meth`, `obj-c:class-meth`,
//!   `obj-c:prop` and `obj-c:ivar`. Its references fall back to `c`, then
//!   `cpp`, and those of `cpp` to it.
//!
//! The plugin writes no pages: pages place its items with the
//! `auto-*` directives.
//!
//! Settings: `paths` (required), `args` (compiler arguments for every
//! header), `c_args`, `cpp_args` and `obj_c_args` (for one language's),
//! `extensions`,
//! and those of the framework (`private`, `doc_format`, `doc_style`,
//! `groups`, `auto_directive_defaults`, and `primary`, which names `c`, `cpp`
//! or `obj-c`).

mod extract;
mod macros;
mod marks;
mod obj_c;
mod overloads;
mod own_name;
mod stand_in;
#[cfg(test)]
mod tests;
mod text;

use std::borrow::Cow;
use std::path::Path;

use lsdocs_apidoc::index::split_name;
use lsdocs_apidoc::{DocStyle, Item, ItemKind, Signature};
use lsdocs_apidoc_plugin::{
    Alias, Construct, Extracted, Family, Language, RoleDecl, Run, ScopeKind, Vocabulary,
};
use lsdocs_plugin_sdk::Plugin;
use lsdocs_plugin_sdk::config::Kind;
use lsdocs_plugin_sdk::doctree::CodeBlock;
use serde_json::Value;

/// The plugin (`apidoc-clang`), as registered with the host.
pub fn plugin() -> Plugin {
    lsdocs_apidoc_plugin::family(Clang, env!("CARGO_PKG_VERSION"))
}

/// C, C++ and Objective-C through libclang: the family of the `c`, `cpp`
/// and `obj-c` domains.
#[derive(Debug, Clone, Copy, Default)]
pub struct Clang;

/// A language of the family.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    /// C, the `c` domain.
    C,
    /// C++, the `cpp` domain.
    Cpp,
    /// Objective-C, the `obj-c` domain.
    ObjC,
}

impl Family for Clang {
    type Language = Lang;

    fn name(&self) -> &str {
        "clang"
    }

    fn languages(&self) -> &[Lang] {
        &[Lang::C, Lang::Cpp, Lang::ObjC]
    }

    fn settings(&self) -> &[(&str, Kind)] {
        SETTINGS
    }

    /// Which extraction this is: bumped when it finds more in the same
    /// headers.
    fn cache_key(&self) -> String {
        "13".to_owned()
    }

    fn extract(&self, options: &Value, root: &Path, run: &Run) -> Result<Extracted, String> {
        let settings = extract::Settings::read(options)?;
        let found = extract::extract(&settings, root, run)?;
        Ok(Extracted {
            items: found.items,
            files: [found.files, found.looked_for].concat(),
            groups: found.groups,
            diagnostics: found.diagnostics,
        })
    }

    /// An item in an `extern "C"` block of a C++ header is also `c`'s, by
    /// its unqualified name, and so is what is C of an Objective-C header.
    fn also_in(&self, item: &Item) -> Vec<(String, Vec<String>)> {
        if item.extra.contains_key(extract::IN_C) {
            vec![("c".to_owned(), item.path.clone())]
        } else if item.extra.get("linkage").map(String::as_str) == Some("C") {
            vec![("c".to_owned(), vec![item.name().to_owned()])]
        } else {
            Vec::new()
        }
    }
}

/// The settings the plugin reads itself.
const SETTINGS: &[(&str, Kind)] = &[
    ("paths", Kind::Array),
    ("args", Kind::Array),
    ("c_args", Kind::Array),
    ("cpp_args", Kind::Array),
    ("obj_c_args", Kind::Array),
    ("extensions", Kind::Table),
];

impl Language for Lang {
    fn domain(&self) -> &str {
        match self {
            Lang::C => "c",
            Lang::Cpp => "cpp",
            Lang::ObjC => "obj-c",
        }
    }

    fn name(&self) -> &str {
        match self {
            Lang::C => "C",
            Lang::Cpp => "C++",
            Lang::ObjC => "Objective-C",
        }
    }

    fn code_language(&self) -> &str {
        match self {
            Lang::ObjC => "objective-c",
            _ => self.domain(),
        }
    }

    fn separator(&self) -> &str {
        match self {
            Lang::C | Lang::ObjC => ".",
            Lang::Cpp => "::",
        }
    }

    fn read_name<'n>(&self, name: &'n str) -> Cow<'n, str> {
        match self {
            Lang::ObjC => obj_c::read_name(name),
            _ => Cow::Borrowed(name),
        }
    }

    /// `+[Shape make]` is a class method, `-[Shape draw]` one of an instance.
    fn kinds_in_name(&self, name: &str) -> Vec<ItemKind> {
        match self {
            Lang::ObjC => obj_c::kinds_in_name(name),
            _ => Vec::new(),
        }
    }

    fn signature_names(&self, item: &Item) -> Vec<[u32; 2]> {
        let links = self.signature_links(item);
        own_name::own_name(*self, item, &self.signature(item), &links)
    }

    /// A selector shows what it takes: `Shape.drawIn:at:`.
    fn shows_parentheses(&self, _kind: &ItemKind, path: &[String]) -> bool {
        *self != Lang::ObjC || path.len() < 2
    }

    fn settings(&self) -> &[(&str, Kind)] {
        SETTINGS
    }

    fn doc_format(&self) -> &str {
        "md"
    }

    fn doc_style(&self) -> DocStyle {
        DocStyle::Doxygen
    }

    /// A block that names no language is code of the header's: a fence,
    /// or a `\code`.
    fn code_block(&self, block: &mut CodeBlock) {
        block
            .language
            .get_or_insert_with(|| self.code_language().to_owned());
    }

    /// The family's extraction, this language's headers only.
    fn extract(&self, options: &Value, root: &Path, run: &Run) -> Result<Extracted, String> {
        let mut found = Clang.extract(options, root, run)?;
        found
            .items
            .retain(|i| i.domain.as_deref() == Some(self.domain()));
        Ok(found)
    }

    fn vocabulary(&self) -> Vocabulary {
        vocabulary(*self)
    }

    /// A hand-written declaration, as C writes it: `int add(int a, int
    /// b)`, `struct point`, `double x`, `MAX(a, b)`, or Objective-C:
    /// `- (void)draw`, `Shape.drawIn:at:`.
    fn describe(&self, construct: &Construct, signature: &str, scope: &[String]) -> Option<Item> {
        let signature = signature.trim();
        let as_written = |name: String| {
            let signature = Signature {
                text: Some(signature.to_owned()),
                ..Signature::default()
            };
            (name, signature)
        };
        let own = match self {
            Lang::ObjC => obj_c::declared(signature)
                .or_else(|| Some(as_written(obj_c::method_name(signature)?))),
            _ => None,
        };
        let (name, signature) = match own {
            Some(own) => own,
            None => as_written(declared_name(signature)?),
        };
        let mut path = scope.to_vec();
        // What is in a category is its class's.
        if *self == Lang::ObjC
            && let Some(last) = path.last_mut()
            && let Some((class, _)) = obj_c::category(last)
        {
            *last = class.to_owned();
        }
        path.extend(split_name(&name));
        let mut item = Item::new(construct.kind.clone(), path);
        item.construct = Some(construct.name.clone());
        item.signature = Some(signature);
        Some(item)
    }
}

/// The vocabulary of `lang`: C's, with what the language adds.
fn vocabulary(lang: Lang) -> Vocabulary {
    let cpp = lang == Lang::Cpp;
    let mut constructs = vec![
        Construct::new("header", ItemKind::Module, "header").scope(ScopeKind::Page),
        Construct::new("function", ItemKind::Function, "function"),
        Construct::new(
            "struct",
            ItemKind::Struct,
            if cpp { "class" } else { "struct" },
        ),
        Construct::new("union", ItemKind::Union, "union"),
        Construct::new("enum", ItemKind::Enum, "enum"),
        Construct::new("enumerator", ItemKind::Variant, "enumerator"),
        Construct::new("member", ItemKind::Field, "member"),
        Construct::new(
            "variable",
            ItemKind::Variable,
            if cpp { "member" } else { "var" },
        ),
        Construct::new("type-alias", ItemKind::TypeAlias, "type"),
        Construct::new("macro", ItemKind::Macro, "macro"),
    ];
    let role = RoleDecl::new;
    let mut roles = vec![
        role("func", &["function"]),
        role("member", &["member", "var"]),
        role("var", &["member", "var"]),
        role("data", &["member", "var"]),
        role("macro", &["macro"]),
    ];
    if cpp {
        constructs.extend([
            Construct::new("namespace", ItemKind::Namespace, "namespace").scope(ScopeKind::Names),
            Construct::new("class", ItemKind::Class, "class"),
            Construct::new("enum-class", ItemKind::Enum, "enum-class"),
            Construct::new("enum-struct", ItemKind::Enum, "enum-struct"),
            Construct::new("concept", ItemKind::Other("concept".into()), "concept"),
        ]);
        roles.extend([
            role("class", &["class", "struct"]),
            role("struct", &["class", "struct"]),
            role("union", &["union"]),
            role("enum", &["enum", "enum-class", "enum-struct"]),
            role("enumerator", &["enumerator"]),
            role(
                "type",
                &[
                    "type",
                    "class",
                    "struct",
                    "union",
                    "enum",
                    "enum-class",
                    "enum-struct",
                    "protocol",
                ],
            ),
            role("concept", &["concept"]),
            role("any", &[]),
            role("obj", &[]),
        ]);
    } else {
        let mut enums = vec!["enum"];
        let mut types = vec!["type", "struct", "union", "enum"];
        if lang == Lang::ObjC {
            // Those of C++ too, which it falls back to.
            enums.extend(["enum-class", "enum-struct"]);
            types.extend(["class", "protocol", "enum-class", "enum-struct"]);
            // Of the constructs of one kind, the first is what an item is
            // that names none.
            constructs.extend([
                Construct::new("class", ItemKind::Class, "class"),
                Construct::new("protocol", ItemKind::Interface, "protocol"),
                Construct::new("category", ItemKind::Class, "category"),
                Construct::new("method", ItemKind::Method, "method"),
                Construct::new("class-method", ItemKind::Function, "class-method"),
                Construct::new("property", ItemKind::Property, "property"),
                Construct::new("ivar", ItemKind::Field, "ivar"),
            ]);
            roles.extend([
                role("class", &["class"]),
                role("protocol", &["protocol"]),
                role("category", &["category"]),
                role("meth", &["method", "class-method"]),
                role("instance-meth", &["method"]),
                role("class-meth", &["class-method"]),
                role("prop", &["property"]),
                role("ivar", &["ivar"]),
            ]);
        }
        roles.extend([
            role("struct", &["struct"]),
            role("union", &["union"]),
            role("enum", &enums),
            role("enumerator", &["enumerator"]),
            role("type", &types),
            role("obj", &[]),
        ]);
    }
    Vocabulary {
        constructs,
        scope_directive: cpp.then(|| "current-namespace".to_owned()),
        roles,
        aliases: vec![
            Alias::directive("var", "variable"),
            Alias::directive("type", "type-alias"),
        ],
        domain_alias: (lang == Lang::ObjC).then(|| "obj-cpp".to_owned()),
        fallback: match lang {
            Lang::C => Vec::new(),
            Lang::Cpp => vec!["c".to_owned(), "obj-c".to_owned()],
            Lang::ObjC => vec!["c".to_owned(), "cpp".to_owned()],
        },
    }
}

/// The name a C or C++ declaration declares: the (qualified) name before
/// its parameters, or its last name before an initializer.
fn declared_name(signature: &str) -> Option<String> {
    let sig = signature.trim();
    let sig = sig.rsplit('\n').next().unwrap_or(sig);
    // An operator: its name runs to its parameters (`operator==`,
    // `operator()`), with what qualifies it.
    if let Some(at) = sig.find("operator")
        && !sig[at + 8..].starts_with(|c: char| c.is_alphanumeric() || c == '_')
    {
        let rest = &sig[at + 8..];
        let symbol = if rest.trim_start().starts_with("()") {
            "()"
        } else {
            rest.split('(').next().unwrap_or_default().trim()
        };
        let start = sig[..at]
            .rfind(|c: char| !(c.is_alphanumeric() || c == '_' || c == ':' || c == '~'))
            .map_or(0, |i| i + 1);
        return Some(format!("{}operator{symbol}", &sig[start..at]));
    }
    // Before the parameters (outside template brackets), or before `=`,
    // `[` or a bit-field's `:`.
    let mut depth = 0i32;
    let mut end = sig.len();
    let bytes = sig.as_bytes();
    for (i, c) in sig.char_indices() {
        match c {
            '<' => depth += 1,
            '>' => depth -= 1,
            '(' if depth == 0 => {
                // `operator()`: the name includes its parentheses.
                if sig[..i].ends_with("operator") {
                    continue;
                }
                end = i;
                break;
            }
            '=' | '[' if depth == 0 => {
                end = i;
                break;
            }
            ':' if depth == 0
                && bytes.get(i + 1) != Some(&b':')
                && (i == 0 || bytes[i - 1] != b':') =>
            {
                end = i;
                break;
            }
            _ => {}
        }
    }
    let head = sig[..end].trim_end();
    // The last word, with its qualifiers (`ns::Point::norm`, `~Shape`,
    // `operator+`).
    let mut depth = 0i32;
    let start = head
        .char_indices()
        .rev()
        .find(|&(_, c)| {
            match c {
                '>' => depth += 1,
                '<' => depth -= 1,
                _ => {}
            }
            depth == 0 && (c.is_whitespace() || c == '*' || c == '&')
        })
        .map_or(0, |(i, _)| i + 1);
    let name = head[start..].trim_start_matches(['*', '&']);
    let name = if name.is_empty() {
        head.split_whitespace().last()?
    } else {
        name
    };
    (!name.is_empty()).then(|| name.to_owned())
}
