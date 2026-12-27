//! Specializations, variable templates and functions with `auto` parameters.

use super::*;

const HEADER: &str = "\
namespace geo {
/** Main. */
template <class T> struct Vec {
  /** Of any. */
  T at(int i);
};
/** Of bits. */
template <> struct Vec< bool > {
  /** One bit. */
  bool at(int i);
  Vec();
};
/// Of pointers.
template <class T> struct Vec<T*> {};
template <> struct Vec<int> {};
struct Circle {};
}
namespace std { template <class T> struct hash; }
/** Hashes circles. */
template <> struct std::hash<geo::Circle> {
  /** Does it. */
  int operator()(const geo::Circle &c) const;
};
/** Made here. */
template struct geo::Vec<char>;
/** Of nested. */
template <> struct geo::Vec<geo::Vec<geo::Vec<long>>> {};
";

fn docs(item: &Item) -> &str {
    item.docs.as_deref().unwrap_or("none").trim()
}

/// The items whose names have arguments, constructors aside.
fn specialized(found: &Extracted) -> Vec<String> {
    found
        .items
        .iter()
        .flat_map(Item::walk)
        .filter(|i| i.name().contains('<') && !i.kind.is_callable())
        .map(|i| i.qualified("::"))
        .collect()
}

/// A documented specialization is an item of its own; one without a comment
/// is not, nor is an instantiation.
#[test]
fn specializations() {
    let dir = Headers::new("specializations", &[("v.hpp", HEADER)]);
    let found = dir.extract(json!({"paths": ["v.hpp"]}));
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
    assert_eq!(
        specialized(&found),
        [
            "geo::Vec<bool>",
            "geo::Vec<T *>",
            "geo::Vec<geo::Vec<geo::Vec<long>>>",
            "std::hash<geo::Circle>",
        ]
    );
    let bits = find(&found.items, "geo::Vec<bool>");
    assert_eq!(bits.kind, ItemKind::Struct);
    assert_eq!(docs(bits), "Of bits.");
    assert_eq!(
        sig(Lang::Cpp, &found.items, "geo::Vec<bool>"),
        "template <>\nstruct Vec< bool >"
    );
    assert_eq!(docs(find(&found.items, "geo::Vec<bool>::at")), "One bit.");
    assert_eq!(docs(find(&found.items, "geo::Vec::at")), "Of any.");
    // One of another library's template is in its namespace.
    let std = find(&found.items, "std");
    assert_eq!(std.kind, ItemKind::Namespace);
    assert_eq!(std.members.len(), 1);
    assert_eq!(
        docs(find(&found.items, "std::hash<geo::Circle>::operator()")),
        "Does it."
    );
}

/// The specialization of a template in a class, and one in a namespace
/// whose name hides it.
#[test]
fn specializations_in_other_scopes() {
    let dir = Headers::new(
        "specialization-scopes",
        &[(
            "v.hpp",
            "struct Out { template <class T> struct In {}; };\n/** Nested. */\ntemplate <> struct Out::In<int> {};\n\
             namespace detail { template <class T> struct X; }\n/** Hidden. */\ntemplate <> struct detail::X<int> {};\n",
        )],
    );
    let found = dir.extract(json!({"paths": ["v.hpp"]}));
    assert_eq!(docs(find(&found.items, "Out::In<int>")), "Nested.");
    let detail = find(&found.items, "detail");
    assert_eq!(detail.visibility, Visibility::Private);
}

/// A comment may name a specialization or a member of one.
#[test]
fn comments_name_specializations() {
    let dir = Headers::new(
        "named-specializations",
        &[(
            "v.hpp",
            "/** \\struct Vec<T>\n * Main. */\n/** \\struct Vec< bool >\n * Of bits. */\n\
             /** \\fn void Vec<bool>::push(bool)\n * Pushes a bit. */\n\
             /** \\fn void Vec<T>::push(T)\n * Pushes any. */\n\
             /** \\struct Vec<short>\n * Nowhere. */\n\
             /** \\struct Set <set.h>\n * A set. */\n\
             template <class T> struct Vec {\n  void push(T x);\n};\n\
             template <> struct Vec<bool> {\n  void push(bool x);\n};\n\
             struct Set {};\n",
        )],
    );
    let found = dir.extract(json!({"paths": ["v.hpp"]}));
    assert_eq!(docs(find(&found.items, "Vec")), "Main.");
    assert_eq!(docs(find(&found.items, "Vec<bool>")), "Of bits.");
    assert_eq!(docs(find(&found.items, "Vec<bool>::push")), "Pushes a bit.");
    assert_eq!(docs(find(&found.items, "Vec::push")), "Pushes any.");
    assert_eq!(docs(find(&found.items, "Set")), "A set.");
    let messages: Vec<&str> = found
        .diagnostics
        .iter()
        .map(|d| d.message.as_str())
        .collect();
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(messages[0].contains("no `Vec<short>` here"), "{messages:?}");
}

#[test]
fn variable_templates() {
    let dir = Headers::new(
        "variable-templates",
        &[(
            "v.hpp",
            "/** Pi. */\ntemplate <class T> constexpr T pi = T(3.14);\n/** Whole pi. */\ntemplate <> constexpr int pi<int> = 3;\n\
             template <> constexpr long pi<long> = 3;\n\
             struct S {\n  /** Size. */\n  template <class T> static const int size = sizeof(T);\n};\n",
        )],
    );
    let found = dir.extract(json!({"paths": ["v.hpp"]}));
    let pi = find(&found.items, "pi");
    assert_eq!(docs(pi), "Pi.");
    assert_eq!(pi.construct.as_deref(), Some("variable"));
    assert_eq!(
        sig(Lang::Cpp, &found.items, "pi"),
        "template <class T>\nconstexpr T pi = T(3.14)"
    );
    assert_eq!(docs(find(&found.items, "pi<int>")), "Whole pi.");
    assert_eq!(specialized(&found), ["pi<int>"]);
    assert_eq!(docs(find(&found.items, "S::size")), "Size.");
}

/// libclang says neither where a function with an `auto` parameter starts
/// nor what its comment is.
#[test]
fn functions_with_auto_parameters() {
    let text = "#define TWO 2\nvoid plain(auto x);\n/** Draws.\n * \\param x  What. */\nvoid draw(auto x, int n = TWO);\n\
         struct S {\npublic:\n  /// Shows it.\n  /// \\private\n  static auto show(const auto &x) -> int { return 1; }\n  [[nodiscard]] int see(auto x) const;\n};\n\
         int before; /** Same line. */ inline int late(auto... xs) noexcept;\n";
    let dir = Headers::new("auto-parameters", &[("v.hpp", text)]);
    let found = dir.extract(json!({"paths": ["v.hpp"], "args": ["-std=c++20"], "private": true}));
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
    let all = &found.items;
    assert_eq!(sig(Lang::Cpp, all, "plain"), "void plain(auto x)");
    assert_eq!(
        sig(Lang::Cpp, all, "draw"),
        "void draw(auto x, int n = TWO)"
    );
    let draw = find(all, "draw");
    assert!(docs(draw).starts_with("Draws."), "{:?}", draw.docs);
    for span in &draw.docs_map {
        let [from, to] = span.text.map(|n| n as usize);
        let [start, end] = span.source.map(|n| n as usize);
        assert_eq!(draw.docs.as_ref().unwrap()[from..to], text[start..end]);
    }
    assert!(!draw.docs_map.is_empty());
    assert_eq!(
        sig(Lang::Cpp, all, "S::show"),
        "static auto show(const auto &x) -> int"
    );
    assert_eq!(docs(find(all, "S::show")), "Shows it.");
    assert_eq!(find(all, "S::show").visibility, Visibility::Private);
    assert_eq!(
        sig(Lang::Cpp, all, "S::see"),
        "[[nodiscard]] int see(auto x) const"
    );
    assert_eq!(
        sig(Lang::Cpp, all, "late"),
        "inline int late(auto... xs) noexcept"
    );
    assert_eq!(docs(find(all, "late")), "Same line.");
}

/// Such a function's comment is what is just before it, as for others.
#[test]
fn comments_of_functions_with_auto_parameters() {
    let dir = Headers::new(
        "auto-comments",
        &[(
            "v.hpp",
            "/** Class. */\nstruct S { void none(auto x) {} };\n\
             /** Apart. */\n\nvoid apart(auto x);\n\
             int a; ///< Of a.\nvoid after(auto x);\nint b; /**< Of b. */ void beside(auto x);\n\
             /* Plain. */\nvoid plain(auto x);\n\
             struct T {\npublic slots:\n  /// Slot.\n  /// \\fn slot\n  void slot(auto x);\n};\n\
             /** One. */\n/** Two. */\nvoid two(auto x);\n/** One. */\n/** Two. */\nvoid ordinary(int x);\n",
        )],
    );
    let found = dir.extract(json!({"paths": ["v.hpp"], "args": ["-std=c++20", "-Dslots="]}));
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
    let all = &found.items;
    for (name, expected) in [
        ("S::none", "none"),
        ("apart", "Apart."),
        ("after", "none"),
        ("beside", "none"),
        ("plain", "none"),
        ("T::slot", "Slot."),
        ("two", docs(find(all, "ordinary"))),
    ] {
        assert_eq!(docs(find(all, name)), expected, "{name}");
    }
    assert_eq!(sig(Lang::Cpp, all, "T::slot"), "void slot(auto x)");
}

/// Directives place specializations and roles link to them, however they are
/// spaced; the template lists them.
#[tokio::test]
async fn specializations_on_pages() {
    let dir = Headers::new("specializations-on-pages", &[("v.hpp", HEADER)]);
    let md = "# A\n\n```{cpp:auto-struct} geo::Vec\n```\n\n```{cpp:auto-struct} geo::Vec<bool>\n```\n\n```{cpp:auto-struct} geo::Vec<T*>\n```\n\n\
              See {cpp:struct}`geo::Vec< bool >`, {cpp:func}`Vec<bool>::at`, {cpp:struct}`pointers <Vec<T *>>` and {cpp:struct}`~std::hash<geo::Circle>`.\n";
    let rst = "B\n=\n\n.. cpp:auto-struct:: std::hash<geo::Circle>\n\n.. cpp:struct:: template <> Mine<T *>\n\n   By hand.\n\n:cpp:struct:`Mine<T*>`\n";
    let out = build(
        &dir.0,
        json!({"paths": ["v.hpp"]}),
        &[("a.md", md), ("b.rst", rst)],
    )
    .await;
    for (_, diagnostics) in &out.documents {
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
    }
    let all = links(&out.documents[0].0.children);
    assert_eq!(
        all,
        [
            "Vec<bool> -> #cpp.geo.Vec<bool>",
            "Vec<T *> -> #cpp.geo.Vec<T-*>",
            "geo::Vec< bool > -> #cpp.geo.Vec<bool>",
            "Vec<bool>::at() -> #cpp.geo.Vec<bool>.at",
            "pointers -> #cpp.geo.Vec<T-*>",
            "hash<geo::Circle> -> b.rst#cpp.std.hash<geo::Circle>",
        ]
    );
    let text = plain_text(&out.documents[0].0.children);
    assert!(text.contains("Specializations"), "{text}");
    let all = links(&out.documents[1].0.children);
    assert_eq!(all, ["Mine<T*> -> #cpp.Mine<T-*>"]);
}

/// The generated pages of specializations have names of files.
#[tokio::test]
async fn specializations_have_pages() {
    let dir = Headers::new("specializations-pages", &[("v.hpp", HEADER)]);
    let settings = json!({"paths": ["v.hpp"], "pages": {"root": "api", "split": "class"}});
    let out = build(&dir.0, settings, &[("a.md", "# A\n")]).await;
    for (doc, diagnostics) in &out.documents {
        assert!(diagnostics.is_empty(), "{}: {diagnostics:?}", doc.source);
    }
    let pages: Vec<&str> = out
        .documents
        .iter()
        .map(|(d, _)| d.source.as_str())
        .collect();
    for page in ["api/cpp/geo/Vec.md", "api/cpp/geo/Vec-bool-.md"] {
        assert!(pages.contains(&page), "{page}: {pages:?}");
    }
}

/// The members of a specialization defined outside it, and a specialized
/// member of a template, whose comment names it.
#[test]
fn members_outside_specializations() {
    let dir = Headers::new(
        "outside-specializations",
        &[(
            "v.hpp",
            "/** Main. */\ntemplate <class T> struct Vec {\n  /** Any. */\n  int at(int i);\n  /** Base. */\n  virtual int size();\n};\n\
             /** Bits. */\ntemplate <> struct Vec<bool> {\n  int at(int i);\n  int size();\n};\n\
             /** One bit. */\ninline int Vec<bool>::at(int i) { return i; }\n\
             /** Of ints. */\ntemplate <> inline int Vec<int>::at(int i) { return i; }\n\
             struct D : Vec<long> {\n  int size() override;\n};\n",
        )],
    );
    let found = dir.extract(json!({"paths": ["v.hpp"]}));
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
    assert_eq!(specialized(&found), ["Vec<bool>"]);
    assert_eq!(docs(find(&found.items, "Vec::at")), "Any.");
    assert_eq!(docs(find(&found.items, "D::size")), "Base.");
    assert_eq!(docs(find(&found.items, "Vec<bool>::at")), "One bit.");
}

/// Two headers may each document a specialization.
#[test]
fn specializations_in_other_headers() {
    let dir = Headers::new(
        "specializations-apart",
        &[
            (
                "a.hpp",
                "#pragma once\nnamespace g {\n/** Main. */\ntemplate <class T> struct V {};\n}\n",
            ),
            (
                "b.hpp",
                "#include \"a.hpp\"\n/** B. */\ntemplate <> struct g::V<int> {};\nnamespace g { inline namespace v1 {\n/** Deep. */\ntemplate <class T> struct W {};\n} }\n",
            ),
            (
                "c.hpp",
                "#include \"b.hpp\"\n/** W of int. */\ntemplate <> struct g::W<int> {};\n",
            ),
        ],
    );
    let found = dir.extract(json!({"paths": ["."]}));
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
    let main = find(&found.items, "g::V");
    assert_eq!(main.sections.len(), 1, "{main:?}");
    assert_eq!(docs(find(&found.items, "g::V<int>")), "B.");
    assert_eq!(
        specialized(&found),
        ["g::V<int>", "g::v1::W<int>"],
        "{:?}",
        found.items
    );
}

/// Only a comment is taken for one: not the code beside it.
#[test]
fn code_is_no_comment_of_functions_with_auto_parameters() {
    let dir = Headers::new(
        "auto-code",
        &[(
            "v.hpp",
            "/** Of a. */ void a(int);\nvoid b(auto x);\n/** Of c. */ int c;\nvoid d(auto x);\n\
             /** Of e. */ void e(auto x), f(int);\n/** Of g. */ void g(auto x);\n/**/ void h(auto x);\n\
             /** Of src/** files. */\nvoid k(auto x);\n// See src/**.c\n/** Of l. */\nvoid l(auto x);\n\
             /** Of i. */\nvoid i(auto x /* p; q { */, int y /* r; */) // s;\n  ;\n\
             void j(int x /* p; q { */, int y /* r; */) // s;\n  ;\n",
        )],
    );
    let found = dir.extract(json!({"paths": ["v.hpp"], "args": ["-std=c++20"]}));
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
    let all = &found.items;
    for (name, expected) in [
        ("b", "none"),
        ("d", "none"),
        ("e", "Of e."),
        ("g", "Of g."),
        ("h", "none"),
        ("k", "Of src/** files."),
        ("l", "Of l."),
        ("i", "Of i."),
    ] {
        assert_eq!(docs(find(all, name)), expected, "{name}");
    }
    let ordinary = sig(Lang::Cpp, all, "j");
    assert_eq!(
        sig(Lang::Cpp, all, "i"),
        ordinary.replace("j(int", "i(auto")
    );
}

/// A specialization is as hidden as its template.
#[test]
fn specializations_of_private_templates() {
    let dir = Headers::new(
        "private-templates",
        &[(
            "v.hpp",
            "class Out {\n  template <class T> struct In {};\n  /** x */ template <class T> struct In<T *> {};\n\
             \x20 struct Deep { template <class T> struct Er {}; };\n\
             public:\n  template <class T> struct Pub {};\n};\n\
             /** y */\ntemplate <> struct Out::In<int> {};\n/** z */\ntemplate <> struct Out::Pub<int> {};\n\
             /** d */\ntemplate <> struct Out::Deep::Er<int> {};\n\
             /** Hidden.\n * \\private */\ntemplate <class T> struct Hid {};\n/** w */\ntemplate <> struct Hid<int> {};\n",
        )],
    );
    let found = dir.extract(json!({"paths": ["v.hpp"]}));
    for (name, visibility) in [
        ("Out::In", Visibility::Private),
        ("Out::In<T *>", Visibility::Private),
        ("Out::In<int>", Visibility::Private),
        ("Out::Deep::Er<int>", Visibility::Private),
        ("Out::Pub<int>", Visibility::Public),
        ("Hid", Visibility::Private),
        ("Hid<int>", Visibility::Private),
    ] {
        assert_eq!(find(&found.items, name).visibility, visibility, "{name}");
    }
    assert!(find(&found.items, "Out::In").sections.is_empty());
    assert_eq!(find(&found.items, "Out::Pub").sections.len(), 1);
}

/// A comment names the specialization of a class's template, which is
/// written outside the class.
#[test]
fn comments_name_specializations_in_classes() {
    let dir = Headers::new(
        "named-in-classes",
        &[(
            "v.hpp",
            "namespace g {\nstruct Out {\n  template <class T> struct Pub { void h(T); };\n};\n\
             template <> struct Out::Pub<short> { void h(short); };\n}\n\
             /** \\struct g::Out::Pub<short>\n * Short. */\n/** \\fn void g::Out::Pub<short>::h(short)\n * H. */\n\
             /** \\struct g::Out::Pub<T>\n * Any. */\n",
        )],
    );
    let found = dir.extract(json!({"paths": ["v.hpp"]}));
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
    assert_eq!(docs(find(&found.items, "g::Out::Pub<short>")), "Short.");
    assert_eq!(docs(find(&found.items, "g::Out::Pub<short>::h")), "H.");
    assert_eq!(docs(find(&found.items, "g::Out::Pub")), "Any.");
}

/// Arguments that hold operators and characters.
#[tokio::test]
async fn arguments_with_operators() {
    let dir = Headers::new(
        "argument-operators",
        &[(
            "v.hpp",
            "namespace n { using i64 = long long; }\ntemplate <class T, bool B> struct Tr;\n\
             /** Small. */\ntemplate <class T> struct Tr<T, sizeof(T) <= sizeof(n::i64)> {};\n\
             template <char C> struct Esc;\n/** Less. */\ntemplate <> struct Esc<'<'> {};\n\
             template <int N> struct Sh;\n/** Shift. */\ntemplate <> struct Sh<1 << 3> {};\n\
             template <bool B> struct Cmp {};\n/** Compares. */\ntemplate <> struct Cmp<1 < 3> {};\n\
             /** Main. */\ntemplate <bool B> int vt = 0;\ntemplate <> int vt<1 < 3> = 1;\n",
        )],
    );
    let roles = "\n{cpp:struct}`Sh<1 << 3>` {cpp:struct}`t <Tr<T, sizeof(T) <= sizeof(n::i64)>>`\n";
    let page = "```{cpp:auto-struct} Tr<T, sizeof(T) <= sizeof(n::i64)>\n```\n\n```{cpp:auto-struct} Esc<'<'>\n```\n\n```{cpp:auto-struct} Sh<1 << 3>\n```\n";
    let found = dir.extract(json!({"paths": ["v.hpp"]}));
    // Which bracket closes them is not plain here.
    assert_eq!(docs(find(&found.items, "Cmp<1 < 3>")), "Compares.");
    assert_eq!(docs(find(&found.items, "Cmp")), "none");
    let variables = found.items.iter().flat_map(Item::walk);
    let variables = variables.filter(|i| i.name().starts_with("vt"));
    assert_eq!(variables.count(), 1);
    let out = build(
        &dir.0,
        json!({"paths": ["v.hpp"]}),
        &[("a.md", &format!("{page}{roles}"))],
    )
    .await;
    assert_eq!(links(&out.documents[0].0.children).len(), 2);
    assert!(out.documents[0].1.is_empty(), "{:?}", out.documents[0].1);
}

/// libclang gives the arguments with them.
#[tokio::test]
async fn names_of_constructors() {
    let header = "\
/** Any. */
template <class T> struct S {
  /** Makes one. */
  S(int a);
  /** From another. */
  template <class U> S(U other, int a);
  /** Ends. */
  ~S();
  /** To a list. */
  operator S<int>() const;
};
/** Of pointers. */
template <class T> struct S<T *> {
  /** Makes a pointer. */
  S(int a);
  ~S();
};
/** Of flags. */
template <> struct S<bool> {
  /** Makes a flag. */
  S(int a);
};
struct Plain { /** \\copydoc S::S */ Plain(int a); };
/** \\fn S::~S()
 * Named. */
";
    let dir = Headers::new("constructors", &[("s.hpp", header)]);
    let found = dir.extract(json!({"paths": ["s.hpp"]}));
    let names: Vec<String> = found
        .items
        .iter()
        .flat_map(Item::walk)
        .filter(|i| i.kind.is_callable())
        .map(|i| i.qualified("::"))
        .collect();
    assert_eq!(
        names,
        [
            "S::S",
            "S::~S",
            "S::operator S",
            "S<T *>::S",
            "S<T *>::~S",
            "S<bool>::S",
            "Plain::Plain"
        ]
    );
    let page = "```{cpp:auto-struct} S\n```\n\n{cpp:func}`S::S` {cpp:func}`S::~S`\n";
    let run = build(&dir.0, json!({"paths": ["s.hpp"]}), &[("a.md", page)]).await;
    let nodes = &run.documents[0].0.children;
    let found = links(nodes);
    assert!(
        found.contains(&"S::S() -> #cpp.S.S".to_owned()),
        "{found:?}"
    );
    assert!(
        found.contains(&"S::~S() -> #cpp.S.~S".to_owned()),
        "{found:?}"
    );
}

/// Libraries that compilers without concepts read too write `requires` so.
#[test]
fn requires_from_macros() {
    let config = "#define LIB_REQ requires\n#define LIB_ALSO LIB_REQ\n";
    let header = "\
#include \"config.hpp\"
#define REQ requires
#define HAS_ADD requires(T t) { t + t; }
#define API
template <class T> concept C = true;
template <class T> REQ REQ(T x) { x + 1; } int a(T t);
template <class T> REQ C<T> && REQ(T x) { x + 1; } int b(T t) { return 1; }
template <class T> LIB_REQ LIB_REQ(T x) { x + 1; } struct D { int x; };
template <class T> LIB_ALSO LIB_ALSO(T x) { x + 1; } int e(T t);
template <class T> int f(T t) REQ REQ { t + 1; };
template <class T> REQ HAS_ADD int g(T t) { return 1; }
template <class T> REQ C<T> API int h(T t) { return 1; }
";
    let dir = Headers::new(
        "requires-macros",
        &[("s.hpp", header), ("config.hpp", config)],
    );
    let found = dir.extract(json!({"paths": ["s.hpp"]}));
    let shown = |path: &str| sig(Lang::Cpp, &found.items, path).replace('\n', " ");
    assert_eq!(
        ["a", "b", "D", "e", "f", "g", "h"].map(shown),
        [
            "template <class T> REQ REQ(T x) { x + 1; } int a(T t)",
            "template <class T> REQ C<T> && REQ(T x) { x + 1; } int b(T t)",
            "template <class T> LIB_REQ LIB_REQ(T x) { x + 1; } struct D",
            "template <class T> LIB_ALSO LIB_ALSO(T x) { x + 1; } int e(T t)",
            "template <class T> int f(T t) REQ REQ { t + 1; }",
            "template <class T> REQ HAS_ADD int g(T t)",
            "template <class T> REQ C<T> API int h(T t)",
        ]
    );
}
