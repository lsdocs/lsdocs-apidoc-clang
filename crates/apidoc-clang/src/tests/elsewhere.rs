//! Comments that say something of other lines than the declaration below
//! them: `\fn` and the like, `\cond`, and the braces of groups.

use lsdocs_apidoc::{DocNode, Item, Visibility};
use serde_json::json;

use super::{Headers, find};

fn docs<'a>(items: &'a [Item], path: &str) -> &'a str {
    find(items, path).docs.as_deref().unwrap_or_default()
}

#[test]
fn a_comment_documents_what_it_names() {
    let dir = Headers::new(
        "names",
        &[
            (
                "a.hpp",
                "/** \\fn int ns::add(int a, int b)\n * Adds.\n * \\param a One. */\n\n\
                 namespace ns {\n\
                 int add(int a, int b);\n\
                 /// \\class Box ns/box.hpp\n/// A box.\n\
                 class Box { public:\n int size; /** \\fn int operator()(int)\n * Calls. */ int operator()(int); };\n\
                 /// Its own.\n/// \\var other_value\n\
                 extern int value;\n\
                 /// Own.\n\
                 int both();\n\
                 }\n\
                 /** \\var int ns::Box::size\n * Its size. */\n\
                 /*! \\fn both\n * More, see \\ref add. */\n\
                 int other_value;\n\
                 /** \\def MAX(a, b)\n * The greater. */\n\n#define MAX(a, b) a\n\
                 /** \\struct opaque\n * Hidden inside. */\n\nstruct opaque;\n",
            ),
            ("b.hpp", "/** \\namespace ns\n * All of it. */\n"),
        ],
    );
    let found = dir.extract(json!({"paths": ["."]}));
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
    let items = &found.items;
    assert_eq!(docs(items, "ns::add"), "Adds.\n\\param a One.");
    assert_eq!(docs(items, "ns::Box"), "A box.");
    assert_eq!(docs(items, "ns::Box::operator()"), "Calls.");
    assert_eq!(docs(items, "ns::Box::size"), "Its size.");
    assert_eq!(docs(items, "ns::value"), "");
    assert_eq!(docs(items, "other_value"), "Its own.");
    assert!(docs(items, "ns::both").starts_with("Own.\n\nMore, see "));
    assert_eq!(find(items, "ns::both").docs_nodes.len(), 1);
    assert_eq!(docs(items, "MAX"), "The greater.");
    assert_eq!(docs(items, "opaque"), "Hidden inside.");
    assert_eq!(docs(items, "ns"), "All of it.");
    // Where it is, in the item's file or another.
    let source = std::fs::read_to_string(dir.0.join("a.hpp")).unwrap();
    let add = find(items, "ns::add").docs_map[0].source[0] as usize;
    assert_eq!(add, source.find("Adds.").unwrap());
    let ns = find(items, "ns");
    assert_eq!(ns.location.as_ref().unwrap().file, "./a.hpp");
    assert_eq!(ns.docs_file.as_deref(), Some("./b.hpp"));
    assert_eq!(ns.docs_map[0].source[0], 21);
}

#[test]
fn a_comment_that_names_nothing_is_reported() {
    let dir = Headers::new(
        "names-nothing",
        &[(
            "a.h",
            "int a;\n/** \\fn void gone(int)\n * Text. */\nint b;\n",
        )],
    );
    let found = dir.extract(json!({"paths": ["a.h"]}));
    assert_eq!(docs(&found.items, "b"), "");
    let messages: Vec<&str> = found.diagnostics.iter().map(|d| &*d.message).collect();
    assert_eq!(
        messages,
        ["a.h:2: `\\fn void gone(int)`: no `gone` here to document"]
    );
}

#[test]
fn conditional_text_is_hidden() {
    let source = "/** Shown.\n * \\cond DEV\n * Hidden.\n * \\endcond\n * Too. */\nvoid a();\n\
                  /// \\cond\n/// Of b.\nvoid b();\n/// \\endcond\n\
                  /// Of c.\nvoid c();\n\
                  /** Code:\n * \\code\n * \\cond\n * \\endcode */\nvoid d();\n\
                  // \"quoted\n//! @cond X\n#define E 1\nstruct F { int g; };\n//! @endcond\n\
                  const char *h = \"/** \\cond */\";\nint i;\n";
    let dir = Headers::new("cond", &[("a.hpp", source)]);
    for private in [false, true] {
        let found = dir.extract(json!({"paths": ["."], "private": private}));
        assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
        let items = &found.items;
        assert_eq!(docs(items, "a"), "Shown.\nToo.");
        assert_eq!(docs(items, "c"), "Of c.");
        assert_eq!(docs(items, "d"), "Code:\n\\code\n\\cond\n\\endcode");
        for (path, hidden) in [
            ("a", false),
            ("b", true),
            ("c", false),
            ("d", false),
            ("E", true),
            ("F", true),
            ("h", false),
            ("i", false),
        ] {
            let is = find(items, path).visibility == Visibility::Private;
            assert_eq!(is, hidden, "{path}");
        }
    }
}

#[test]
fn braces_put_items_in_a_group() {
    let source = "/** \\defgroup io Input\n * Its text.\n * @{ */\n/// Reads.\nvoid a();\n\
                  struct B { int c; };\n\
                  namespace ns { void d(); }\n\
                  /** \\addtogroup fast Fast ones @{ */\nvoid e();\n/** @} */\n\
                  /** \\name Others\n * @{ */\nvoid f();\n/** @} */\n\
                  /** @} */\nvoid g();\n\
                  /// \\ingroup io fast\n/// \\{\nvoid h();\n/// \\}\nvoid i();\n";
    let dir = Headers::new("braces", &[("a.hpp", source)]);
    let found = dir.extract(json!({"paths": ["."]}));
    let items = &found.items;
    for (path, groups) in [
        ("a", &["io"][..]),
        ("B", &["io"]),
        ("B::c", &[]),
        ("ns", &[]),
        ("ns::d", &["io"]),
        ("e", &["fast"]),
        ("f", &["io"]),
        ("g", &[]),
        ("h", &["io", "fast"]),
        ("i", &[]),
    ] {
        assert_eq!(find(items, path).groups, groups, "{path}");
    }
    assert_eq!(docs(items, "a"), "Reads.");
}

/// A private overload says nothing of the others.
#[test]
fn overloads_are_private_on_their_own() {
    let source = "/// \\internal Secret.\nvoid f(int);\n/// Shown.\nvoid f(char);\n\
                  class C { public:\n/// Makes.\nC(int); private:\n/// Never.\nC(char); };\n";
    let dir = Headers::new("overload-privacy", &[("a.hpp", source)]);
    let found = dir.extract(json!({"paths": ["."]}));
    let (hidden, public) = (Visibility::Private, Visibility::Public);
    for (path, first, second) in [("f", hidden, public), ("C::C", public, hidden)] {
        let item = find(&found.items, path);
        assert_eq!(item.visibility, public);
        let seen: Vec<_> = item.overloads.iter().map(|o| o.visibility).collect();
        assert_eq!(seen, [first, second], "{path}");
    }
}

#[test]
fn internal_text_beside_code() {
    let source = "/** A.\n * \\internal\n * \\code\n * x\n * \\endcode \\endinternal\n * B. */\nvoid a();\n\
                  /** A.\n * \\code\n * x\n * \\endcode \\internal Secret.\n * More. */\nvoid b();\n";
    let dir = Headers::new("internal-code", &[("a.h", source)]);
    let found = dir.extract(json!({"paths": ["."]}));
    assert_eq!(docs(&found.items, "a"), "A.\n\nB.");
    assert_eq!(docs(&found.items, "b"), "A.\n\\code\nx\n\\endcode");
}

/// Hidden openings of a namespace say nothing of the others.
#[test]
fn a_namespace_opened_in_hidden_lines() {
    let hidden = "/// \\cond X\n/// Not this.\nnamespace lib { void hidden(); }\n\
                  namespace only { void inside(); }\n/// \\endcond\n";
    let shown = "/// The lib.\nnamespace lib { void run(); }\n";
    for files in [
        vec![("a.hpp", format!("{shown}{hidden}"))],
        vec![("a.hpp", format!("{hidden}{shown}"))],
        vec![("a.hpp", hidden.to_owned()), ("b.hpp", shown.to_owned())],
    ] {
        let files: Vec<(&str, &str)> = files.iter().map(|(n, t)| (*n, t.as_str())).collect();
        let dir = Headers::new("hidden-namespace", &files);
        let found = dir.extract(json!({"paths": ["."]}));
        for (path, private) in [
            ("lib", false),
            ("lib::run", false),
            ("lib::hidden", true),
            ("only", true),
        ] {
            let is = find(&found.items, path).visibility == Visibility::Private;
            assert_eq!(is, private, "{path} in {files:?}");
        }
        assert_eq!(docs(&found.items, "lib"), "The lib.");
    }
}

/// A comment above the item it names is that item's, however it is
/// declared.
#[test]
fn declarations_name_their_item() {
    for (i, (command, declaration, path)) in [
        ("typedef void (*cb_t)(int)", "typedef void (*cb_t)(int);", "cb_t"),
        ("var int (*handler)(void)", "extern int (*handler)(void);", "handler"),
        ("fn EXPORT(int) api(void)", "#define EXPORT(t) t\nX EXPORT(int) api(void);", "api"),
        ("fn __attribute__((pure)) int api(void)", "__attribute__((pure)) int api(void);", "api"),
        ("var unsigned flags : 3", "struct S {\nX unsigned flags : 3; };", "S::flags"),
        ("fn void apply(operator_t op)", "typedef int operator_t;\nX void apply(operator_t op);", "apply"),
        ("fn int count_operators(void)", "int count_operators(void);", "count_operators"),
        ("class operators", "class operators {};", "operators"),
        ("fn Vec(int n)", "template<class T> class Vec {\nX Vec(int n); };", "Vec::Vec"),
        ("fn ~Vec()", "template<class T> class Vec {\nX ~Vec(); };", "Vec::~Vec"),
        ("fn T Vec<T>::at(int i) const", "template<class T> class Vec {\nX T at(int i) const; };", "Vec::at"),
        ("fn bool operator==(int o) const", "struct V {\nX bool operator==(int o) const; };", "V::operator=="),
        ("fn V::operator bool() const", "struct V {\nX operator bool() const; };", "V::operator bool"),
        ("fn auto f(int a) -> int", "auto f(int a) -> int;", "f"),
        ("fn int f(int a,\n * int b)", "int f(int a, int b);", "f"),
        ("var std::map<int, int> table", "namespace std { template<class A, class B> struct map; }\nX extern std::map<int, int> table;", "table"),
        ("var int sizes[3] = {1, 2, 3}", "extern int sizes[3];", "sizes"),
        ("enum Color", "enum class Color { Red };", "Color"),
        ("def LOG(...)", "\n#define LOG(...) 1", "LOG"),
    ]
    .into_iter()
    .enumerate()
    {
        let comment = format!("/** \\{command}\n * Documented. */\n");
        // Above it, and away from it.
        let above = if declaration.contains("\nX ") {
            declaration.replace("\nX ", &format!("\n{comment}"))
        } else {
            format!("{comment}{declaration}")
        };
        let apart = format!(
            "{}\nint last;\n{comment}",
            declaration.replace("\nX ", "\n").trim_start_matches("X ")
        );
        for (how, text) in [("above", above), ("apart", apart)] {
            let dir = Headers::new(&format!("declared-{i}-{how}"), &[("a.hpp", &text)]);
            let found = dir.extract(json!({"paths": ["."]}));
            assert!(found.diagnostics.is_empty(), "{text}: {:?}", found.diagnostics);
            assert_eq!(docs(&found.items, path), "Documented.", "{text}");
        }
    }
}

#[test]
fn braces_as_headers_write_them() {
    let groups = |name: &str, source: &str, path: &str| {
        let dir = Headers::new(&format!("group-braces-{name}"), &[("a.h", source)]);
        let found = dir.extract(json!({"paths": ["."]}));
        let item = find(&found.items, path);
        (item.groups.clone(), item.docs.clone().unwrap_or_default())
    };
    let open = "/** \\ingroup all\n * \\defgroup io Input\n * @{ */\nint a;\n";
    // A group's `\\ingroup` is the group's own.
    assert_eq!(groups("nested", open, "a").0, ["io"]);
    for (i, close) in [
        "/*@} end of group io */",
        "/** @} end of group io */",
        "/*@}*/",
        "//@}",
        "/** @} */ /* end of io */",
        "///@}",
    ]
    .iter()
    .enumerate()
    {
        let source = format!("{open}{close}\n/** Of b. */\nint b;\n");
        let (found, docs) = groups(&format!("close-{i}"), &source, "b");
        assert!(found.is_empty(), "{close}: {found:?}");
        assert_eq!(docs, "Of b.", "{close}");
    }
    let formula = "/** Of b.\n * \\f[ \\{ 1,\n * \\} 2 \\}\n * \\f] and \\f$ \\{x\\} \\f$ */\nint b;\nint c;\n";
    let source = format!("{open}{formula}");
    assert_eq!(groups("formula-b", &source, "b").0, ["io"]);
    assert_eq!(groups("formula-c", &source, "c").0, ["io"]);
    let source = format!("/*@{{*/\nint a;\n/*@}}*/\n{open}int c;\n");
    assert_eq!(groups("plain", &source, "c").0, ["io"]);
}

/// What the preprocessor leaves out says nothing.
#[test]
fn inactive_lines_are_not_read() {
    let source = "#ifdef NEVER\n/** \\fn int win(void)\n * Text. */\nint win(void);\n/** \\cond */\n#endif\nint a;\n";
    let dir = Headers::new("inactive", &[("a.h", source)]);
    let found = dir.extract(json!({"paths": ["."]}));
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
    assert_eq!(find(&found.items, "a").visibility, Visibility::Public);
}

#[test]
fn named_comments_of_overloads_and_redeclarations() {
    let overloaded = "void far(int);\nvoid far(char c);\nstruct S {\nint at(int i);\nint at(int i) const;\nvoid no();\nvoid no(int);\n};\nint x;\n\
                      /** \\fn int S::at(int) const\n * Const. */\n/** \\fn int S::at(int index)\n * Not. */\n\
                      /** \\fn S::no()\n * None. */\n/** \\fn void S::no\n * Any. */\n/** \\fn void S::no(long)\n * Wrong. */\n";
    let same = "int f(int);\nint last;\n/** \\fn int f(int)\n * Doc A. */\n";
    let dir = Headers::new(
        "named-overloads",
        &[
            ("a.hpp", same),
            ("b.hpp", same),
            (
                "c.hpp",
                "void g(int);\nvoid g(char);\nint z;\n/** \\fn void g(char b)\n * \\private */\n",
            ),
            ("d.hpp", overloaded),
            (
                "e.hpp",
                "void far(bool);\nint e;\n/** \\fn far(char)\n * Far. */\n",
            ),
        ],
    );
    let found = dir.extract(json!({"paths": ["."]}));
    let problems: Vec<&str> = found
        .diagnostics
        .iter()
        .map(|d| d.message.as_str())
        .collect();
    assert_eq!(
        problems,
        ["./d.hpp:18: `\\fn void S::no(long)`: no overload has these parameters"]
    );
    assert_eq!(docs(&found.items, "f"), "Doc A.");
    let g = find(&found.items, "g");
    assert_eq!(g.visibility, Visibility::Public);
    let seen: Vec<_> = g.overloads.iter().map(|o| o.visibility).collect();
    assert_eq!(seen, [Visibility::Public, Visibility::Private]);
    let docs_of = |path| -> Vec<Option<&str>> {
        let item = find(&found.items, path);
        item.declarations().map(|i| i.docs.as_deref()).collect()
    };
    assert_eq!(docs_of("S::at"), [None, Some("Not."), Some("Const.")]);
    assert_eq!(docs_of("S::no"), [Some("Any."), Some("None."), None]);
    // Of two headers, the one with that overload.
    assert_eq!(docs_of("far"), [None, None, Some("Far.")]);
}

/// A name is looked up from where its comment is.
#[test]
fn named_items_are_found_in_scope() {
    let scope = |ns: &str| {
        format!(
            "namespace {ns} {{\nextern int v;\nstruct S {{ void run(); }};\nint last;\n\
             /** \\var v\n * V of {ns}. */\n/** \\fn void S::run()\n * Run of {ns}. */\n}}\n"
        )
    };
    let source = format!(
        "{}{}int end;\n/** \\var v\n * Which? */\n",
        scope("a"),
        scope("b")
    );
    let dir = Headers::new("named-scope", &[("a.hpp", &source)]);
    let found = dir.extract(json!({"paths": ["a.hpp"]}));
    for ns in ["a", "b"] {
        assert_eq!(
            docs(&found.items, &format!("{ns}::v")),
            format!("V of {ns}.")
        );
        assert_eq!(
            docs(&found.items, &format!("{ns}::S::run")),
            format!("Run of {ns}.")
        );
    }
    let messages: Vec<&str> = found.diagnostics.iter().map(|d| &*d.message).collect();
    assert_eq!(
        messages,
        ["a.hpp:20: `\\var v`: several items are named `v`"]
    );
}

/// A mark after code on its line is about the lines below.
#[test]
fn marks_beside_code() {
    let source = "int a; /// \\cond\nint b;\n/** \\endcond */ int c;\n";
    let dir = Headers::new("beside", &[("a.h", source)]);
    let found = dir.extract(json!({"paths": ["."]}));
    for (path, private) in [("a", false), ("b", true), ("c", false)] {
        let is = find(&found.items, path).visibility == Visibility::Private;
        assert_eq!(is, private, "{path}");
    }
}

/// The groups of `@{ ... @}` place their items, and `\\copydoc` shows
/// another's documentation.
#[tokio::test]
async fn groups_and_copies_reach_a_page() {
    let source = "/** \\defgroup io Input\n * @{ */\n/** Reads.\n * \\param n How many. */\nint get(int n);\n\
                  /** \\copydoc get */\nint again(int n);\n/** @} */\n/** Not in it. */\nint other(int n);\n";
    let dir = Headers::new("braces-page", &[("a.h", source)]);
    let page = "```{c:auto-group} io\n```\n";
    let out = super::build(&dir.0, json!({"paths": ["a.h"]}), &[("a.md", page)]).await;
    let (doc, diagnostics) = &out.documents[0];
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let text = lsdocs_plugin_sdk::doctree::plain_text(&doc.children);
    assert_eq!(text.matches("Reads.").count(), 2, "{text}");
    assert_eq!(text.matches("How many.").count(), 2, "{text}");
    assert!(!text.contains("Not in it."), "{text}");
}

/// Overloads that differ in what is after their parameters.
#[test]
fn named_overloads_by_their_qualifiers() {
    let source = "namespace std { template <class K> struct map {}; }\nstruct V {\nvoid r() &;\nvoid r() &&;\n\
                  const int *b() const;\nauto b() -> const int *;\nvoid s(std::map<int> &m);\nvoid s(int);\n};\nint x;\n\
                  /** \\fn void V::r() &&\n * Moved. */\n/** \\fn auto V::b() -> const int *\n * Not const. */\n/** \\fn void V::s(map<int> &x)\n * Map. */\n";
    let dir = Headers::new("named-qualifiers", &[("a.hpp", source)]);
    let found = dir.extract(json!({"paths": ["."]}));
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
    let docs_of = |path| -> Vec<Option<&str>> {
        let item = find(&found.items, path);
        item.overloads.iter().map(|i| i.docs.as_deref()).collect()
    };
    assert_eq!(docs_of("V::r"), [None, Some("Moved.")]);
    assert_eq!(docs_of("V::b"), [None, Some("Not const.")]);
    assert_eq!(docs_of("V::s"), [Some("Map."), None]);
}

/// A declaration copied as it is, and other ways to write its types.
#[test]
fn named_overloads_as_declared() {
    let source = "#define SAL __attribute__((unused))\n#define READS(n) __attribute__((unused))\n\
                  namespace q { struct W {}; }\n\
                  void s(SAL char *b);\nvoid s(SAL int b);\nvoid r(READS(2) char *b);\nvoid r(int);\n\
                  void g(q::W w);\nvoid g(int);\nvoid k(char *);\nvoid k(const char *);\nint x;\n\
                  /** \\fn void s(SAL char *b)\n * S. */\n/** \\fn void s(int)\n * T. */\n\
                  /** \\fn void r(char *b)\n * R. */\n/** \\fn void r(READS(2) char *b)\n * Again. */\n\
                  /** \\fn void g(::q::W w)\n * G. */\n/** \\fn void k(char const *a)\n * K. */\n";
    let dir = Headers::new("named-declared", &[("a.hpp", source)]);
    let found = dir.extract(json!({"paths": ["."]}));
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
    let docs_of = |path| -> Vec<Option<&str>> {
        let item = find(&found.items, path);
        item.overloads.iter().map(|i| i.docs.as_deref()).collect()
    };
    assert_eq!(docs_of("s"), [Some("S."), Some("T.")]);
    assert_eq!(docs_of("r"), [Some("R.\n\nAgain."), None]);
    assert_eq!(docs_of("g"), [Some("G."), None]);
    assert_eq!(docs_of("k"), [None, Some("K.")]);
}

/// The name, title and text of each group described in `source`.
fn described(source: &str) -> Vec<(String, String, String)> {
    let dir = Headers::new("described", &[("a.hpp", source)]);
    let found = dir.extract(json!({"paths": ["."]}));
    for group in &found.groups {
        let docs = group.docs.as_deref().unwrap_or_default();
        for span in &group.docs_map {
            let text = &docs[span.text[0] as usize..span.text[1] as usize];
            let from = &source[span.source[0] as usize..span.source[1] as usize];
            // A reference is a token in the text.
            assert!(
                text == from || text.starts_with('\u{e000}'),
                "{text:?} {from:?}"
            );
        }
        assert_eq!(group.docs_map.is_empty(), docs.is_empty());
    }
    let groups = found.groups.into_iter();
    let texts = groups.map(|g| {
        (
            g.name,
            g.title.unwrap_or_default(),
            g.docs.unwrap_or_default(),
        )
    });
    texts.collect()
}

#[test]
fn comments_that_define_a_group_describe_it() {
    let one = |title: &str, text: &str| vec![("io".into(), title.into(), text.into())];
    for (source, expected) in [
        (
            "/** \\defgroup io Input and output\n * Reads.\n *\n * Writes.\n * @{ */\nint a;\n/** @} */",
            one("Input and output", "Reads.\n\nWrites."),
        ),
        (
            "/// \\brief Reads.\n/// @defgroup io\n/// More.",
            one("", "\\brief Reads.\nMore."),
        ),
        (
            "/** \\addtogroup io IO @{ */\nint a;\n/** @} */",
            one("IO", ""),
        ),
        (
            "/** \\weakgroup io IO \\{ */\nint a;\n/** \\} */",
            one("IO", ""),
        ),
        // It says nothing.
        ("/** \\addtogroup io\n * @{ */\nint a;\n/** @} */", vec![]),
        ("/** \\addtogroup io @{ */\nint a;\n/** @} */", vec![]),
        ("/** \\defgroup */\nint a;", vec![]),
        (
            "/** \\code\n * \\defgroup io IO\n * \\endcode */\nint a;",
            vec![],
        ),
        (
            "/** \\cond X */\n/** \\defgroup io IO */\n/** \\endcond */\nint a;",
            vec![],
        ),
        ("#if 0\n/** \\defgroup io IO */\n#endif\nint a;", vec![]),
        // Its internal text, and the comment of the item below it.
        (
            "/** \\defgroup io IO\n * Text.\n * \\internal\n * Secret. */\n/** A. */\nint a;",
            one("IO", "Text."),
        ),
        (
            "/** \\defgroup io IO\n * \\code\n * \\defgroup x X\n * \\endcode */\nint a;",
            one("IO", "\\code\n\\defgroup x X\n\\endcode"),
        ),
        (
            "/** \\defgroup io IO\n * Text.\n */\n/** \\defgroup net Net\n * Other. */\nint a;",
            vec![
                ("io".into(), "IO".into(), "Text.".into()),
                ("net".into(), "Net".into(), "Other.".into()),
            ],
        ),
        // Several of them, or something else, in one comment.
        (
            "/** Of io.\n * \\defgroup io IO\n * Text.\n * \\defgroup net Net\n * Other. */\nint a;",
            vec![
                ("io".into(), "IO".into(), "Of io.\nText.".into()),
                ("net".into(), "Net".into(), "Other.".into()),
            ],
        ),
        (
            "/** \\file a.hpp\n * \\brief File.\n * \\defgroup io IO\n * Text. */\nint a;",
            one("IO", "Text."),
        ),
        // Hidden ones have no title either.
        (
            "/** \\internal\n * \\defgroup io IO\n * Text. */\nint a;",
            vec![],
        ),
        (
            "/** \\defgroup io IO\n * \\private\n * Text. */\nint a;",
            vec![],
        ),
        // What follows the title on its line.
        (
            "/** \\defgroup io IO @{ Text. */\nint a;\n/** @} */",
            one("IO", "Text."),
        ),
        (
            "/** \\defgroup io IO \\internal Secret.\n * More. */\nint a;",
            one("IO", ""),
        ),
        (
            "/** \\defgroup io a@b \\c x */\nint a;",
            one("a@b \\c x", ""),
        ),
    ] {
        assert_eq!(described(source), expected, "{source}");
    }
}

/// The brace may have text after it.
#[test]
fn a_brace_after_a_title() {
    let source = "/** \\defgroup io IO @{ Text. */\nint a;\n/** @} */\nint b;";
    let dir = Headers::new("brace-after", &[("a.hpp", source)]);
    let found = dir.extract(json!({"paths": ["."]}));
    assert_eq!(find(&found.items, "a").groups, ["io"]);
    assert_eq!(find(&found.items, "b").groups, [""; 0]);
}

/// With `private`, all is shown.
#[test]
fn hidden_groups_with_private() {
    let source = "/** \\internal\n * \\defgroup io IO\n * Text. */\nint a;";
    let dir = Headers::new("hidden-groups", &[("a.hpp", source)]);
    let found = dir.extract(json!({"paths": ["."], "private": true}));
    let [group] = &found.groups[..] else {
        panic!("{:?}", found.groups)
    };
    assert_eq!(group.title.as_deref(), Some("IO"));
    assert_eq!(group.docs.as_deref(), Some("Text."));
}

/// A label, and the method of a class, as in an item's comment.
#[test]
fn exact_references_in_a_groups_text() {
    let source = "/** \\defgroup io IO\n * \\section sec Sec\n * See \\ref sec and \\ref +[Shape make]. */\n\
                  @interface Shape\n+ (id)make;\n@end\n";
    let dir = Headers::new("group-labels", &[("a.h", source)]);
    let found = dir.extract(json!({"paths": ["."], "extensions": {"h": "obj-c"}}));
    let [group] = &found.groups[..] else {
        panic!("{:?}", found.groups)
    };
    let roles: Vec<String> = group
        .docs_nodes
        .iter()
        .filter_map(|n| match &n.node {
            DocNode::Role { domain, role, .. } => Some(format!("{domain}:{role}")),
            _ => None,
        })
        .collect();
    assert_eq!(roles, ["std:ref", "obj-c:class-meth"]);
}

#[test]
fn names_in_a_groups_text() {
    let source = "namespace ns {\n/** \\defgroup io IO\n * See \\ref read. */\nvoid read();\n}\n";
    let dir = Headers::new("group-names", &[("a.hpp", source)]);
    let found = dir.extract(json!({"paths": ["."]}));
    let [group] = &found.groups[..] else {
        panic!("{:?}", found.groups)
    };
    assert_eq!(group.scope, ["ns"]);
    assert_eq!(group.docs_nodes.len(), 1);
    let location = group.location.as_ref().unwrap();
    assert_eq!(
        (location.file.as_str(), location.line),
        ("./a.hpp", Some(2))
    );
}
