//! What the macros of a project declare.

use super::*;

const HEADER: &str = "\
#define NAMED(n) int n(int a, int b)
#define PAIR(T, n) T get_##n() const; void set_##n(T v);
#define OLD(n) [[deprecated(\"No more.\")]] void n(const char *s = \"x\")
#define TMPL(n) template <class T> T n(T a) noexcept
#define VAR(n) extern int n
#define HANDLE(n) struct n##_s; typedef struct n##_s *n
#define DEF(n) int n(int a) { return a + 1; }
namespace geo {
/** Adds. */
NAMED(add);
/// A shape.
struct Shape {
  /** The size. */
  PAIR(unsigned long, size)
  Shape();
  PAIR(int, plain)
};
/// Gone.
OLD(gone);
/// Any.
TMPL(any);
/// How many.
VAR(count);
/// A window.
HANDLE(window);
/// Def.
DEF(def)
NAMED(plain);
/// Another add.
NAMED(add);
/** \\private */
NAMED(hidden);
/** \\file
 * This header. */
NAMED(after_file);

// A plain comment.
NAMED(plain2);
}
";

#[test]
fn a_comment_documents_what_a_macro_declares() {
    let dir = Headers::new("from-macros", &[("a.hpp", HEADER)]);
    let found = dir.extract(json!({"paths": ["a.hpp"]}));
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
    let all: Vec<String> = found.items[0]
        .walk()
        .into_iter()
        .filter(|i| i.path.len() > 1 && i.kind != ItemKind::Macro)
        .filter(|i| i.visibility == Visibility::Public)
        .map(|i| {
            let text = i.signature.as_ref().and_then(|s| s.text.clone());
            let docs = i.docs.clone().unwrap_or_default();
            format!(
                "{} {}: {} | {docs}",
                i.location.as_ref().unwrap().line.unwrap(),
                i.path.join("::"),
                text.unwrap()
            )
        })
        .collect();
    assert_eq!(
        all,
        [
            "10 geo::add: int add(int a, int b) | Adds.",
            "12 geo::Shape: struct Shape | A shape.",
            "14 geo::Shape::get_size: unsigned long get_size() const | The size.",
            "14 geo::Shape::set_size: void set_size(unsigned long v) | The size.",
            "15 geo::Shape::Shape: Shape() | ",
            "19 geo::gone: void gone(const char *s = \"x\") | Gone.",
            "21 geo::any: template <class T>\nT any(T a) noexcept | Any.",
            "23 geo::count: extern int count | How many.",
            "25 geo::window: typedef struct window_s *window | A window.",
            "27 geo::def: int def(int a) | Def.",
        ]
    );
    let gone = find(&found.items, "geo::gone");
    assert_eq!(gone.deprecated.as_deref(), Some("No more."));
    assert_eq!(gone.signature.as_ref().unwrap().params.len(), 1);
    // A finding in the text is where it is in the header.
    let add = find(&found.items, "geo::add");
    let span = add.docs_map[0];
    assert!(HEADER[span.source[0] as usize..].starts_with("Adds."));
}

#[test]
fn a_comment_documents_the_methods_a_macro_declares() {
    let header = "\
#define METH(n) - (void)n
#define ACT(n) - (int)n:(int)a with:(char *)b
#define PROP(n) @property (nonatomic) int n
@protocol Doing
/// Of the protocol.
- (void)go;
@end
@interface A <Doing>
/// Goes.
METH(go);
/// Acts.
ACT(act);
- (void)own;
METH(plain);
/// Wide.
PROP(width);
@end
";
    let dir = Headers::new("from-macros-objc", &[("a.h", header)]);
    let found = dir.extract(json!({"paths": ["a.h"], "extensions": {"h": "obj-c"}}));
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
    let class = find(&found.items, "A");
    let members: Vec<String> = class
        .members
        .iter()
        .map(|i| {
            let text = i.signature.as_ref().and_then(|s| s.text.clone());
            let docs = i.docs.clone().unwrap_or_default();
            format!("{}: {} | {docs}", i.name(), text.unwrap())
        })
        .collect();
    assert_eq!(
        members,
        [
            "go: - (void)go | Goes.",
            "act:with:: - (int)act:(int)a with:(char *)b | Acts.",
            "own: - (void)own | ",
            "width: @property (nonatomic) int width | Wide.",
        ]
    );
}
