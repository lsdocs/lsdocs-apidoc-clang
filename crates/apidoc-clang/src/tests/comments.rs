//! Which comment an item has.

use super::*;

#[test]
fn a_definition_outside_of_the_class_may_have_the_comment() {
    let both = |of: &str| {
        format!(
            "struct A{of} {{\n  void out({of} a);\n  /// In.\n  void in({of} a);\n  \
             /// In.\n  void both({of} a);\n}};\n\
             /// Out.\ninline void A{of}::out({of} a) {{}}\n\
             inline void A{of}::in({of} a) {{}}\n\
             /// Out.\ninline void A{of}::both({of} a) {{}}\n"
        )
    };
    let header = both("int").replace("Aint", "A") + &both("auto").replace("Aauto", "B");
    let dir = Headers::new("comments-outside", &[("a.hpp", &header)]);
    let found = dir.extract(json!({"paths": ["a.hpp"], "args": ["-std=c++20"]}));
    let docs = |name: &str| find(&found.items, name).docs.clone().unwrap_or_default();
    for name in ["out", "in", "both"] {
        let (usual, auto) = (docs(&format!("A::{name}")), docs(&format!("B::{name}")));
        assert_eq!(usual, auto, "{name}");
    }
    assert_eq!(docs("B::out"), "Out.");
}

#[test]
fn a_method_has_the_comment_of_a_category() {
    let header = "\
@protocol Moving
/// Of the protocol of a category.
- (void)move;
/// Of the protocol of a category.
- (void)turn;
@end
@interface Base
- (void)both;
@end
@interface Base (More) <Moving>
/// Of a category.
- (void)draw;
/// Of a category.
- (void)turn;
/// Of a category.
+ (void)make;
@end
@interface Shape : Base
- (void)draw;
- (void)move;
- (void)turn;
- (void)both;
- (void)make;
- (void)later;
@end
@interface Shape (Late)
/// Of its own category.
- (void)later;
/// Of its own category.
- (void)both;
- (void)draw;
@end
";
    let dir = Headers::new("comments-categories", &[("a.h", header)]);
    let found = dir.extract(json!({"paths": ["a.h"], "extensions": {"h": "obj-c"}}));
    let docs = |name: &str| find(&found.items, name).docs.clone().unwrap_or_default();
    assert_eq!(docs("Shape::draw"), "Of a category.");
    assert_eq!(docs("Shape::move"), "Of the protocol of a category.");
    assert_eq!(docs("Shape::turn"), "Of a category.");
    assert_eq!(docs("Shape::later"), "Of its own category.");
    assert_eq!(docs("Shape::both"), "Of its own category.");
    assert_eq!(docs("Shape::make"), "");
}

/// libclang takes functions that differ in the concept of an `auto` for one.
#[test]
fn a_comment_is_not_that_of_another_overload() {
    let header = "\
template <class T> concept C1 = sizeof(T) == 1;
template <class T> concept C2 = sizeof(T) == 2;
void a(C1 auto x);
/// C2 one.
void a(C2 auto x);
struct S {
  void m(C1 auto x);
  void m(C2 auto x);
};
inline void S::m(C1 auto x) {}
/// C2 one.
inline void S::m(C2 auto x) {}
";
    let dir = Headers::new("comments-constrained", &[("a.hpp", header)]);
    let found = dir.extract(json!({"paths": ["a.hpp"], "args": ["-std=c++20"]}));
    assert_eq!(find(&found.items, "a").docs, None);
    assert_eq!(find(&found.items, "S::m").docs, None);

    // Nor that of one in another header.
    let one = "template <class T> concept C1 = sizeof(T) == 1;\n\
               template <class T> concept C2 = sizeof(T) == 2;\n\
               void a(C1 auto x);\ntemplate <C1 T> void b(T x);\n\
               void c(C1 auto x);\n";
    let two = "#include \"one.hpp\"\n/// C2 one.\nvoid a(C2 auto x);\n\
               /// C2 one.\ntemplate <C2 T> void b(T x);\n\
               /// The same.\nvoid c(C1  auto x);\n";
    let dir = Headers::new("comments-concepts", &[("one.hpp", one), ("two.hpp", two)]);
    let found = dir.extract(json!({"paths": ["one.hpp", "two.hpp"], "args": ["-std=c++20"]}));
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
    for name in ["a", "b"] {
        let item = find(&found.items, name);
        let first = item.overloads.first().unwrap_or(item);
        assert_eq!(first.docs, None, "{name}");
    }
    let same = find(&found.items, "c").docs.as_deref();
    assert_eq!(same, Some("The same."));
}

/// The files the comment of `name` and the item itself are in, and where the
/// comment starts.
fn places(found: &Extracted, name: &str) -> (String, String, usize) {
    let item = find(&found.items, name);
    let own = item.location.as_ref().unwrap().file.clone();
    let from = item.file_of_docs().unwrap().to_owned();
    let at = item.docs_map.first().unwrap_or_else(|| panic!("{name}"));
    (own, from, at.source[0] as usize)
}

#[tokio::test]
async fn an_inherited_comment_is_where_it_is_written() {
    let base = "\
// ü
/** B. */
struct Base {
  /** Runs. */\r
  virtual void run();
  /** Here. */
  virtual void own();
};
";
    let other = "struct Outer { /** Outside. */ virtual void go(); };\n";
    let header = "\
#include \"base.hpp\"
#include \"outer.hpp\"
/** D. */
struct Derived : Base, Outer { void run() override; void go() override; };
struct Same { /** S. */ virtual void s(); };
struct Again : Same { void s() override; };
";
    let dir = Headers::new(
        "comments-files",
        &[
            ("inc/base.hpp", base),
            ("ext/outer.hpp", other),
            ("a.hpp", header),
        ],
    );
    let include = format!("-I{}", dir.0.join("ext").display());
    let settings = json!({"paths": ["inc", "a.hpp"], "args": [include]});
    let found = dir.extract(settings.clone());
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
    let at = |source: &str, text: &str| source.find(text).unwrap();
    let a = "a.hpp".to_owned();
    assert_eq!(
        places(&found, "Derived::run"),
        (a.clone(), "inc/base.hpp".to_owned(), at(base, "Runs."))
    );
    // Of a header that is not documented too.
    assert_eq!(
        places(&found, "Derived::go"),
        (a.clone(), "ext/outer.hpp".to_owned(), at(other, "Outside."))
    );
    assert_eq!(
        places(&found, "Again::s"),
        (a.clone(), a.clone(), at(header, "S."))
    );
    assert_eq!(find(&found.items, "Again::s").docs_file, None);

    // Two files with the same comment at the same place.
    let one = "//              \nstruct X     { /** F. */ virtual void f(); };\n";
    let two = "#include \"x.hpp\"\nstruct Y : X { /** F. */ int y; void f() override; };\n";
    assert_eq!(at(one, "F."), at(two, "F."));
    let same = Headers::new("comments-same", &[("x.hpp", one), ("y.hpp", two)]);
    let both = same.extract(json!({"paths": ["x.hpp", "y.hpp"]}));
    assert_eq!(places(&both, "Y::f").1, "x.hpp");

    let page = "```{cpp:auto-function} Derived::run\n```\n";
    let out = build(&dir.0, settings, &[("a.md", page)]).await;
    let page = &out.documents[0].0;
    assert_eq!(page.sources.len(), 1, "{page:?}");
    assert!(page.sources[0].ends_with("/inc/base.hpp"), "{page:?}");
    let placed = page.children[0].children();
    let mut shown = placed.iter().flat_map(Node::descendants);
    let start = shown.find_map(|node| match node {
        Node::Paragraph(p) => p.span.filter(|s| s.source == Some(0)),
        _ => None,
    });
    assert!(base[start.unwrap().start as usize..].starts_with("Runs."));
}

#[test]
fn a_comment_of_another_header_is_where_it_is_written() {
    let first = "\
namespace geo { void draw(); void fill(); }
";
    let second = "\
/** Shapes. */
namespace geo { void other(); }
/** \\fn void geo::draw()
 * Draws. */
";
    let dir = Headers::new("comments-elsewhere", &[("a.hpp", first), ("b.hpp", second)]);
    let found = dir.extract(json!({"paths": ["a.hpp", "b.hpp"]}));
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
    let (own, from, at) = places(&found, "geo::draw");
    assert_eq!((own.as_str(), from.as_str()), ("a.hpp", "b.hpp"));
    assert!(second[at..].starts_with("Draws."));
    let (own, from, at) = places(&found, "geo");
    assert_eq!((own.as_str(), from.as_str()), ("a.hpp", "b.hpp"));
    assert!(second[at..].starts_with("Shapes."));

    let base = "\
@interface Base
/// Draws.
- (void)draw;
@end
@interface Base (More)
@end
";
    let shape = "\
#import \"base.h\"
@interface Shape : Base
- (void)draw;
@end
/// More of it.
@interface Base (More)
@end
";
    let dir = Headers::new("comments-objc", &[("base.h", base), ("shape.h", shape)]);
    let settings = json!({"paths": ["base.h", "shape.h"], "extensions": {"h": "obj-c"}});
    let found = dir.extract(settings);
    let (own, from, at) = places(&found, "Shape::draw");
    assert_eq!((own.as_str(), from.as_str()), ("shape.h", "base.h"));
    assert!(base[at..].starts_with("Draws."));
    let (own, from, at) = places(&found, "Base(More)");
    assert_eq!((own.as_str(), from.as_str()), ("base.h", "shape.h"));
    assert!(shape[at..].starts_with("More of it."));
}

#[test]
fn files_that_are_not_utf_8_are_read() {
    let header = "\
#include \"base.hpp\"
struct D : B { void run() override; void go() override; };
";
    let dir = Headers::new("comments-latin", &[("a.hpp", header)]);
    let base = b"// \xa9 Acme\nstruct B {\n  /** Runs. */\n  virtual void run();\n  /** G\xf6. */\n  virtual void go();\n};\n";
    std::fs::create_dir_all(dir.0.join("ext")).unwrap();
    std::fs::write(dir.0.join("ext/base.hpp"), base).unwrap();
    let include = format!("-I{}", dir.0.join("ext").display());
    let found = dir.extract(json!({"paths": ["a.hpp"], "args": [include]}));
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
    assert_eq!(
        find(&found.items, "D::run").docs.as_deref().unwrap(),
        "Runs."
    );
    let (_, from, at) = places(&found, "D::run");
    assert_eq!(from, "ext/base.hpp");
    assert!(base[at..].starts_with(b"Runs."));
    assert!(
        find(&found.items, "D::go")
            .docs
            .as_deref()
            .unwrap()
            .starts_with('G')
    );

    // So are those of Objective-C.
    let shape = "\
#import \"base.h\"
@interface Shape : Base
- (void)draw;
@end
";
    let dir = Headers::new("comments-latin-objc", &[("shape.h", shape)]);
    let base = b"// \xa9 Acme\n@protocol P\n/// Draws.\n- (void)draw;\n@end\n@interface Base <P>\n@end\n@interface Base (More)\n- (void)more;\n@end\n";
    std::fs::write(dir.0.join("base.h"), base).unwrap();
    let found = dir.extract(json!({"paths": ["shape.h"], "extensions": {"h": "obj-c"}}));
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
    let (_, from, at) = places(&found, "Shape::draw");
    assert_eq!(from, "base.h");
    assert!(base[at..].starts_with(b"Draws."));
}

/// A header is named as in `paths`, however it is included.
#[test]
#[cfg(windows)]
fn a_header_included_in_another_case_has_its_name() {
    let dir = Headers::new(
        "comments-case",
        &[
            (
                "inc/base.hpp",
                "struct B { /** Runs. */ virtual void run(); };\n",
            ),
            (
                "inc/a.hpp",
                "#include \"Base.hpp\"\nstruct D : B { void run() override; };\n",
            ),
        ],
    );
    let found = dir.extract(json!({"paths": ["inc/a.hpp", "inc/base.hpp"]}));
    assert_eq!(places(&found, "D::run").1, "inc/base.hpp");
}

#[test]
fn what_has_no_comment_has_no_file_of_one() {
    let dir = Headers::new(
        "comments-none",
        &[("a.hpp", "namespace n {}\n"), ("b.hpp", "namespace n {}\n")],
    );
    let found = dir.extract(json!({"paths": ["a.hpp", "b.hpp"]}));
    assert_eq!(find(&found.items, "n").docs_file, None);
}

#[test]
fn a_later_header_may_have_the_comment() {
    let one = "\
/** Own. */
void own();
void g(int); void g(char);
void g(long);
template <class T> T most(T a, T b);
extern int count;
struct Shape { int size; };
namespace geo { void draw(); }
void secret();
void bare();
";
    let two = "\
/** Not this. */
void own();
/** Of the char. */
void g(char);
/** Of the long. */
void g(long);
/** The greater. */
template <class T> T most(T a, T b);
/** How many. */
extern int count;
/** A shape. */
struct Shape;
/** Around. */
namespace geo {
/** Draws. */
void draw();
}
/** \\private */
void secret();
void bare();
";
    let three = "/** Too late. */\nvoid g(long);\n/** At last. */\nvoid bare();\n";
    let dir = Headers::new(
        "comments-later",
        &[("one.hpp", one), ("two.hpp", two), ("three.hpp", three)],
    );
    let found = dir.extract(json!({"paths": ["one.hpp", "two.hpp", "three.hpp"]}));
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
    let docs = |name: &str| find(&found.items, name).docs.clone().unwrap_or_default();
    assert_eq!(docs("own"), "Own.");
    let overloads = &find(&found.items, "g").overloads;
    let of_each: Vec<_> = overloads.iter().map(|o| o.docs.as_deref()).collect();
    assert_eq!(of_each, [None, Some("Of the char."), Some("Of the long.")]);
    let from = overloads[1].docs_map[0].source[0] as usize;
    assert_eq!(overloads[1].file_of_docs(), Some("two.hpp"));
    assert!(two[from..].starts_with("Of the char."));
    for (name, text) in [
        ("most", "The greater."),
        ("count", "How many."),
        ("Shape", "A shape."),
        ("geo::draw", "Draws."),
    ] {
        assert_eq!(docs(name), text);
        let (own, from, at) = places(&found, name);
        assert_eq!((own.as_str(), from.as_str()), ("one.hpp", "two.hpp"));
        assert!(two[at..].starts_with(text));
    }
    assert_eq!(docs("bare"), "At last.");
    assert_eq!(places(&found, "bare").1, "three.hpp");
    let secret = find(&found.items, "secret");
    assert_eq!(secret.visibility, Visibility::Private);
}

/// A header with only a declaration may come first: the definition is what is
/// documented.
#[test]
fn a_definition_comes_after_its_commented_declaration() {
    let forward = "\
/** A shape. */
struct Shape;
/** Not this. */
template <class T> class Box;
/** \\private */
struct Hidden;
/** Opaque. */
struct Opaque;
";
    let defined = "\
struct Shape { /** Its size. */ int size; };
/** A box. */
template <class T> class Box { public: int size; };
struct Hidden { int size; };
";
    let dir = Headers::new(
        "comments-forward",
        &[("fwd.hpp", forward), ("shape.hpp", defined)],
    );
    for paths in [["fwd.hpp", "shape.hpp"], ["shape.hpp", "fwd.hpp"]] {
        let found = dir.extract(json!({"paths": paths}));
        assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
        let shape = find(&found.items, "Shape");
        assert_eq!(shape.docs.as_deref(), Some("A shape."));
        assert_eq!(shape.members.len(), 1);
        let (own, from, at) = places(&found, "Shape");
        assert_eq!((own.as_str(), from.as_str()), ("shape.hpp", "fwd.hpp"));
        assert!(forward[at..].starts_with("A shape."));
        let of_box = find(&found.items, "Box");
        assert_eq!(of_box.docs.as_deref(), Some("A box."));
        assert_eq!(of_box.members.len(), 1);
        let hidden = find(&found.items, "Hidden");
        assert_eq!(hidden.visibility, Visibility::Private);
        assert_eq!(hidden.members.len(), 1);
        let opaque = find(&found.items, "Opaque");
        assert_eq!(opaque.docs.as_deref(), Some("Opaque."));
        // Each once.
        let all: usize = found.items.iter().map(|h| h.members.len()).sum();
        assert_eq!(all, 4, "{paths:?}");
    }
}
