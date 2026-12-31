#![allow(clippy::unwrap_used, clippy::panic)]

//! These load libclang (10 or later), which must be installed.

mod again;
mod comments;
mod deprecated;
mod elsewhere;
mod from_macros;
mod obj_c;
mod obj_cpp;
mod own_names;
mod signature_links;
mod templates;

use std::path::{Path, PathBuf};

use lsdocs_apidoc::{DocNode, DocStyle, Item, ItemKind, RecordedNode, Visibility, placeholder};
use lsdocs_apidoc_plugin::{Extracted, Family, Language, Run, family_problems, family_syntax};
use lsdocs_plugin_sdk::doctree::{CodeBlock, Document, Node, plain_text};
use lsdocs_plugin_sdk::protocol::{InitializeParams, ProjectInfo, Syntax};
use lsdocs_plugin_sdk::testing::{TestRun, context_with_parsers, run};
use serde_json::{Value, json};

use super::{Clang, Lang, declared_name, plugin};

/// The sample library the docs site documents.
fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/clang-sample")
}

fn extract(options: Value) -> Extracted {
    headers_of(&options, &root())
}

/// What is extracted in `root`; of the files, only headers, not the
/// directories they were looked for in.
fn headers_of(options: &Value, root: &Path) -> Extracted {
    let mut found = Clang.extract(options, root, &Run::detached()).unwrap();
    found.files.retain(|file| !root.join(file).is_dir());
    found
}

/// The item named `path` (`::`-separated, header excluded).
fn find<'a>(items: &'a [Item], path: &str) -> &'a Item {
    items
        .iter()
        .flat_map(Item::walk)
        .find(|i| i.qualified("::") == path)
        .unwrap_or_else(|| panic!("no {path}"))
}

fn sig(language: Lang, items: &[Item], path: &str) -> String {
    language.signature(find(items, path))
}

/// A directory of headers for one test, removed when dropped.
struct Headers(PathBuf);

impl Headers {
    fn new(name: &str, files: &[(&str, &str)]) -> Self {
        let dir = std::env::temp_dir().join(format!("lsdocs-clang-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (path, text) in files {
            let full = dir.join(path);
            std::fs::create_dir_all(full.parent().unwrap()).unwrap();
            std::fs::write(full, text).unwrap();
        }
        Self(dir)
    }

    fn extract(&self, options: Value) -> Extracted {
        headers_of(&options, &self.0)
    }
}

impl Drop for Headers {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The domain of the header item whose file is `file`.
fn domain_of<'a>(found: &'a Extracted, file: &str) -> &'a str {
    found
        .items
        .iter()
        .find(|h| h.location.as_ref().is_some_and(|l| l.file.ends_with(file)))
        .and_then(|h| h.domain.as_deref())
        .unwrap_or_else(|| panic!("no {file} in {:?}", found.files))
}

/// Builds `pages` (MyST) with the plugin set up with `settings` in
/// `root`, with no other plugin than the parsers.
async fn build(root: &Path, settings: Value, pages: &[(&str, &str)]) -> TestRun {
    let plugin = plugin();
    let init = lsdocs_plugin_sdk::Setup::with_settings(
        InitializeParams {
            project: ProjectInfo {
                root: Some(root.to_string_lossy().into_owned()),
                ..ProjectInfo::default()
            },
            ..InitializeParams::default()
        },
        settings,
    );
    let syntax = family_syntax(&Clang, None);
    let documents: Vec<Document> = pages
        .iter()
        .map(|(name, text)| {
            let (doc, diagnostics) = if name.ends_with(".rst") {
                lsdocs_parser_rst::parse(name, text, None, &syntax)
            } else {
                lsdocs_parser_markdown::myst::parse_with_syntax(name, text, &syntax)
            };
            assert!(diagnostics.is_empty(), "{diagnostics:?}");
            doc
        })
        .collect();
    let ctx = context_with_parsers(
        &plugin,
        &init,
        vec![
            lsdocs_parser_markdown::myst::plugin(),
            lsdocs_parser_rst::plugin(),
        ],
    );
    run(&plugin, &ctx, documents).await.unwrap()
}

/// `link-targets` entries as `domain kind name -> page#anchor`.
fn targets(run: &TestRun) -> Vec<String> {
    run.entries("link-targets")
        .into_iter()
        .map(|e| {
            let v = e.value;
            format!(
                "{} {} {} -> {}#{}",
                v["domain"].as_str().unwrap(),
                v["kind"].as_str().unwrap(),
                v["name"].as_str().unwrap(),
                v["target"]["document"].as_str().unwrap(),
                v["target"]["anchor"].as_str().unwrap(),
            )
        })
        .collect()
}

/// Every link in `nodes`, as `text -> url`.
fn links(nodes: &[Node]) -> Vec<String> {
    nodes
        .iter()
        .flat_map(Node::descendants)
        .filter_map(|n| match n {
            Node::Link(l) => Some(format!("{} -> {}", plain_text(&l.children), l.url)),
            _ => None,
        })
        .collect()
}

#[test]
fn extracts_c() {
    let found = extract(json!({"paths": ["include/geo/vec.h"]}));
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
    assert_eq!(found.files, ["include/geo/vec.h"]);
    let items = &found.items;
    let header = &items[0];
    assert_eq!(header.path, ["vec.h"]);
    assert_eq!(header.domain.as_deref(), Some("c"));
    assert_eq!(header.construct.as_deref(), Some("header"));
    assert_eq!(Lang::C.signature(header), "#include \"vec.h\"");
    assert_eq!(
        header.docs.as_deref(),
        Some("Vectors, in C, for the documentation site and apidoc-clang's tests.")
    );
    let names: Vec<&str> = header.members.iter().map(Item::name).collect();
    // No include guard; the anonymous enum's enumerators are constants.
    assert_eq!(
        names,
        [
            "VEC_MAX",
            "vec_t",
            "vec_pool",
            "vec_order",
            "VEC_SORTED",
            "VEC_UNIQUE",
            "vec_new",
            "vec_free",
            "vec_sort",
            "vec_visit",
            "vec_count"
        ]
    );
    // A typedef of an anonymous struct is the struct.
    let vec = find(items, "vec_t");
    assert_eq!(vec.path, ["vec_t"]);
    assert_eq!(vec.kind, ItemKind::Struct);
    assert_eq!(Lang::C.signature(vec), "typedef struct { ... } vec_t");
    let fields: Vec<String> = vec.members.iter().map(|m| Lang::C.signature(m)).collect();
    assert_eq!(fields, ["double *data", "size_t len"]);
    assert_eq!(
        find(items, "vec_t::data").docs.as_deref(),
        Some("The numbers.")
    );
    // An opaque type is its typedef.
    assert_eq!(find(items, "vec_pool").kind, ItemKind::TypeAlias);
    assert_eq!(
        sig(Lang::C, items, "vec_pool"),
        "typedef struct vec_pool vec_pool"
    );
    assert_eq!(sig(Lang::C, items, "VEC_MAX"), "#define VEC_MAX 1024");
    assert_eq!(
        find(items, "VEC_MAX").docs.as_deref(),
        Some("The largest length.")
    );
    assert_eq!(
        find(items, "vec_order::VEC_DESC").value.as_deref(),
        Some("1")
    );
    assert_eq!(find(items, "VEC_UNIQUE").kind, ItemKind::Constant);
    assert_eq!(sig(Lang::C, items, "vec_new"), "vec_t *vec_new(size_t len)");
    // References, as nodes at their tokens; Doxygen's markup and sections
    // stay for the parser.
    let new = find(items, "vec_new");
    assert_eq!(
        new.docs.as_deref(),
        Some(
            format!(
                "Makes a vector.\n\n\\param len How many numbers; at most {}.\n\\return A vector of \\p len zeros, or `NULL` when out of memory.\n\\sa vec_free\n\\ingroup functions",
                placeholder(0)
            )
            .as_str()
        )
    );
    assert_eq!(new.docs_nodes[0].node, role("c", "VEC_MAX", None));
    assert_eq!(new.docs_nodes.len(), 1);
    assert_eq!(
        sig(Lang::C, items, "vec_visit"),
        "typedef int (*vec_visit)(double value, void *data)"
    );
    assert_eq!(sig(Lang::C, items, "vec_count"), "extern size_t vec_count");
    assert_eq!(find(items, "vec_count").kind, ItemKind::Variable);
    // A C header's `extern "C"` (behind `__cplusplus`) is off: plain C.
    assert!(!find(items, "vec_new").extra.contains_key("linkage"));
}

#[test]
fn extracts_cpp() {
    let found = extract(json!({"paths": [{"path": "include/geo", "module": "geo"}]}));
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
    // A directory: every header, named by their paths in it, each in its
    // extension's language.
    let headers: Vec<(String, Option<&str>)> = found
        .items
        .iter()
        .map(|i| (i.qualified("::"), i.domain.as_deref()))
        .collect();
    assert_eq!(
        headers,
        [
            ("geo/shapes.hpp".to_owned(), Some("cpp")),
            ("geo/vec.h".to_owned(), Some("c"))
        ]
    );
    assert_eq!(found.files, ["include/geo/shapes.hpp", "include/geo/vec.h"]);
    let items = &found.items;
    let header = &items[0];
    assert_eq!(Lang::Cpp.signature(header), "#include \"shapes.hpp\"");
    let cpp = Lang::Cpp;
    let at = |name: &str| format!("geo::{name}");
    assert_eq!(find(items, "geo").kind, ItemKind::Namespace);
    assert_eq!(
        sig(cpp, items, "GEO_PAINT"),
        "#define GEO_PAINT(shape, color) ((shape).paint(color))"
    );
    assert_eq!(
        sig(cpp, items, &at("Color")),
        "enum class Color : unsigned char"
    );
    let colors: Vec<(String, Option<String>)> = find(items, &at("Color"))
        .members
        .iter()
        .map(|m| (cpp.signature(m), m.docs.clone()))
        .collect();
    assert_eq!(
        colors,
        [
            ("Red = 1".to_owned(), Some("Warm.".to_owned())),
            ("Green".to_owned(), Some("Calm.".to_owned())),
            ("Blue = 7".to_owned(), Some("Cool.".to_owned())),
        ]
    );
    assert_eq!(sig(cpp, items, &at("Point::x")), "double x = 0");
    assert_eq!(
        sig(cpp, items, &at("Point::norm")),
        "double norm() const noexcept"
    );
    // Classes: bases, access, overloads as one item, constructors.
    let circle = find(items, &at("Circle"));
    assert_eq!(cpp.signature(circle), "class Circle final : public Shape");
    assert_eq!(circle.bases, ["Shape"]);
    let shape: Vec<(String, ItemKind, Visibility)> = find(items, &at("Shape"))
        .members
        .iter()
        .map(|m| {
            let each: Vec<String> = if m.overloads.is_empty() {
                vec![cpp.signature(m)]
            } else {
                m.overloads.iter().map(|o| cpp.signature(o)).collect()
            };
            (each.join("\n"), m.kind.clone(), m.visibility)
        })
        .collect();
    assert_eq!(
        shape,
        [
            (
                "explicit Shape(Point center)\nShape(const Shape &other) = default".to_owned(),
                ItemKind::Constructor,
                Visibility::Public
            ),
            (
                "virtual ~Shape()".to_owned(),
                ItemKind::Method,
                Visibility::Public
            ),
            (
                "virtual double area() const = 0".to_owned(),
                ItemKind::Method,
                Visibility::Public
            ),
            (
                "void paint(Color color, int times = 1)\nvoid paint(const char *name)".to_owned(),
                ItemKind::Method,
                Visibility::Public
            ),
            (
                "static unsigned long count".to_owned(),
                ItemKind::Field,
                Visibility::Public
            ),
            (
                "Point center_".to_owned(),
                ItemKind::Field,
                Visibility::Protected
            ),
            (
                "int coats_ = 0".to_owned(),
                ItemKind::Field,
                Visibility::Private
            ),
        ]
    );
    // An override without a comment has the overridden one's.
    assert_eq!(
        find(items, &at("Circle::area")).docs,
        find(items, &at("Shape::area")).docs
    );
    // Templates: the head on its own line.
    assert_eq!(
        sig(cpp, items, &at("largest")),
        "template <typename It>\nIt largest(It first, It last)"
    );
    assert_eq!(
        sig(cpp, items, &at("List")),
        "template <typename T>\nstruct List"
    );
    assert_eq!(
        sig(cpp, items, &at("Registry")),
        "using Registry = List<Shape *>"
    );
    assert_eq!(find(items, &at("Sides::value")).kind, ItemKind::Constant);
    assert_eq!(
        sig(cpp, items, &at("pi")),
        "constexpr double pi = 3.14159265358979"
    );
    assert_eq!(find(items, &at("detail")).visibility, Visibility::Private);
}

#[test]
fn reports_problems() {
    let dir = Headers::new(
        "problems",
        &[("bad.h", "#include \"missing.h\"\n/** Doc. */\nint f(;\n")],
    );
    let found = dir.extract(json!({"paths": ["bad.h", "none.h"]}));
    let messages: Vec<&str> = found
        .diagnostics
        .iter()
        .map(|d| d.message.as_str())
        .collect();
    assert!(
        messages[0].starts_with("none.h: no such file"),
        "{messages:?}"
    );
    assert!(
        messages
            .iter()
            .any(|m| m.starts_with("bad.h:1: ") && m.contains("missing.h")),
        "{messages:?}"
    );
    assert!(Clang.extract(&json!({}), &dir.0, &Run::detached()).is_err());
    assert!(
        Clang
            .extract(
                &json!({"paths": ["bad.h"], "extensions": {"h": "fortran"}}),
                &dir.0,
                &Run::detached()
            )
            .is_err()
    );
}

#[test]
fn describes_declarations() {
    for (sig, name) in [
        ("int add(int a, int b)", "add"),
        ("const char *name(void)", "name"),
        ("struct point", "point"),
        ("double x = 0", "x"),
        ("unsigned flags : 3", "flags"),
        ("int values[4]", "values"),
        ("MAX(a, b)", "MAX"),
        (
            "template <typename T>\nT geo::Shape::largest(T a, T b) const",
            "geo::Shape::largest",
        ),
        ("bool operator==(const Point &other) const", "operator=="),
        ("void operator()(int x)", "operator()"),
        ("virtual ~Shape()", "~Shape"),
        ("std::vector<int> &values()", "values"),
    ] {
        assert_eq!(declared_name(sig).as_deref(), Some(name), "{sig}");
    }
    let vocabulary = Lang::Cpp.vocabulary();
    let function = vocabulary.construct("function").unwrap();
    let item = Lang::Cpp
        .describe(function, "int add(int a)", &["m".into()])
        .unwrap();
    assert_eq!(item.qualified("::"), "m::add");
    assert_eq!(item.construct.as_deref(), Some("function"));
    assert_eq!(Lang::Cpp.signature(&item), "int add(int a)");
}

#[tokio::test]
async fn documents_headers_with_references() {
    let page = "```{cpp:current-namespace} geo\n```\n\nSee {cpp:class}`Circle`, {cpp:func}`~Shape::paint` and {cpp:enumerator}`Color::Blue`.\n\n```{cpp:auto-struct} Point\n```\n\n```{cpp:auto-class} Shape\n```\n\n```{cpp:auto-class} Circle\n```\n\n```{cpp:auto-enum-class} Color\n```\n\n```{cpp:auto-function} largest\n```\n";
    let out = build(
        &root(),
        json!({"paths": ["include/geo/shapes.hpp"]}),
        &[("guide.md", page)],
    )
    .await;
    assert!(
        out.project_diagnostics.is_empty(),
        "{:?}",
        out.project_diagnostics
    );
    // Nothing is generated: the one page is the written one.
    assert_eq!(sources(&out), ["guide.md"]);
    let (guide, diagnostics) = &out.documents[0];
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let all = links(&guide.children);
    for expected in [
        "Circle -> #cpp.geo.Circle",
        "paint() -> #cpp.geo.Shape.paint",
        "Color::Blue -> #cpp.geo.Color.Blue",
    ] {
        assert!(all.contains(&expected.to_owned()), "{expected}: {all:?}");
    }
    assert!(guide.descendants().any(
        |n| matches!(n, Node::CodeBlock(c) if c.value == "struct Point" && c.language.as_deref() == Some("cpp"))
    ));
    let text = plain_text(&guide.children);
    for expected in [
        "Parameters",
        "How many coats.",
        "Returns",
        "The area, in square units.",
        "Raises",
        "invalid_argument",
        "Type parameters",
        "An iterator over shape pointers.",
    ] {
        assert!(text.contains(expected), "no {expected:?} in {text}");
    }
    assert!(
        guide
            .descendants()
            .any(|n| matches!(n, Node::Admonition(a) if a.kind == "deprecated"))
    );
}

/// The declared directive and role names of `syntax`.
fn names(syntax: &Syntax) -> (Vec<String>, Vec<String>) {
    (
        syntax.directives.iter().map(|d| d.name.clone()).collect(),
        syntax.roles.iter().map(|r| r.name.clone()).collect(),
    )
}

#[test]
fn declares_the_vocabularies() {
    assert!(
        family_problems(&Clang).is_empty(),
        "{:?}",
        family_problems(&Clang)
    );
    assert_eq!(Clang.name(), "clang");
    let domains: Vec<&str> = Clang.languages().iter().map(|l| l.domain()).collect();
    assert_eq!(domains, ["c", "cpp", "obj-c"]);
    let (directives, roles) = names(&family_syntax(&Clang, None));
    let c_constructs = [
        "function",
        "struct",
        "union",
        "enum",
        "enumerator",
        "member",
        "variable",
        "type-alias",
        "macro",
    ];
    let cpp_constructs = ["namespace", "class", "enum-class", "enum-struct", "concept"];
    let obj_c_constructs = [
        "class",
        "protocol",
        "category",
        "method",
        "class-method",
        "property",
        "ivar",
    ];
    // `obj-cpp` is another name of `obj-c`.
    let expected_directives: Vec<String> = [
        ("c", &c_constructs[..], &[][..]),
        ("cpp", &c_constructs[..], &cpp_constructs[..]),
        ("obj-c", &c_constructs[..], &obj_c_constructs[..]),
        ("obj-cpp", &c_constructs[..], &obj_c_constructs[..]),
    ]
    .iter()
    .flat_map(|(domain, common, more)| {
        let mut names = vec![format!("{domain}:auto-group")];
        for construct in ["header"].iter().chain(*common).chain(*more) {
            names.push(format!("{domain}:{construct}"));
            names.push(format!("{domain}:auto-{construct}"));
        }
        if *domain == "cpp" {
            names.push("cpp:current-namespace".to_owned());
        }
        names.extend(["var", "type"].iter().map(|a| format!("{domain}:{a}")));
        names
    })
    .collect();
    let mut sorted = directives.clone();
    sorted.sort();
    let mut expected = expected_directives;
    expected.sort();
    assert_eq!(sorted, expected);
    let c_roles = [
        "func",
        "member",
        "var",
        "data",
        "macro",
        "struct",
        "union",
        "enum",
        "enumerator",
        "type",
        "obj",
    ];
    let cpp_roles = [
        "func",
        "member",
        "var",
        "data",
        "macro",
        "class",
        "struct",
        "union",
        "enum",
        "enumerator",
        "type",
        "concept",
        "any",
        "obj",
    ];
    let obj_c_roles = [
        "class",
        "protocol",
        "category",
        "meth",
        "instance-meth",
        "class-meth",
        "prop",
        "ivar",
    ];
    let mut expected_roles: Vec<String> = c_roles
        .iter()
        .map(|r| format!("c:{r}"))
        .chain(["obj-c", "obj-cpp"].iter().flat_map(|domain| {
            let roles = c_roles.iter().chain(&obj_c_roles);
            roles.map(move |r| format!("{domain}:{r}"))
        }))
        .chain(cpp_roles.iter().map(|r| format!("cpp:{r}")))
        .collect();
    expected_roles.sort();
    let mut sorted = roles;
    sorted.sort();
    assert_eq!(sorted, expected_roles);
    // What the roles take, as object types.
    let takes = |language: Lang, role: &str| -> Vec<String> {
        language.vocabulary().role(role).unwrap().takes.clone()
    };
    assert_eq!(takes(Lang::C, "type"), ["type", "struct", "union", "enum"]);
    assert_eq!(takes(Lang::C, "member"), ["member", "var"]);
    assert_eq!(
        takes(Lang::Cpp, "enum"),
        ["enum", "enum-class", "enum-struct"]
    );
    assert_eq!(takes(Lang::Cpp, "class"), ["class", "struct"]);
    let cpp = Lang::Cpp.vocabulary();
    assert_eq!(cpp.fallback, ["c", "obj-c"]);
    assert_eq!(Lang::ObjC.vocabulary().fallback, ["c", "cpp"]);
    assert_eq!(takes(Lang::ObjC, "meth"), ["method", "class-method"]);
    assert_eq!(
        takes(Lang::ObjC, "type"),
        [
            "type",
            "struct",
            "union",
            "enum",
            "class",
            "protocol",
            "enum-class",
            "enum-struct"
        ]
    );
    assert_eq!(cpp.construct("struct").unwrap().object_type, "class");
    assert_eq!(cpp.construct("variable").unwrap().object_type, "member");
    assert_eq!(
        Lang::C
            .vocabulary()
            .construct("variable")
            .unwrap()
            .object_type,
        "var"
    );
    assert!(Lang::C.vocabulary().scope_directive.is_none());
    // `c:auto-header` places a header.
    assert!(Lang::C.vocabulary().construct("header").unwrap().auto);
    // The plugin and its one index.
    let plugin = plugin();
    let setup = lsdocs_plugin_sdk::Setup::with_settings(InitializeParams::default(), json!({}));
    let caps = serde_json::to_value(plugin.capabilities_for(&setup)).unwrap();
    let text = caps.to_string();
    assert!(text.contains("apidoc-clang-index"), "{caps:#}");
    assert!(!text.contains("apidoc-cpp-index"), "{caps:#}");
}

#[tokio::test]
async fn nested_namespaces() {
    let dir = Headers::new("nested", &[]);
    let page = ".. cpp:namespace:: outer\n\n   .. cpp:namespace:: inner\n\n      .. cpp:function:: void f()\n\n.. cpp:function:: void g()\n";
    let out = build(&dir.0, json!({"paths": []}), &[("guide.rst", page)]).await;
    assert_eq!(
        targets(&out),
        [
            "cpp namespace outer -> guide.rst#cpp.outer",
            "cpp namespace outer::inner -> guide.rst#cpp.outer.inner",
            "cpp function outer::inner::f -> guide.rst#cpp.outer.inner.f",
            "cpp function g -> guide.rst#cpp.g",
        ]
    );
}

#[tokio::test]
async fn names_carry_no_header() {
    let dir = Headers::new(
        "names",
        &[
            ("mylib/foo.h", "/** Adds. */\nint add(int a, int b);\n"),
            (
                "mylib/bar.hpp",
                "namespace ns {\n/** Does. */\nvoid f();\n}\n",
            ),
        ],
    );
    let found = dir.extract(json!({"paths": ["mylib"]}));
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
    assert_eq!(find(&found.items, "add").path, ["add"]);
    assert_eq!(find(&found.items, "ns::f").path, ["ns", "f"]);
    let page = "```{c:auto-function} add\n```\n\n```{cpp:auto-namespace} ns\n```\n";
    let out = build(&dir.0, json!({"paths": ["mylib"]}), &[("guide.md", page)]).await;
    let all = targets(&out);
    for expected in [
        "c function add -> guide.md#c.add",
        "cpp namespace ns -> guide.md#cpp.ns",
        "cpp function ns::f -> guide.md#cpp.ns.f",
    ] {
        assert!(all.contains(&expected.to_owned()), "{expected}: {all:?}");
    }
}

#[test]
fn reopened_namespaces_are_one() {
    let dir = Headers::new(
        "reopened",
        &[
            ("a.hpp", "namespace ns {\n/** A. */\nvoid a();\n}\n"),
            ("b.hpp", "namespace ns {\n/** B. */\nvoid b();\n}\n"),
        ],
    );
    let found = dir.extract(json!({"paths": ["a.hpp", "b.hpp"]}));
    let namespaces: Vec<&Item> = found
        .items
        .iter()
        .flat_map(Item::walk)
        .filter(|i| i.kind == ItemKind::Namespace)
        .collect();
    assert_eq!(namespaces.len(), 1);
    let members: Vec<&str> = namespaces[0].members.iter().map(Item::name).collect();
    assert_eq!(members, ["a", "b"]);
}

/// A header declaring `name`.
fn declaring(name: &str) -> String {
    format!("/** Declared. */\nint {name}(void);\n")
}

#[test]
fn header_language_by_extension() {
    let dir = Headers::new(
        "by-extension",
        &[("a.h", &declaring("a")), ("b.hpp", &declaring("b"))],
    );
    let found = dir.extract(json!({"paths": ["."]}));
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
    assert_eq!(domain_of(&found, "a.h"), "c");
    assert_eq!(domain_of(&found, "b.hpp"), "cpp");
}

#[test]
fn extensions_override() {
    let dir = Headers::new("override", &[("include/a.h", &declaring("a"))]);
    let found = dir.extract(json!({"paths": ["include"], "extensions": {"h": "cpp"}}));
    assert_eq!(domain_of(&found, "a.h"), "cpp");
}

#[test]
fn path_language_wins() {
    let dir = Headers::new(
        "path-language",
        &[
            ("include/a.h", &declaring("a")),
            ("include/b.h", &declaring("b")),
        ],
    );
    let found = dir.extract(json!({
        "paths": ["include", {"path": "include/a.h", "language": "c"}],
        "extensions": {"h": "cpp"}
    }));
    // Each header once, in the language of the closest entry naming one.
    assert_eq!(found.files, ["include/a.h", "include/b.h"]);
    assert_eq!(domain_of(&found, "a.h"), "c");
    assert_eq!(domain_of(&found, "b.h"), "cpp");
}

#[test]
fn unmapped_extension_warns() {
    let dir = Headers::new(
        "unmapped",
        &[
            ("include/a.h", &declaring("a")),
            ("include/x.inl", &declaring("x")),
        ],
    );
    let found = dir.extract(json!({"paths": ["include"]}));
    assert_eq!(found.files, ["include/a.h"]);
    let messages: Vec<&str> = found
        .diagnostics
        .iter()
        .map(|d| d.message.as_str())
        .collect();
    assert!(
        messages
            .iter()
            .any(|m| m.contains("x.inl") && m.contains("`extensions`")),
        "{messages:?}"
    );
    // Mapped, it is documented.
    let found = dir.extract(json!({"paths": ["include"], "extensions": {"inl": "cpp"}}));
    assert_eq!(found.files, ["include/a.h", "include/x.inl"]);
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
}

#[test]
fn language_args() {
    let text = "#ifdef ONLY_C\n/** Only in C. */\nint only(void);\n#endif\n";
    let dir = Headers::new("args", &[("a.h", text), ("b.hpp", text)]);
    let found = dir.extract(json!({"paths": ["a.h", "b.hpp"], "c_args": ["-DONLY_C"]}));
    let members = |file: &str| -> Vec<&str> {
        found
            .items
            .iter()
            .find(|h| h.location.as_ref().is_some_and(|l| l.file == file))
            .unwrap()
            .members
            .iter()
            .map(Item::name)
            .collect()
    };
    assert_eq!(members("a.h"), ["only"]);
    assert!(members("b.hpp").is_empty());
    // `args` reach both.
    let found = dir.extract(json!({"paths": ["a.h", "b.hpp"], "args": ["-DONLY_C"]}));
    assert!(
        found
            .items
            .iter()
            .all(|h| h.members.iter().any(|m| m.name() == "only"))
    );
}

#[tokio::test]
async fn cpp_ref_to_c_function_links_on_a_written_page() {
    let dir = Headers::new(
        "cpp-ref",
        &[
            ("math.h", "/** Adds. */\nint add(int a, int b);\n"),
            ("use.hpp", "/** Uses \\ref add. */\nvoid twice();\n"),
        ],
    );
    let page = "```{c:auto-function} add\n```\n\n```{cpp:auto-function} twice\n```\n";
    let out = build(
        &dir.0,
        json!({"paths": ["math.h", "use.hpp"]}),
        &[("guide.md", page)],
    )
    .await;
    let (guide, diagnostics) = &out.documents[0];
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    // The C++ comment's `\ref` falls back to the `c` domain, and the link
    // goes to where the page places `add`.
    assert!(
        links(&guide.children).contains(&"add -> #c.add".to_owned()),
        "{:?}",
        links(&guide.children)
    );
}

#[tokio::test]
async fn extern_c_is_a_c_target() {
    let dir = Headers::new(
        "extern-c",
        &[(
            "lib.hpp",
            "extern \"C\" {\n/** Adds. */\nint add(int a, int b);\n}\n/** Not C. */\nint sub(int a, int b);\n",
        )],
    );
    let found = dir.extract(json!({"paths": ["lib.hpp"]}));
    let add = find(&found.items, "add");
    assert_eq!(add.extra.get("linkage").map(String::as_str), Some("C"));
    assert!(!find(&found.items, "sub").extra.contains_key("linkage"));
    assert_eq!(
        Clang.also_in(add),
        [("c".to_owned(), vec!["add".to_owned()])]
    );
    let page = "```{cpp:auto-function} add\n```\n\n```{cpp:auto-function} sub\n```\n";
    let out = build(&dir.0, json!({"paths": ["lib.hpp"]}), &[("guide.md", page)]).await;
    let all = targets(&out);
    for expected in [
        "cpp function add -> guide.md#cpp.add",
        "c function add -> guide.md#cpp.add",
    ] {
        assert!(all.contains(&expected.to_owned()), "{expected}: {all:?}");
    }
    assert!(
        !all.iter().any(|t| t.starts_with("c function sub")),
        "{all:?}"
    );
}

#[tokio::test]
async fn scoped_enum_construct() {
    let dir = Headers::new(
        "scoped-enum",
        &[(
            "e.hpp",
            "/** A. */\nenum class A { x };\n/** B. */\nenum struct B { y };\n/** C. */\nenum C { z };\n",
        )],
    );
    let found = dir.extract(json!({"paths": ["e.hpp"]}));
    let constructs: Vec<Option<&str>> = ["A", "B", "C"]
        .iter()
        .map(|n| find(&found.items, n).construct.as_deref())
        .collect();
    assert_eq!(constructs, [Some("enum-class"), Some("enum-struct"), None]);
    let page = "```{cpp:auto-enum-class} A\n```\n\n```{cpp:auto-enum-struct} B\n```\n\n```{cpp:auto-enum} C\n```\n";
    let out = build(&dir.0, json!({"paths": ["e.hpp"]}), &[("guide.md", page)]).await;
    let all = targets(&out);
    for expected in [
        "cpp enum-class A -> guide.md#cpp.A",
        "cpp enum-struct B -> guide.md#cpp.B",
        "cpp enum C -> guide.md#cpp.C",
    ] {
        assert!(all.contains(&expected.to_owned()), "{expected}: {all:?}");
    }
}

#[test]
fn docs_map_points_at_docs_text() {
    for path in ["include/geo/vec.h", "include/geo/shapes.hpp"] {
        let found = extract(json!({"paths": [path]}));
        let source = std::fs::read_to_string(root().join(path)).unwrap();
        let mut mapped = 0;
        for item in found.items.iter().flat_map(Item::walk) {
            let Some(docs) = &item.docs else { continue };
            // The header's own comment has no positions.
            if item.kind == ItemKind::Module {
                continue;
            }
            assert!(!item.docs_map.is_empty(), "{}", item.qualified("."));
            mapped += 1;
            for pair in &item.docs_map {
                let text = &docs[pair.text[0] as usize..pair.text[1] as usize];
                let from = &source[pair.source[0] as usize..pair.source[1] as usize];
                if text.len() == from.len() {
                    // A run of the comment as it is.
                    assert_eq!(text, from, "{}", item.qualified("."));
                } else {
                    // A token: the whole construct it stands for.
                    assert!(text.starts_with('\u{E000}'), "{text:?} for {from:?}");
                    let original = item
                        .docs_nodes
                        .iter()
                        .any(|n| from.contains(n.original.lines().next().unwrap_or_default()));
                    assert!(original, "{from:?} in {:?}", item.docs_nodes);
                }
            }
        }
        assert!(mapped > 0, "{path}");
    }
}

/// Each reference in `comment`: its target and its title. The text left
/// is checked against `rest`, where `$` stands for a reference.
fn references(name: &str, comment: &str, rest: &str) -> Vec<(String, Option<String>)> {
    let file = format!("{}\nvoid f(void);\n{0}\n#define M 1\n", starred(comment));
    let dir = Headers::new(name, &[("h.h", &file)]);
    let found = dir.extract(json!({"paths": ["h.h"]}));
    let of = |path: &str| {
        let item = find(&found.items, path);
        let mut docs = item.docs.clone().unwrap_or_default();
        for i in 0..item.docs_nodes.len() {
            docs = docs.replace(&placeholder(i), "$");
        }
        assert_eq!(docs, rest);
        for (i, node) in item.docs_nodes.iter().enumerate() {
            let at = item.docs.as_ref().unwrap().find(&placeholder(i)).unwrap();
            let span = item
                .docs_map
                .iter()
                .find(|s| s.text[0] as usize == at)
                .unwrap();
            let from = &file[span.source[0] as usize..span.source[1] as usize];
            assert_eq!(
                from.replace("\n * ", "\n"),
                node.original,
                "{path}: {comment}"
            );
        }
        item.docs_nodes
            .iter()
            .map(|n| match &n.node {
                DocNode::Role { target, title, .. } => (target.clone(), title.clone()),
                other => panic!("{other:?}"),
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(of("f"), of("M"));
    of("f")
}

/// `\ref` with a title, and `\link` over lines.
#[test]
fn references_with_a_title() {
    let titled = |target: &str, title: &str| (target.to_owned(), Some(title.to_owned()));
    let plain = |target: &str| (target.to_owned(), None);
    for (comment, rest, expected) in [
        (
            "See \\ref add \"the adder\", or @ref sub.",
            "See $, or $.",
            vec![titled("add", "the adder"), plain("sub")],
        ),
        (
            "See \\ref add. \"Quoted\" and \\ref sub \"open.",
            "See $. \"Quoted\" and $ \"open.",
            vec![plain("add"), plain("sub")],
        ),
        (
            "See \\link add the\nadder \\endlink and \\link sub\nthe other \\endlink.\nMore.",
            "See $ and $.\nMore.",
            vec![titled("add", "the adder"), titled("sub", "the other")],
        ),
        (
            "See \\link add the\n\nadder \\endlink #sub",
            "See \\link add the\n\nadder \\endlink $",
            vec![plain("sub")],
        ),
        (
            "See \\link add the\n\\param x \\endlink",
            "See \\link add the\n\\param x \\endlink",
            vec![],
        ),
        (
            "See \\link add the one\\endlink and\nthen \\link sub the\nother\\endlink, \\link sub\\endlink.",
            "See $ and\nthen $, $.",
            vec![
                titled("add", "the one"),
                titled("sub", "the other"),
                plain("sub"),
            ],
        ),
        // The first is not closed.
        (
            "See \\link add the \\link sub it\\endlink",
            "See \\link add the $",
            vec![titled("sub", "it")],
        ),
        (
            "See \\ref add(int) \"it\" (or \\ref sub(int)).",
            "See $ (or $).",
            vec![titled("add", "it"), titled("sub", "sub(int)")],
        ),
        (
            "See `\\link add the`\nadder \\endlink",
            "See `\\link add the`\nadder \\endlink",
            vec![],
        ),
    ] {
        assert_eq!(
            references("titled-refs", comment, rest),
            expected,
            "{comment}"
        );
    }
}

/// What may name an item is a mention, unless a command takes it.
#[test]
fn names_are_mentions() {
    for (text, rest, expected) in [
        (
            "Runs add(), (sub()) and ::mul; std::string.",
            "Runs $, ($) and $; $.",
            &["add()", "sub()", "mul", "std::string"][..],
        ),
        (
            "Of Vec::add(Vec, int) and ns::~T().",
            "Of $(Vec, int) and $.",
            &["Vec::add", "ns::~T()"],
        ),
        ("\\return add() or 0", "\\return $ or 0", &["add()"]),
        ("\\param x sub() of it", "\\param x $ of it", &["sub()"]),
        ("\\see add() for more", "\\see $ for more", &["add()"]),
        ("\\sa add() for more", "\\sa $ for more", &["add()"]),
        (
            "One\\n add() or \\n sub()",
            "One\\n $ or \\n $",
            &["add()", "sub()"],
        ),
        ("\\f$x\\f$ add()", "\\f$x\\f$ $", &["add()"]),
        // Names the framework reads, or the parser.
        ("\\see add(), ns::sub()", "\\see add(), ns::sub()", &[]),
        ("\\sa add()", "\\sa add()", &[]),
        ("\\copydoc ns::add()", "\\copydoc ns::add()", &[]),
        ("\\throws ns::E if so", "\\throws ns::E if so", &[]),
        (
            "Use \\c add() and `add()`",
            "Use \\c add() and `add()`",
            &[],
        ),
        ("``` \nadd()\n```", "``` \nadd()\n```", &[]),
        ("\\code\nadd()\n\\endcode", "\\code\nadd()\n\\endcode", &[]),
        // No names.
        (
            "() add(1) a.add() http://a::b A<T>::b :: 1::2 a:::b a::",
            "() add(1) a.add() http://a::b A<T>::b :: 1::2 a:::b a::",
            &[],
        ),
    ] {
        let converted = super::text::convert(text, "c", None);
        let mut docs = converted.docs.clone();
        let mut found = Vec::new();
        for (i, node) in converted.nodes.iter().enumerate() {
            docs = docs.replace(&placeholder(i), "$");
            let DocNode::Mention { domain, target, .. } = &node.node else {
                panic!("{node:?}");
            };
            assert_eq!(domain, "c");
            assert_eq!(node.original.trim_start_matches("::"), target);
            found.push(target.as_str());
        }
        assert_eq!(docs, rest);
        assert_eq!(found, expected, "{text}");
    }
}

/// An override with no comment has its base's, read where that is.
#[test]
fn inherited_mentions_are_seen_from_the_base() {
    let dir = Headers::new(
        "inherited-mentions",
        &[(
            "h.hpp",
            "struct B {\n  /** Unlike stop(). */\n  virtual void run();\n  void stop();\n};\nstruct D : B {\n  void run() override;\n};\n",
        )],
    );
    let found = dir.extract(json!({"paths": ["h.hpp"]}));
    let scope = |name: &str| match &find(&found.items, name).docs_nodes[0].node {
        DocNode::Mention { target, scope, .. } => {
            assert_eq!(target, "stop()");
            scope.clone()
        }
        other => panic!("{other:?}"),
    };
    assert_eq!(scope("B::run"), None);
    assert_eq!(
        scope("D::run"),
        Some(vec!["B".to_owned(), "run".to_owned()])
    );
}

/// The cursor of a concept has no kind in libclang 10's API.
#[test]
fn concepts() {
    let dir = Headers::new(
        "concepts",
        &[(
            "h.hpp",
            "namespace geo {\n/** Has an area.\n * \\tparam T  The shape. */\ntemplate <typename T>\nconcept Shape = requires(const T &t) {\n  t.area();\n};\n\
             /// Small.\ntemplate <class T, int N = (1 > 2)> concept Small = (sizeof(T) < N);\n}\n\
             /** Draws. See Shape. */\ntemplate <geo::Shape S> void draw(const S &s);\n\
             template <class T> concept Later = true;\nnamespace detail { template <class T> concept In = true; }\n\
             /** \\concept Later\n * From below. */\n\
             static_assert(true);\n",
        )],
    );
    let found = dir.extract(json!({"paths": ["h.hpp"]}));
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
    let shape = find(&found.items, "geo::Shape");
    assert_eq!(shape.kind, ItemKind::Other("concept".into()));
    assert_eq!(shape.construct.as_deref(), Some("concept"));
    let text = |item: &Item| item.signature.clone().unwrap().text.unwrap();
    assert_eq!(
        text(shape),
        "template <typename T>\nconcept Shape = requires(const T &t) { ... }"
    );
    assert!(shape.docs.as_deref().unwrap().starts_with("Has an area."));
    assert_eq!(shape.location.as_ref().unwrap().line, Some(5));
    let small = find(&found.items, "geo::Small");
    assert_eq!(
        text(small),
        "template <class T, int N = (1 > 2)>\nconcept Small = (sizeof(T) < N)"
    );
    assert_eq!(small.docs.as_deref(), Some("Small."));
    // The name and what it says are not cut, and a macro may write the head.
    let dir = Headers::new(
        "concepts-long",
        &[(
            "h.hpp",
            "#define TPL(T) template <class T>\nTPL(T) concept Head = true;\n\
             template <typename Iterator, typename Sentinel, typename Difference>\n\
             concept Long = (sizeof(Iterator) + sizeof(Sentinel) + sizeof(Difference) > 100000);\n",
        )],
    );
    let long = dir.extract(json!({"paths": ["h.hpp"]}));
    assert_eq!(
        text(find(&long.items, "Head")),
        "TPL(T) concept Head = true"
    );
    assert!(text(find(&long.items, "Long")).ends_with("sizeof(Difference) > 100000)"));
    assert_eq!(
        find(&found.items, "Later").docs.as_deref(),
        Some("From below.")
    );
    assert!(find(&found.items, "draw").docs.is_some());
}

/// References in parentheses, and to a label.
#[test]
fn references_in_parentheses() {
    let plain = |target: &str| (target.to_owned(), None);
    assert_eq!(
        references("in-parens", "Adds (\\ref add), (#sub).", "Adds ($), ($)."),
        [plain("add"), plain("sub")]
    );
    // Parentheses of their own are shown, and are not of the name.
    let titled = |target: &str, title: &str| (target.to_owned(), Some(title.to_owned()));
    assert_eq!(
        references(
            "own-parens",
            "\\ref add(), #sub(), \\ref T::operator()() and \\link add() it\\endlink",
            "$, $, $ and $"
        ),
        [
            titled("add", "add()"),
            titled("sub", "sub()"),
            titled("T::operator()", "T::operator()()"),
            titled("add", "it"),
        ]
    );
    assert_eq!(
        references("operators", "\\ref T::operator()", "$"),
        [plain("T::operator()")]
    );
}

/// `\ref` to a section or an anchor of any header, which wins over an item.
#[test]
fn references_to_labels() {
    let dir = Headers::new(
        "labels",
        &[
            (
                "a.h",
                "/** Uses \\ref how, \\ref here \"this\", \\link f it\\endlink, \\ref g, #f.\n * `\\anchor g` */\nvoid f(void);\n",
            ),
            (
                "b.h",
                "/** @file\n * \\subsection how How it works\n * An \\anchor here, an anchor. */\n/** \\section f F\n * \\code\n * \\anchor g\n * \\endcode */\nvoid g(void);\n",
            ),
        ],
    );
    let found = dir.extract(json!({"paths": ["a.h", "b.h"]}));
    let targets: Vec<String> = find(&found.items, "f")
        .docs_nodes
        .iter()
        .map(|n| match &n.node {
            DocNode::Role {
                domain,
                role,
                target,
                title,
            } => format!(
                "{domain}:{role} {target} {}",
                title.as_deref().unwrap_or("-")
            ),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        targets,
        [
            "std:ref how -",
            "std:ref here this",
            "std:ref f it",
            "c:obj g -",
            "c:obj f -"
        ]
    );
}

/// Links that nothing closes are looked at once.
#[test]
fn many_open_links_are_read_fast() {
    let text = "See \\link a b\n".repeat(4000);
    let start = std::time::Instant::now();
    let converted = super::text::convert(&text, "c", None);
    assert!(converted.nodes.is_empty());
    assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
}

/// A macro's comment is found where it is, also when it starts with a
/// line like another one.
#[test]
fn a_macro_comment_is_mapped_from_its_start() {
    let source = "///\n/// Other.\n///\nint x;\n///\n/// One.\n///\n/// Two.\n///\n#define M 1\n";
    let dir = Headers::new("macro-map", &[("h.h", source)]);
    let found = dir.extract(json!({"paths": ["h.h"]}));
    let item = find(&found.items, "M");
    assert_eq!(item.docs.as_deref(), Some("One.\n\nTwo."));
    let mapped: Vec<&str> = item
        .docs_map
        .iter()
        .map(|s| &source[s.source[0] as usize..s.source[1] as usize])
        .filter(|s| !s.is_empty())
        .collect();
    assert_eq!(mapped, ["One.", "Two."]);
}

/// The source paths of the documents a run wrote.
fn sources(run: &TestRun) -> Vec<&str> {
    run.documents
        .iter()
        .map(|(d, _)| d.source.as_str())
        .collect()
}

#[tokio::test]
async fn header_and_item_of_one_name_are_distinct() {
    let dir = Headers::new(
        "same-name",
        &[
            ("geo.hpp", "namespace geo {\n/** F. */\nvoid f();\n}\n"),
            ("point.h", "/** A point. */\nstruct point { int x; };\n"),
        ],
    );
    let page = "```{cpp:auto-namespace} geo\n```\n\n```{c:auto-struct} point\n```\n";
    let out = build(
        &dir.0,
        json!({"paths": ["geo.hpp", "point.h"]}),
        &[("guide.md", page)],
    )
    .await;
    let all = targets(&out);
    for expected in [
        "cpp namespace geo -> guide.md#cpp.geo",
        "c struct point -> guide.md#c.point",
    ] {
        assert!(all.contains(&expected.to_owned()), "{expected}: {all:?}");
    }
    // The headers `geo.hpp` and `point.h` are indexed apart from the
    // namespace `geo` and the struct `point`: no anchor is shared.
    let mut anchors: Vec<&str> = all.iter().map(|t| t.rsplit('#').next().unwrap()).collect();
    anchors.sort_unstable();
    let count = anchors.len();
    anchors.dedup();
    assert_eq!(anchors.len(), count, "{all:?}");
}

#[test]
fn extern_cpp_inside_extern_c_is_not_c() {
    let dir = Headers::new(
        "extern-cpp",
        &[(
            "lib.hpp",
            "extern \"C\" {\nextern \"C++\" {\n/** G. */\nint g(int a);\n}\n/** H. */\nint h(int a);\n}\n",
        )],
    );
    let found = dir.extract(json!({"paths": ["lib.hpp"]}));
    let g = find(&found.items, "g");
    assert_ne!(g.extra.get("linkage").map(String::as_str), Some("C"));
    assert!(Clang.also_in(g).is_empty());
    let h = find(&found.items, "h");
    assert_eq!(h.extra.get("linkage").map(String::as_str), Some("C"));
}

#[test]
fn bases_are_as_written() {
    let dir = Headers::new(
        "bases",
        &[(
            "a.hpp",
            "#define BASE A\n#define PUB public\n#define PA public A\n#define ID(x) x\n\
             namespace n { struct A {}; template <class... T> struct B {}; }\nusing namespace n;\n\
             struct D : public virtual /* why */ A, protected // the base\n B<const char *, unsigned int>, n::B<int> {};\n\
             struct M1 : BASE {};\nstruct M2 : PUB A {};\nstruct M3 : PA {};\nstruct M4 : public ID(A) {};\n",
        )],
    );
    let found = dir.extract(json!({"paths": ["a.hpp"]}));
    assert_eq!(
        find(&found.items, "D").bases,
        ["A", "B<const char *, unsigned int>", "n::B<int>"]
    );
    // Older versions of libclang name these in full.
    for name in ["M1", "M2", "M3", "M4"] {
        let bases = &find(&found.items, name).bases;
        assert!(
            ["A", "n::A"].contains(&bases[0].as_str()),
            "{name}: {bases:?}"
        );
    }
}

/// A block that a macro or an included file opens is one all the same; what
/// that file declares is not the header's.
#[test]
fn extern_c_from_elsewhere() {
    let dir = Headers::new(
        "extern-c-macro",
        &[
            (
                "lib.hpp",
                "#define BEGIN_DECLS extern \"C\" {\n#define END_DECLS }\nBEGIN_DECLS\n\
                 /** F. */\nint f(int a);\nEND_DECLS\n#include \"open.inc\"\n/** G. */\nint g(int a);\n}\n\
                 /** H. */\nint h(int a);\n\
                 #define EXTERN_CXX extern \"C++\"\n\
                 BEGIN_DECLS\nEXTERN_CXX int i(int a);\nEND_DECLS\nEXTERN_CXX { int j(int a); }\n",
            ),
            ("open.inc", "extern \"C\" {\nint theirs(int a);\n"),
        ],
    );
    let found = dir.extract(json!({"paths": ["lib.hpp"]}));
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
    for (name, linkage) in [
        ("f", Some("C")),
        ("g", Some("C")),
        ("h", None),
        ("i", Some("C++")),
        ("j", Some("C++")),
    ] {
        let item = find(&found.items, name);
        assert_eq!(
            item.extra.get("linkage").map(String::as_str),
            linkage,
            "{name}"
        );
    }
    let mut all = found.items.iter().flat_map(Item::walk);
    assert!(!all.any(|i| i.name() == "theirs"));
}

#[test]
fn extern_c_reaches_into_namespaces() {
    let dir = Headers::new(
        "extern-c-ns",
        &[(
            "lib.hpp",
            "extern \"C\" {\nnamespace ns {\n/** F. */\nvoid f();\n}\n/** S. */\nstruct S {\n/** X. */\nint x;\n};\n}\n",
        )],
    );
    let found = dir.extract(json!({"paths": ["lib.hpp"]}));
    let f = find(&found.items, "ns::f");
    assert_eq!(f.extra.get("linkage").map(String::as_str), Some("C"));
    assert_eq!(Clang.also_in(f), [("c".to_owned(), vec!["f".to_owned()])]);
    assert!(!find(&found.items, "ns").extra.contains_key("linkage"));
    assert!(!find(&found.items, "S::x").extra.contains_key("linkage"));
}

#[tokio::test]
async fn auto_directives_place_every_kind() {
    let dir = Headers::new(
        "every-kind",
        &[
            (
                "k.hpp",
                "/** A point. */\nstruct P {\n/** Makes. */\nP();\n/** Ends. */\n~P();\n/** Norm. */\ndouble norm() const;\n/** Truth. */\nexplicit operator bool() const;\n};\n",
            ),
            (
                "k.h",
                "/** Most. */\nstatic const int MAXV = 3;\n/** Anonymous. */\nenum { A1, A2 };\n",
            ),
        ],
    );
    let page = "```{cpp:auto-function} P::norm\n```\n\n```{cpp:auto-function} P::P\n```\n\n```{cpp:auto-function} P::~P\n```\n\n```{c:auto-variable} MAXV\n```\n\n```{c:auto-enumerator} A1\n```\n\nSee {c:enumerator}`A1` and {cpp:func}`P::norm`.\n";
    let out = build(
        &dir.0,
        json!({"paths": ["k.hpp", "k.h"]}),
        &[("guide.md", page)],
    )
    .await;
    let (guide, diagnostics) = &out.documents[0];
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let blocks: Vec<&str> = guide
        .descendants()
        .filter_map(|n| match n {
            Node::CodeBlock(c) => Some(c.value.as_str()),
            _ => None,
        })
        .collect();
    for expected in [
        "double norm() const",
        "P()",
        "~P()",
        "static const int MAXV = 3",
        "A1",
    ] {
        assert!(blocks.contains(&expected), "no {expected:?} in {blocks:?}");
    }
    let all = links(&guide.children);
    for expected in ["A1 -> #c.A1", "P::norm() -> #cpp.P.norm"] {
        assert!(all.contains(&expected.to_owned()), "{expected}: {all:?}");
    }
    // A conversion function's name has a space: no auto directive takes it.
    let found = dir.extract(json!({"paths": ["k.hpp"]}));
    assert_eq!(
        find(&found.items, "P::operator bool").construct.as_deref(),
        Some("function")
    );
}

/// A directory with a header, a C source and a README.
fn mixed_dir(name: &str) -> Headers {
    Headers::new(
        name,
        &[
            ("inc/a.h", &declaring("a")),
            ("inc/a.c", "int a(void) { return 0; }\n"),
            ("inc/README.md", "# Headers\n"),
        ],
    )
}

#[test]
fn walks_keep_mapped_files_only() {
    let dir = mixed_dir("walk-language");
    let found = dir.extract(json!({"paths": [{"path": "inc", "language": "c"}]}));
    assert_eq!(found.files, ["inc/a.h"]);
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
    let dir = mixed_dir("walk-plain");
    let found = dir.extract(json!({"paths": ["inc"]}));
    assert_eq!(found.files, ["inc/a.h"]);
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
}

#[test]
fn listed_unmapped_file_warns() {
    let dir = Headers::new("listed-unmapped", &[("x.inl", &declaring("x"))]);
    let found = dir.extract(json!({"paths": ["x.inl"]}));
    assert!(found.files.is_empty(), "{:?}", found.files);
    assert!(
        found
            .diagnostics
            .iter()
            .any(|d| d.message.contains("x.inl") && d.message.contains("`extensions`")),
        "{:?}",
        found.diagnostics
    );
    // With a language, it is documented.
    let found = dir.extract(json!({"paths": [{"path": "x.inl", "language": "cpp"}]}));
    assert_eq!(found.files, ["x.inl"]);
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
}

#[tokio::test]
async fn writes_link_roles() {
    let dir = Headers::new("link-roles", &[]);
    let out = build(&dir.0, json!({"paths": []}), &[]).await;
    let entries: Vec<Value> = out
        .entries("link-roles")
        .into_iter()
        .map(|e| e.value)
        .collect();
    for entry in [
        json!({"domain": "cpp", "role": "func", "kinds": ["function"], "domains": ["cpp", "c", "obj-c"]}),
        json!({"domain": "c", "role": "func", "kinds": ["function"], "domains": ["c"]}),
        json!({"domain": "obj-c", "role": "func", "kinds": ["function"], "domains": ["obj-c", "c", "cpp"]}),
    ] {
        assert!(entries.contains(&entry), "no {entry} in {entries:#?}");
    }
}

/// The recorded nodes of the function `f` in a header `h.h` with `docs`
/// as its comment (and, for C++, `h.hpp`).
fn doc_nodes(name: &str, file: &str, comment: &str) -> (Item, Headers) {
    let dir = Headers::new(name, &[(file, &format!("{comment}\nvoid f(void);\n"))]);
    let found = dir.extract(json!({"paths": [file]}));
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
    (find(&found.items, "f").clone(), dir)
}

fn role(domain: &str, target: &str, title: Option<&str>) -> DocNode {
    DocNode::Role {
        domain: domain.to_owned(),
        role: "obj".to_owned(),
        target: target.to_owned(),
        title: title.map(str::to_owned),
    }
}

#[test]
fn ref_becomes_a_role_node() {
    let (item, _dir) = doc_nodes("ref-node", "h.h", "/** Uses \\ref add, and #sub. */");
    assert_eq!(
        item.docs.as_deref(),
        Some(format!("Uses {}, and {}.", placeholder(0), placeholder(1)).as_str())
    );
    assert_eq!(
        item.docs_nodes,
        [
            RecordedNode {
                node: role("c", "add", None),
                original: "\\ref add".to_owned()
            },
            RecordedNode {
                node: role("c", "sub", None),
                original: "#sub".to_owned()
            },
        ]
    );
    // In a C++ header the role is `cpp`'s.
    let (item, _dir) = doc_nodes("ref-node-cpp", "h.hpp", "/** Uses @ref add. */");
    assert_eq!(item.docs_nodes[0].node, role("cpp", "add", None));
    assert_eq!(item.docs_nodes[0].original, "@ref add");
}

#[test]
fn link_keeps_its_title() {
    let (item, _dir) = doc_nodes(
        "link-node",
        "h.h",
        "/** See \\link add the adder \\endlink. */",
    );
    assert_eq!(
        item.docs.as_deref(),
        Some(format!("See {}.", placeholder(0)).as_str())
    );
    assert_eq!(item.docs_nodes[0].node, role("c", "add", Some("the adder")));
    assert_eq!(
        item.docs_nodes[0].original,
        "\\link add the adder \\endlink"
    );
}

/// `docs` as a block comment.
fn starred(docs: &str) -> String {
    format!("/**\n * {}\n */", docs.replace('\n', "\n * "))
}

#[test]
fn markup_is_the_parsers() {
    let docs = "A \\b foo, an \\e idea, \\em one, \\a two, \\p x and \\c f().\n\\code{.py}\nx = 1\n\\endcode\n\\verbatim\na\n\\endverbatim";
    let (item, _dir) = doc_nodes("markup", "h.h", &starred(docs));
    assert_eq!(item.docs.as_deref(), Some(docs));
    assert!(item.docs_nodes.is_empty(), "{:?}", item.docs_nodes);
}

#[test]
fn references_in_code_stay_text() {
    for code in [
        "Write `\\ref x` as is.",
        "```\n#include <a> @ref z\n```",
        "- One:\n  ~~~c\n  #include <a>\n  ~~~",
        "\\code\n#include <a>\n\n#define B\n\\endcode",
        "@code{.c}\n#include <a>\n@endcode",
        "\\verbatim\n#include \\ref z\n\\endverbatim",
        "\\code #include <a> \\endcode",
        "-# \\code\n   #include <a>\n   \\endcode",
        "\\return \\code\n#include <a>\n\\endcode",
    ] {
        let docs = format!("{code}\n\nThen #sub.");
        let (item, _dir) = doc_nodes("literal", "h.h", &starred(&docs));
        let expected = format!("{code}\n\nThen {}.", placeholder(0));
        assert_eq!(item.docs.as_deref(), Some(expected.as_str()));
        assert_eq!(item.docs_nodes[0].node, role("c", "sub", None));
    }
}

#[test]
fn code_blocks_default_to_the_headers_language() {
    let language = |lang: Lang, written: Option<&str>| {
        let mut block = CodeBlock {
            language: written.map(str::to_owned),
            ..CodeBlock::default()
        };
        lang.code_block(&mut block);
        block.language.unwrap()
    };
    assert_eq!(language(Lang::C, None), "c");
    assert_eq!(language(Lang::Cpp, None), "cpp");
    assert_eq!(language(Lang::Cpp, Some("text")), "text");
}

#[test]
fn comments_are_doxygens() {
    assert_eq!(Lang::C.doc_style(), DocStyle::Doxygen);
    assert_eq!(Lang::Cpp.doc_style(), DocStyle::Doxygen);
}

/// libclang joins a comment to the one right above it, and takes one of
/// a group or file for the declaration's below it.
#[test]
fn comments_of_other_things_are_not_the_items() {
    for (comment, expected) in [
        (
            "/** \\defgroup io Input\n * Its text.\n * \\ingroup all */\n/** Doc. */",
            Some("Doc."),
        ),
        ("/** @file\n * The file. */\n/** Doc. */", Some("Doc.")),
        (
            "/** \\addtogroup io\n * @{ */\n/// Doc.\n/// More.",
            Some("Doc.\nMore."),
        ),
        ("/// \\page p Page\n/// Text.\n/** Doc. */", Some("Doc.")),
        ("/** \\defgroup io Input */", None),
        ("/// \\name Section\n/// Its text.", None),
        // A brace of a group is no text.
        ("///@{\n/// Doc.", Some("Doc.")),
        ("/** Doc.\n * @} */", Some("Doc.")),
        // The item's own comments are all kept.
        ("/** Brief. */\n/** Details. */", Some("Brief.\nDetails.")),
        (
            "/** Has \\defgroup in it. */",
            Some("Has \\defgroup in it."),
        ),
        (
            "/**\n * \\code\n * \\defgroup x X\n * @{\n * \\endcode\n */",
            Some("\\code\n\\defgroup x X\n@{\n\\endcode"),
        ),
    ] {
        let (item, dir) = doc_nodes("others", "h.h", comment);
        assert_eq!(item.docs.as_deref(), expected, "{comment}");
        let source = std::fs::read_to_string(dir.0.join("h.h")).unwrap();
        for span in &item.docs_map {
            let text = &expected.unwrap()[span.text[0] as usize..span.text[1] as usize];
            assert_eq!(
                text,
                &source[span.source[0] as usize..span.source[1] as usize]
            );
        }
        assert_eq!(item.docs_map.is_empty(), expected.is_none(), "{comment}");
        // A macro's comment is found another way.
        let (_, dir) = doc_nodes("others-macro", "h.h", &format!("{comment}\n#define M 1\n"));
        let found = dir.extract(json!({"paths": ["h.h"]}));
        let docs = find(&found.items, "M").docs.clone();
        assert!(!docs.unwrap_or_default().contains("Its text"), "{comment}");
    }
}

/// `\internal` hides the text up to `\endinternal` or the comment's end;
/// `private = true` shows it.
#[test]
fn internal_text_is_hidden() {
    use Visibility::{Private, Public};
    for (comment, visibility, shown, whole) in [
        (
            "Adds.\n\\internal\nSlow.",
            Public,
            "Adds.",
            "Adds.\n\nSlow.",
        ),
        (
            "Adds.\n@internal\nSlow.\n@endinternal\n\\param x X.",
            Public,
            "Adds.\n\n\\param x X.",
            "Adds.\n\nSlow.\n\n\\param x X.",
        ),
        ("Adds. \\internal Slow.", Public, "Adds.", "Adds.\nSlow."),
        (
            "Adds \\internal slowly \\endinternal up.",
            Public,
            "Adds\nup.",
            "Adds\nslowly\nup.",
        ),
        // Nothing else is said of the item, or the command marks it.
        ("\\internal\nSlow.", Private, "", "Slow."),
        ("Adds.\n@internal", Private, "Adds.", "Adds."),
        ("Adds.\n\\private", Private, "Adds.", "Adds."),
        ("\\private Helper.", Private, "Helper.", "Helper."),
        ("@private \\brief F.", Private, "\\brief F.", "\\brief F."),
        // A command that is no prose says nothing of the item, and a
        // group tag in internal text counts.
        (
            "\\ingroup g\n\\internal\nSlow.",
            Private,
            "\\ingroup g",
            "\\ingroup g\n\nSlow.",
        ),
        (
            "Adds.\n\\internal\nSlow.\n\\ingroup g",
            Public,
            "Adds.\n\\ingroup g",
            "Adds.\n\nSlow.\n\\ingroup g",
        ),
        (
            "\\internal \\code\nx();\n\\endcode",
            Private,
            "",
            "\\code\nx();\n\\endcode",
        ),
        ("It`s. \\internal Slow.", Public, "It`s.", "It`s.\nSlow."),
        // Not on a line of its own, it does not mark the item.
        ("Adds. @internal", Public, "Adds.", "Adds."),
        // Mentioned only.
        (
            "Has `\\internal` text.",
            Public,
            "Has `\\internal` text.",
            "Has `\\internal` text.",
        ),
        (
            "A.\n\\code\n\\internal\n\\private\n\\endcode",
            Public,
            "A.\n\\code\n\\internal\n\\private\n\\endcode",
            "A.\n\\code\n\\internal\n\\private\n\\endcode",
        ),
        (
            "In C:\\internal\\x.",
            Public,
            "In C:\\internal\\x.",
            "In C:\\internal\\x.",
        ),
        (
            "A \\privatesection.",
            Public,
            "A \\privatesection.",
            "A \\privatesection.",
        ),
    ] {
        let file = format!("{}\nvoid f(void);\n{0}\n#define M 1\n", starred(comment));
        let dir = Headers::new("internal", &[("h.h", &file)]);
        for (private, expected) in [(false, shown), (true, whole)] {
            let found = dir.extract(json!({"paths": ["h.h"], "private": private}));
            for name in ["f", "M"] {
                let item = find(&found.items, name);
                assert_eq!(item.visibility, visibility, "{name}: {comment}");
                assert_eq!(
                    item.docs.as_deref().unwrap_or_default(),
                    expected,
                    "{name}: {comment}"
                );
                for span in &item.docs_map {
                    assert_eq!(
                        &expected[span.text[0] as usize..span.text[1] as usize],
                        &file[span.source[0] as usize..span.source[1] as usize],
                        "{name}: {comment}"
                    );
                }
                assert_eq!(item.docs_map.is_empty(), expected.is_empty(), "{comment}");
            }
        }
    }
}

/// An opaque type, a namespace and the member above a macro.
#[test]
fn private_marks_of_other_declarations() {
    let dir = Headers::new(
        "private-marks",
        &[(
            "h.hpp",
            "/** \\private */\nstruct opaque;\nnamespace n { int a; }\n/** \\private */\nnamespace n { int b; }\n/** \\private\n * Old. */\nint old;\nint t; /**< T. */\n#define M 1\n",
        )],
    );
    let found = dir.extract(json!({"paths": ["h.hpp"], "private": true}));
    for name in ["opaque", "n"] {
        assert_eq!(
            find(&found.items, name).visibility,
            Visibility::Private,
            "{name}"
        );
    }
    let of_macro = find(&found.items, "M");
    assert_eq!(of_macro.docs, None);
    assert_eq!(of_macro.visibility, Visibility::Public);
}

/// `\internal` ends with its comment; a header's own may have one too.
#[test]
fn internal_text_of_joined_and_file_comments() {
    let dir = Headers::new(
        "internal-parts",
        &[(
            "h.h",
            "/** @file\n * The file.\n * \\internal\n * Secret. */\n\n/** Brief.\n * \\internal\n * Slow. */\n/** Details.\n * More. */\nvoid f(void);\n",
        )],
    );
    let found = dir.extract(json!({"paths": ["h.h"]}));
    assert_eq!(found.items[0].docs.as_deref(), Some("The file."));
    assert_eq!(
        find(&found.items, "f").docs.as_deref(),
        Some("Brief.\nDetails.\nMore.")
    );
}

/// A table's row that is internal in part stays one row, each part with its
/// place.
#[test]
fn internal_text_in_a_table_row() {
    let comment = "/** Uses.\n *\n * | a | b |\n * |---|---|\n * | 1 | two \\internal secret \\endinternal words |\n * | 3 | \\internal 4 \\endinternal | */";
    let file = format!("{comment}\nvoid f(void);\n{comment}\n#define M 1\n");
    let dir = Headers::new("internal-row", &[("h.h", &file)]);
    for (private, rows) in [
        (false, "| 1 | two words |\n| 3 | |"),
        (true, "| 1 | two secret words |\n| 3 | 4 |"),
    ] {
        let found = dir.extract(json!({"paths": ["h.h"], "private": private}));
        for name in ["f", "M"] {
            let item = find(&found.items, name);
            let docs = item.docs.as_deref().unwrap();
            assert_eq!(docs, format!("Uses.\n\n| a | b |\n|---|---|\n{rows}"));
            let mapped: String = item
                .docs_map
                .iter()
                .map(|p| {
                    let text = &docs[p.text[0] as usize..p.text[1] as usize];
                    assert_eq!(text, &file[p.source[0] as usize..p.source[1] as usize]);
                    text
                })
                .collect();
            assert_eq!(mapped, docs.replace('\n', ""));
        }
    }
}

/// What a file's own comment says has a place too.
#[test]
fn private_file_comment() {
    let dir = Headers::new(
        "private-file",
        &[(
            "h.h",
            "/** \\file\n * \\private\n * Hidden. */\nvoid f(void);\n",
        )],
    );
    let docs = |private: bool| {
        let found = dir.extract(json!({"paths": ["h.h"], "private": private}));
        assert_eq!(find(&found.items, "f").name(), "f");
        found.items[0].docs.clone()
    };
    assert_eq!(docs(false), None);
    assert_eq!(docs(true).as_deref(), Some("Hidden."));
}

#[test]
fn file_comments_are_placed() {
    for (name, file) in [
        (
            "block",
            "#pragma once\n/**\n * @file\n * The *file*, see \\ref f.\n *\n * More.\n */\nvoid f(void);\n",
        ),
        (
            "crlf",
            "/**\r\n * \\file h.h\r\n * The *file*, see \\ref f.\r\n *\r\n * More.\r\n */\r\nvoid f(void);\r\n",
        ),
        (
            "lines",
            "/// The *file*, see \\ref f.\n///\n/// @file\n/// More.\n\nvoid f(void);\n",
        ),
        (
            "last",
            "void f(void);\n/*! \\file\n    The *file*, see \\ref f.\n\n    More. */",
        ),
    ] {
        let dir = Headers::new(&format!("file-{name}"), &[("h.h", file)]);
        let found = dir.extract(json!({"paths": ["h.h"]}));
        let header = &found.items[0];
        assert_eq!(header.location.as_ref().unwrap().file, "h.h");
        let mapped: Vec<&str> = header
            .docs_map
            .iter()
            .map(|p| &file[p.source[0] as usize..p.source[1] as usize])
            .collect();
        assert_eq!(
            mapped,
            ["The *file*, see ", "\\ref f", ".", "More."],
            "{name}"
        );
    }
}

/// A comment's lines are found in it, not in the one joined to it.
#[test]
fn joined_comments_are_placed_apart() {
    let (item, dir) = doc_nodes(
        "apart",
        "h.h",
        "/** \\defgroup io\n * Same. */\n/** Same. */",
    );
    let source = std::fs::read_to_string(dir.0.join("h.h")).unwrap();
    assert_eq!(
        item.docs_map[0].source[0] as usize,
        source.rfind("Same.").unwrap()
    );
}

#[test]
fn docs_map_covers_tokens_and_runs() {
    let comment = "/**\n * See \\ref add here.\n * \\code\n * int x;\n * \\endcode\n */";
    let (item, dir) = doc_nodes("map-tokens", "h.h", comment);
    let source = std::fs::read_to_string(dir.0.join("h.h")).unwrap();
    let docs = item.docs.as_deref().unwrap();
    let mapped: Vec<(&str, &str)> = item
        .docs_map
        .iter()
        .map(|p| {
            (
                &docs[p.text[0] as usize..p.text[1] as usize],
                &source[p.source[0] as usize..p.source[1] as usize],
            )
        })
        .collect();
    let token = placeholder(0);
    assert_eq!(
        mapped,
        [
            ("See ", "See "),
            (token.as_str(), "\\ref add"),
            (" here.", " here."),
            ("\\code", "\\code"),
            ("int x;", "int x;"),
            ("\\endcode", "\\endcode"),
        ]
    );
}

/// The signature and comment of each overload of `item`.
fn overloads(item: &Item) -> Vec<(&str, Option<&str>)> {
    assert!(item.signature.is_none());
    item.overloads
        .iter()
        .map(|o| {
            let signature = o.signature.as_ref().and_then(|s| s.text.as_deref());
            (signature.unwrap(), o.docs.as_deref())
        })
        .collect()
}

#[test]
fn overloads_have_their_comments() {
    let dir = Headers::new(
        "overloads",
        &[(
            "o.hpp",
            "void f(int a);\n/** Calls \\ref g. */\nvoid f(double a);\n/** \\ingroup g */\nvoid f(char a);\n",
        )],
    );
    let found = dir.extract(json!({"paths": ["o.hpp"]}));
    let f = find(&found.items, "f");
    assert_eq!(f.docs, None);
    let calls = format!("Calls {}.", placeholder(0));
    assert_eq!(
        overloads(f),
        [
            ("void f(int a)", None),
            ("void f(double a)", Some(calls.as_str())),
            ("void f(char a)", Some("\\ingroup g")),
        ]
    );
    assert_eq!(f.overloads[1].docs_nodes.len(), 1);
    assert!(!f.overloads[1].docs_map.is_empty());
    let lines: Vec<_> = (f.overloads.iter())
        .map(|o| o.location.as_ref().unwrap().line.unwrap())
        .collect();
    assert_eq!(lines, [1, 3, 5]);
}

#[test]
fn parameters_have_their_types() {
    let dir = Headers::new(
        "parameter-types",
        &[(
            "p.hpp",
            "struct V {};\nvoid f(const V & /* the */ v = V{}, unsigned long, int a[3], void (*done)(int, V v), ...);\n\
             template <class T> void g(T &&t, Missing m);\n",
        )],
    );
    let found = dir.extract(json!({"paths": ["p.hpp"]}));
    let types = |path| -> Vec<&str> {
        let signature = find(&found.items, path).signature.as_ref().unwrap();
        (signature.params.iter().map(|p| p.ty.as_deref().unwrap())).collect()
    };
    assert_eq!(
        types("f"),
        [
            "const V &",
            "unsigned long",
            "int [ 3 ]",
            "void ( * ) ( int , V v )",
            "..."
        ]
    );
    assert_eq!(types("g"), ["T &&", "Missing"]);
}

/// Parameters of function types in the type a function returns are not its
/// own.
#[test]
fn parameters_are_the_functions_own() {
    let dir = Headers::new(
        "own-parameters",
        &[(
            "p.hpp",
            "template <class T> struct Fn {};\nFn<void(int x)> a(char c);\nvoid (*b(int s, void (*fn)(int)))(int);\n\
             auto c(int n) -> Fn<void(long q)>;\ntemplate <class T> Fn<void(int x)> d(T t);\ntemplate <class T> auto e(T t) -> Fn<void(long q)>;\n",
        )],
    );
    let found = dir.extract(json!({"paths": ["p.hpp"]}));
    for (path, expected) in [
        ("a", &["char"][..]),
        ("b", &["int", "void ( * ) ( int )"]),
        ("c", &["int"]),
        ("d", &["T"]),
        ("e", &["T"]),
    ] {
        let signature = find(&found.items, path).signature.as_ref().unwrap();
        let types: Vec<&str> = (signature.params.iter())
            .map(|p| p.ty.as_deref().unwrap())
            .collect();
        assert_eq!(types, expected, "{path}");
    }
}

/// A macro before a type is not part of it, but one may be the type.
#[test]
fn macros_in_parameters() {
    let source = "#define SAL __attribute__((unused))\n#define UINT unsigned int\n#define IN\n#include \"q.hpp\"\n\
                  void f(SAL int a, SAL const char *b, UINT c, UINT const d, IN int e, OTHER int g, UINT);\n";
    let dir = Headers::new(
        "macro-parameters",
        &[
            ("p.hpp", source),
            ("q.hpp", "#define OTHER __attribute__((unused))\n"),
        ],
    );
    let found = dir.extract(json!({"paths": ["p.hpp"]}));
    let signature = find(&found.items, "f").signature.as_ref().unwrap();
    let types: Vec<&str> = (signature.params.iter())
        .map(|p| p.ty.as_deref().unwrap())
        .collect();
    assert_eq!(
        types,
        [
            "int",
            "const char *",
            "UINT",
            "UINT const",
            "int",
            "int",
            "UINT"
        ]
    );
}

/// What is in a group with its class is not in it on its own.
#[test]
fn overloaded_members_of_a_group() {
    let dir = Headers::new(
        "group-overloads",
        &[(
            "g.hpp",
            "/** \\defgroup g G\n * @{ */\nstruct S {\nvoid f(int);\nvoid f(char);\nvoid h();\n};\nvoid k(int);\nvoid k(char);\n/** @} */\n",
        )],
    );
    let found = dir.extract(json!({"paths": ["g.hpp"]}));
    let groups = |path| -> Vec<&String> {
        let item = find(&found.items, path);
        item.declarations().flat_map(|i| &i.groups).collect()
    };
    assert_eq!(groups("S"), ["g"]);
    assert!(groups("S::f").is_empty() && groups("S::h").is_empty());
    assert_eq!(groups("k"), ["g", "g"]);
}

/// Pages: each comment below its signature, and copies of one of them.
#[tokio::test]
async fn overloads_are_shown_and_copied_apart() {
    let source = "struct Vec {};\n/** By steps. */\nvoid move(int steps);\n/** To a place. */\nvoid move(const Vec &to, bool fast = false);\n\
                  /** \\copydoc move(const Vec &, bool) */\nvoid a();\n/** \\copydoc #move(const Vec &to, bool) */\nvoid b();\n/** \\copydoc move */\nvoid c();\n";
    let dir = Headers::new("overload-pages", &[("m.hpp", source)]);
    let page = "```{cpp:auto-function} move\n```\n\n```{cpp:auto-function} a\n```\n\n```{cpp:auto-function} b\n```\n\n```{cpp:auto-function} c\n```\n";
    let out = build(&dir.0, json!({"paths": ["m.hpp"]}), &[("a.md", page)]).await;
    let (document, diagnostics) = &out.documents[0];
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let shown: Vec<String> = document
        .descendants()
        .filter_map(|n| match n {
            Node::CodeBlock(c) => Some(c.value.clone()),
            Node::Paragraph(p) => Some(plain_text(&p.children)),
            _ => None,
        })
        .collect();
    assert_eq!(
        shown,
        [
            "void move(int steps)",
            "By steps.",
            "void move(const Vec &to, bool fast = false)",
            "To a place.",
            "void a()",
            "To a place.",
            "void b()",
            "To a place.",
            "void c()",
            "By steps.",
        ]
    );
}

#[test]
fn entries_accept_the_syntax_keys() {
    let dir = Headers::new("syntax-keys", &[("inc/a.h", &declaring("a"))]);
    let found = dir.extract(json!({"paths": [
        {"path": "inc", "doc_format": "rst", "doc_style": "google"},
        "inc/a.h"
    ]}));
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
    assert_eq!(found.files, ["inc/a.h"]);
}

#[test]
fn nested_entry_language_still_applies() {
    let dir = Headers::new(
        "nested-language",
        &[
            ("inc/a.h", &declaring("a")),
            ("inc/sub/b.h", &declaring("b")),
            ("inc/sub/c.inl", &declaring("c")),
        ],
    );
    let found = dir.extract(json!({"paths": [
        "inc",
        {"path": "inc/sub", "language": "cpp", "doc_style": "plain"},
        {"path": "inc/sub/c.inl", "language": "cpp"},
    ]}));
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
    assert_eq!(domain_of(&found, "a.h"), "c");
    assert_eq!(domain_of(&found, "b.h"), "cpp");
    // What the outer walk skips, a nested entry documents, as part of the
    // outer one.
    assert_eq!(domain_of(&found, "c.inl"), "cpp");
    let names: Vec<&str> = found.items.iter().map(|h| h.path[0].as_str()).collect();
    assert_eq!(names, ["a.h", "sub/b.h", "sub/c.inl"]);
}

#[test]
fn header_named_from_outermost_entry() {
    let dir = Headers::new("outermost", &[("inc/sub/x.h", &declaring("x"))]);
    // The nested entry comes first and has a module of its own.
    let found = dir.extract(json!({"paths": [
        {"path": "inc/sub", "module": "deep"},
        {"path": "inc", "module": "lib"},
    ]}));
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
    assert_eq!(found.items.len(), 1);
    assert_eq!(found.items[0].path, ["lib/sub/x.h"]);
    assert_eq!(Lang::C.signature(&found.items[0]), "#include \"sub/x.h\"");
    assert_eq!(found.files, ["inc/sub/x.h"]);
}

#[test]
fn nested_directory_adds_no_include_directory() {
    let dir = Headers::new(
        "no-include",
        &[
            ("inc/a.h", "#include \"x.h\"\n/** A. */\nint a(void);\n"),
            ("inc/sub/x.h", &declaring("x")),
        ],
    );
    // `x.h` is found only through `inc/sub`, which is no include
    // directory of its own: the outer entry's is.
    let found = dir.extract(json!({"paths": ["inc", {"path": "inc/sub", "language": "c"}]}));
    assert!(
        found.diagnostics.iter().any(|d| d.message.contains("x.h")),
        "{:?}",
        found.diagnostics
    );
    // Listed alone it is one.
    let found = dir.extract(json!({"paths": ["inc/a.h", {"path": "inc/sub"}]}));
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
}

#[tokio::test]
async fn doxygen_constructs_reach_a_written_page() {
    let dir = Headers::new(
        "page-nodes",
        &[(
            "n.h",
            "/** Adds. */\nint add(int a);\n/**\n * Calls \\ref add, in \\b bold.\n * \\code\n * int x = add(1);\n * \\endcode\n * Done.\n *\n * \\param[out] a See \\p #add.\n *\n * \\verbatim\n * raw\n * \\endverbatim\n */\nint twice(int a);\n",
        )],
    );
    let page = "```{c:auto-function} add\n```\n\n```{c:auto-function} twice\n```\n";
    let out = build(&dir.0, json!({"paths": ["n.h"]}), &[("guide.md", page)]).await;
    let (guide, diagnostics) = &out.documents[0];
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    assert!(
        guide
            .descendants()
            .any(|n| matches!(n, Node::Strong(s) if plain_text(&s.children) == "bold"))
    );
    assert!(guide.descendants().any(
        |n| matches!(n, Node::CodeBlock(c) if c.value == "int x = add(1);\n" && c.language.as_deref() == Some("c"))
    ));
    assert!(guide.descendants().any(
        |n| matches!(n, Node::CodeBlock(c) if c.value == "raw\n" && c.language.as_deref() == Some("text"))
    ));
    assert!(links(&guide.children).contains(&"add -> #c.add".to_owned()));
    let text = plain_text(&guide.children);
    assert!(text.contains("Done."), "{text}");
    assert!(
        text.contains("a (out)") && text.contains("See #add."),
        "{text}"
    );
    assert!(!text.contains('\u{E000}'), "{text}");
}

#[tokio::test]
async fn group_tag_is_read_and_removed() {
    let dir = Headers::new(
        "group-tag",
        &[
            (
                "g.hpp",
                "/**\n * @file\n * The header.\n * \\ingroup io\n */\n#pragma once\nnamespace g {\n/**\n * Scales it.\n * \\ingroup helpers io\n * \\param x The x.\n */\nint scale(int x);\n/** Another. */\nint other();\n}\n",
            ),
            (
                "g.h",
                "/** Adds. @group helpers */\nint add(void);\n/** @group helpers */\nint sub(void);\n",
            ),
        ],
    );
    let page = "```{cpp:auto-group} helpers\n```\n\n```{c:auto-group} helpers\n```\n\n```{cpp:auto-group} rest\n```\n";
    let out = build(
        &dir.0,
        json!({"paths": ["g.hpp", "g.h"], "groups": {"rest": ["g::oth*"]}}),
        &[("guide.md", page)],
    )
    .await;
    let (guide, diagnostics) = &out.documents[0];
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let blocks: Vec<&str> = guide
        .descendants()
        .filter_map(|n| match n {
            Node::CodeBlock(c) => Some(c.value.as_str()),
            _ => None,
        })
        .collect();
    // `add`'s tag is not alone on its line: text.
    assert_eq!(blocks, ["int scale(int x)", "int sub(void)", "int other()"]);
    let text = plain_text(&guide.children);
    assert!(
        text.contains("Scales it.") && text.contains("The x."),
        "{text}"
    );
    assert!(
        !text.contains("group") && !text.contains("helpers"),
        "{text}"
    );
    // Pages place no headers.
    let warnings: Vec<&str> = out
        .project_diagnostics
        .iter()
        .map(|d| d.message.as_str())
        .collect();
    assert_eq!(
        warnings,
        ["`g.hpp`: a header is not placed by a group (`io`)"]
    );
}

/// A declaration may start with a macro (`API int f(void)`), as those of
/// many libraries do; one that is all macro is not the header's text.
#[test]
fn declarations_that_start_with_a_macro() {
    // clang has `__declspec` for Windows alone.
    for (target, export) in [
        ("x86_64-pc-windows-msvc", "__declspec(dllexport)"),
        (
            "x86_64-unknown-linux-gnu",
            "__attribute__((visibility(\"default\")))",
        ),
    ] {
        let source = format!(
            "#define API {export}\n#define EXTERN extern\n#define OF(t) t\n#define MAKE(n) int n(void);\n\
             /// One.\nAPI int one(int a);\n/// Two.\nEXTERN int two;\n/// Three.\nOF(int) three(void);\nMAKE(four)\n\
             /// Five.\nEXTERN OF(int) five(void);\nstruct S {{ /** Six. */ OF(int) six; }};\n"
        );
        let dir = Headers::new("macro-first", &[("a.h", &source)]);
        let found = dir.extract(json!({"paths": ["."], "args": [format!("--target={target}")]}));
        assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
        for (path, docs, signature) in [
            ("one", "One.", "API int one(int a)"),
            ("two", "Two.", "EXTERN int two"),
            ("three", "Three.", "OF(int) three(void)"),
            ("five", "Five.", "EXTERN OF(int) five(void)"),
            ("S::six", "Six.", "OF(int) six"),
        ] {
            let item = find(&found.items, path);
            assert_eq!(item.docs.as_deref(), Some(docs), "{target}");
            assert_eq!(sig(Lang::C, &found.items, path), signature, "{target}");
        }
        assert!(!found.items[0].walk().iter().any(|i| i.name() == "four"));
    }
}

/// What a new header would change.
#[test]
fn looks_for_new_files() {
    let headers = Headers::new(
        "looks",
        &[("inc/a.h", "int a(void);\n"), ("inc/sub/b.txt", "")],
    );
    let settings = super::extract::Settings::read(&json!({"paths": ["inc", "later"]})).unwrap();
    let found = super::extract::extract(&settings, &headers.0, &Run::detached()).unwrap();
    assert_eq!(found.files, ["inc/a.h"]);
    let mut looked_for = found.looked_for;
    looked_for.sort();
    assert_eq!(looked_for, ["inc", "inc/sub", "later"]);
}

/// Headers of the project that are included count, wherever they are, and
/// those that are not there, or that would be found first: a macro or type
/// of theirs may be in a signature. Those of the system do not.
#[test]
fn looks_for_included_headers() {
    let headers = Headers::new(
        "included",
        &[
            (
                "inc/a.h",
                "#include <stddef.h>\n#include <conf.h>\n#include <sys.h>\n#include \"gone.h\"\nint a(void);\n",
            ),
            ("conf/conf.h", "#include \"../more.h\"\n#define X 1\n"),
            ("more.h", "#define Y 1\n"),
            (
                "own/sys.h",
                "#pragma GCC system_header\n#include \"deep.h\"\n",
            ),
            ("own/deep.h", "#define Z 1\n"),
        ],
    );
    let dir = |name: &str| headers.0.join(name).display().to_string();
    let args = [format!("-I{}", dir("conf")), "-isystem".into(), dir("own")];
    let settings = json!({"paths": ["inc"], "args": args});
    let settings = super::extract::Settings::read(&settings).unwrap();
    let found = super::extract::extract(&settings, &headers.0, &Run::detached()).unwrap();
    assert_eq!(found.files, ["inc/a.h"]);
    let mut looked_for = found.looked_for;
    looked_for.sort();
    assert_eq!(
        looked_for,
        [
            "conf/conf.h",
            "conf/gone.h",
            // In place of the one in `own`.
            "conf/sys.h",
            "inc",
            // In place of the one in `conf`.
            "inc/conf.h",
            "inc/gone.h",
            "inc/sys.h",
            "more.h",
            "own/deep.h",
            "own/gone.h",
            "own/sys.h",
        ]
    );
}

/// A page for the header, whose own function is in no namespace, and for
/// the namespace; C has a directory of its own.
#[tokio::test]
async fn generates_pages() {
    let headers = Headers::new(
        "pages",
        &[
            (
                "inc/geo/a.hpp",
                "/// Free.\nvoid f();\n/// Placed.\nvoid* operator new(decltype(sizeof 0), int);\nnamespace geo {\n/// A point.\nstruct Point {};\n}\n",
            ),
            ("inc/geo/v.h", "/// Adds.\nint add(int a);\n"),
        ],
    );
    let settings = json!({"paths": ["inc"], "pages": {"root": "api", "split": "class"}});
    let out = build(&headers.0, settings, &[]).await;
    assert!(
        out.project_diagnostics.is_empty(),
        "{:?}",
        out.project_diagnostics
    );
    let mut sources: Vec<&str> = Vec::new();
    for (doc, diagnostics) in &out.documents {
        assert!(diagnostics.is_empty(), "{}: {diagnostics:?}", doc.source);
        sources.push(&doc.source);
    }
    assert_eq!(
        sources,
        [
            "api/index.md",
            "api/c/index.md",
            "api/c/geo/v.h/index.md",
            "api/cpp/index.md",
            "api/cpp/geo/a.hpp/index.md",
            "api/cpp/geo/index.md",
            "api/cpp/geo/Point.md",
        ]
    );
}

/// `\\image` finds its file from `image_root`, and copies it.
#[tokio::test]
async fn images_of_comments() {
    let headers = Headers::new(
        "images",
        &[
            (
                "a.h",
                "/** Runs.\n *\n * \\image html flow.png \"The flow\" width=40px\n \
                 * \\image latex flow.eps\n *\n * Ends \\image{inline} html flow.png.\n */\n\
                 void run(void);\n",
            ),
            ("art/flow.png", "png"),
        ],
    );
    let run = build(
        &headers.0,
        json!({"paths": ["a.h"], "image_root": "art"}),
        &[("a.md", "```{c:auto-function} run\n```\n")],
    )
    .await;
    let text = format!("{:?}", run.documents[0].0.children);
    assert!(text.contains("Figure"), "{text}");
    assert!(text.contains("The flow"), "{text}");
    assert_eq!(text.matches("_images/c/flow.").count(), 2, "{text}");
    assert!(!text.contains("flow.eps"), "{text}");
    assert_eq!(run.entries("files").len(), 1);
    assert_eq!(run.entries("static-files").len(), 1);
}
