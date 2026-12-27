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
}
