//! Comments that say something of other lines than the declaration below
//! them: `\fn` and the like, `\cond`, and the braces of groups.

use lsdocs_apidoc::{Item, Visibility};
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
    // Where it is, if that is the item's file.
    let source = std::fs::read_to_string(dir.0.join("a.hpp")).unwrap();
    let add = find(items, "ns::add").docs_map[0].source[0] as usize;
    assert_eq!(add, source.find("Adds.").unwrap());
    assert!(find(items, "ns").docs_map.is_empty());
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
        ("e", &["io", "fast"]),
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
    for (path, text, signature) in [
        ("f", "Shown.", "void f(char)"),
        ("C::C", "Makes.", "C(int)"),
    ] {
        let item = find(&found.items, path);
        assert_eq!(item.visibility, Visibility::Public);
        assert_eq!(item.docs.as_deref(), Some(text));
        let shown = item.signature.as_ref().unwrap().text.as_deref();
        assert_eq!(shown, Some(signature));
        assert!(item.overload_docs.is_empty());
    }
    let found = dir.extract(json!({"paths": ["."], "private": true}));
    let f = find(&found.items, "f");
    assert_eq!(f.visibility, Visibility::Public);
    let shown = f.signature.as_ref().unwrap().text.as_deref();
    assert_eq!(shown, Some("void f(int)\nvoid f(char)"));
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
