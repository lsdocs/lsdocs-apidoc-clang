#![allow(clippy::unwrap_used, clippy::panic)]

//! These load libclang (10 or later), which must be installed.

use std::path::{Path, PathBuf};

use lsdocs_apidoc::{Item, ItemKind, Visibility};
use lsdocs_apidoc_plugin::{Extracted, Family, Language, family_problems, family_syntax};
use lsdocs_plugin_sdk::doctree::{Document, Node, plain_text};
use lsdocs_plugin_sdk::protocol::{InitializeParams, ProjectInfo, Syntax};
use lsdocs_plugin_sdk::testing::{TestRun, context_with_parsers, run};
use serde_json::{Value, json};

use super::{Clang, Lang, declared_name, plugin};

/// The sample library the docs site documents.
fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/clang-sample")
}

fn extract(options: Value) -> Extracted {
    Clang.extract(&options, &root()).unwrap()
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
        Clang.extract(&options, &self.0).unwrap()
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
    // Doxygen's markup, as Markdown; its sections stay for the parser.
    assert_eq!(
        find(items, "vec_new").docs.as_deref(),
        Some(
            "Makes a vector.\n\n\\param len How many numbers; at most {c:obj}`VEC_MAX`.\n\\return A vector of `len` zeros, or `NULL` when out of memory.\n\\sa vec_free"
        )
    );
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
        .map(|m| (cpp.signature(m), m.kind.clone(), m.visibility))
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
    assert!(Clang.extract(&json!({}), &dir.0).is_err());
    assert!(
        Clang
            .extract(
                &json!({"paths": ["bad.h"], "extensions": {"h": "fortran"}}),
                &dir.0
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
    let page = "```{cpp:current-namespace} geo\n```\n\nSee {cpp:class}`Circle`, {cpp:func}`~Shape::paint` and {cpp:enumerator}`Color::Blue`.\n\n```{cpp:auto-struct} Point\n```\n";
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
    for (doc, diagnostics) in &out.documents {
        assert!(diagnostics.is_empty(), "{}: {diagnostics:?}", doc.source);
    }
    // The C++ pages (whether the empty `c` domain has an index page is
    // the framework's to say); `detail` is private: no page.
    let cpp: Vec<&str> = sources(&out)
        .into_iter()
        .filter(|s| !s.starts_with("api/c/"))
        .collect();
    assert_eq!(
        cpp,
        [
            "guide.md",
            "api/cpp/index.md",
            "api/cpp/shapes.hpp.md",
            "api/cpp/geo.md"
        ]
    );
    let (guide, _) = &out.documents[0];
    assert_eq!(
        links(&guide.children),
        [
            "Circle -> api/cpp/geo.md#cpp.geo.Circle",
            "paint() -> api/cpp/geo.md#cpp.geo.Shape.paint",
            "Color::Blue -> api/cpp/geo.md#cpp.geo.Color.Blue"
        ]
    );
    assert!(guide.descendants().any(
        |n| matches!(n, Node::CodeBlock(c) if c.value == "struct Point" && c.language.as_deref() == Some("cpp"))
    ));
    let (geo, _) = out
        .documents
        .iter()
        .find(|(d, _)| d.source == "api/cpp/geo.md")
        .unwrap();
    let all = links(&geo.children);
    assert!(
        all.contains(&"Circle -> #cpp.geo.Circle".to_owned()),
        "{all:?}"
    );
    let text = plain_text(&geo.children);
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
        geo.descendants()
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
fn declares_the_c_and_cpp_vocabularies() {
    assert!(
        family_problems(&Clang).is_empty(),
        "{:?}",
        family_problems(&Clang)
    );
    assert_eq!(Clang.name(), "clang");
    let domains: Vec<&str> = Clang.languages().iter().map(|l| l.domain()).collect();
    assert_eq!(domains, ["c", "cpp"]);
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
    let expected_directives: Vec<String> = [
        ("c", &c_constructs[..], &[][..]),
        ("cpp", &c_constructs[..], &cpp_constructs[..]),
    ]
    .iter()
    .flat_map(|(domain, common, more)| {
        let mut names = vec![format!("{domain}:header")];
        for construct in common.iter().chain(more.iter()) {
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
    let mut expected_roles: Vec<String> = c_roles
        .iter()
        .map(|r| format!("c:{r}"))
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
    assert_eq!(cpp.fallback, ["c"]);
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
    let out = build(&dir.0, json!({"generate": false}), &[("guide.rst", page)]).await;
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
    let out = build(&dir.0, json!({"paths": ["mylib"]}), &[]).await;
    let all = targets(&out);
    for expected in [
        "c header foo.h -> api/c/foo.h.md#c.foo.h",
        "c function add -> api/c/foo.h.md#c.add",
        "cpp header bar.hpp -> api/cpp/bar.hpp.md#cpp.bar.hpp",
        "cpp namespace ns -> api/cpp/ns.md#cpp.ns",
        "cpp function ns::f -> api/cpp/ns.md#cpp.ns.f",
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
async fn cpp_ref_reaches_c_function() {
    let dir = Headers::new(
        "cpp-ref",
        &[
            ("math.h", "/** Adds. */\nint add(int a, int b);\n"),
            ("use.hpp", "/** Uses \\ref add. */\nvoid twice();\n"),
        ],
    );
    let out = build(&dir.0, json!({"paths": ["math.h", "use.hpp"]}), &[]).await;
    let (page, diagnostics) = out
        .documents
        .iter()
        .find(|(d, _)| d.source == "api/cpp/use.hpp.md")
        .unwrap();
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    assert!(
        links(&page.children).contains(&"add -> ../c/math.h.md#c.add".to_owned()),
        "{:?}",
        links(&page.children)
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
    let out = build(&dir.0, json!({"paths": ["lib.hpp"]}), &[]).await;
    let all = targets(&out);
    for expected in [
        "cpp function add -> api/cpp/lib.hpp.md#cpp.add",
        "c function add -> api/cpp/lib.hpp.md#cpp.add",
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
    let out = build(&dir.0, json!({"paths": ["e.hpp"]}), &[]).await;
    let all = targets(&out);
    for expected in [
        "cpp enum-class A -> api/cpp/e.hpp.md#cpp.A",
        "cpp enum-struct B -> api/cpp/e.hpp.md#cpp.B",
        "cpp enum C -> api/cpp/e.hpp.md#cpp.C",
    ] {
        assert!(all.contains(&expected.to_owned()), "{expected}: {all:?}");
    }
}

#[test]
fn docs_lines_point_at_docs_text() {
    for path in ["include/geo/vec.h", "include/geo/shapes.hpp"] {
        let found = extract(json!({"paths": [path]}));
        let source = std::fs::read_to_string(root().join(path)).unwrap();
        let mut mapped = 0;
        for item in found.items.iter().flat_map(Item::walk) {
            let Some(docs) = &item.docs else { continue };
            if item.docs_lines.is_empty() {
                continue;
            }
            mapped += 1;
            assert_eq!(item.docs_lines.len(), docs.lines().count());
            for (line, &at) in docs.lines().zip(&item.docs_lines) {
                let at = at as usize;
                assert_eq!(
                    &source[at..at + line.len()],
                    line,
                    "{}",
                    item.qualified(".")
                );
            }
        }
        assert!(mapped > 0, "{path}");
    }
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
    let out = build(&dir.0, json!({"paths": ["geo.hpp", "point.h"]}), &[]).await;
    let all = targets(&out);
    for expected in [
        "cpp header geo.hpp -> api/cpp/geo.hpp.md#cpp.geo.hpp",
        "cpp namespace geo -> api/cpp/geo.md#cpp.geo",
        "c header point.h -> api/c/point.h.md#c.point.h",
        "c struct point -> api/c/point.h.md#c.point",
    ] {
        assert!(all.contains(&expected.to_owned()), "{expected}: {all:?}");
    }
    let mut anchors: Vec<&str> = all.iter().map(|t| t.rsplit('#').next().unwrap()).collect();
    anchors.sort_unstable();
    let count = anchors.len();
    anchors.dedup();
    assert_eq!(anchors.len(), count, "{all:?}");
    let mut paths = sources(&out);
    paths.sort_unstable();
    let count = paths.len();
    paths.dedup();
    assert_eq!(paths.len(), count, "{:?}", sources(&out));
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
    for expected in [
        "A1 -> api/c/k.h.md#c.A1",
        "P::norm() -> api/cpp/k.hpp.md#cpp.P.norm",
    ] {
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
    let out = build(&dir.0, json!({"generate": false}), &[]).await;
    let entries: Vec<Value> = out
        .entries("link-roles")
        .into_iter()
        .map(|e| e.value)
        .collect();
    for entry in [
        json!({"domain": "cpp", "role": "func", "kinds": ["function"], "domains": ["cpp", "c"]}),
        json!({"domain": "c", "role": "func", "kinds": ["function"], "domains": ["c"]}),
    ] {
        assert!(entries.contains(&entry), "no {entry} in {entries:#?}");
    }
}
