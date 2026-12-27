//! Objective-C++ headers: C++ and Objective-C in one.

use super::obj_c::{ALL, last_links, messages, paths, read_with, settings};
use super::signature_links::linked_in;
use super::*;

const MIXED: &str = "\
#import <Foundation/Foundation.h>
#include <holder.hpp>
/** \\file
 * Of both. */
namespace geo {
/// A point. See -[Shape drawAt:] and \\ref Shape.
struct Point { int x; };
/// Which way.
enum class Way { Up };
}
@class Shape;
@protocol Drawable;
/// Draws one. See \\ref Shape(Area).
void draw(Shape *shape, id<Drawable> other);
/// What can be drawn.
@protocol Drawable
- (void)drawAt:(geo::Point)at;
@end
/// A shape. See geo::Point and \\ref draw.
@interface Shape : NSObject <Drawable> {
  geo::Point origin;
}
@property (readonly) geo::Holder<int> holder;
/// Where it is.
- (geo::Holder<geo::Point>)place;
- (void)drawAt:(geo::Point)at NS_SWIFT_NAME(draw(at:));
@end
@interface Shape (Area)
- (int)area;
@end
@interface Shape ()
- (void)more;
@end
/// Which side.
typedef NS_ENUM(NSInteger, Side) {
  /// The left one.
  SideLeft,
  SideRight
} NS_SWIFT_NAME(Shape.Side);
extern \"C\" {
/// In C.
int plain(void) API_AVAILABLE(ios(13.0));
@interface Inner : NSObject
@end
}
template <class T> T twice(T t);
#define LIMIT 3
";

const HOLDER: &str = "\
#pragma GCC system_header
namespace geo { template <class T> struct Holder { T held; }; }
";

/// What is extracted of `files`, all of them Objective-C++.
fn mixed(name: &str, files: &[(&str, &str)]) -> (Headers, Value, Extracted) {
    let files = [files, &[("sdk/holder.hpp", HOLDER)]].concat();
    let own: Vec<&str> = files.iter().map(|(name, _)| *name).collect();
    let own: Vec<&str> = own.into_iter().filter(|n| !n.starts_with("sdk/")).collect();
    let dir = read_with(name, &files);
    let mut settings = settings(&dir);
    settings["paths"] = json!(own);
    settings["extensions"] = json!({"h": "obj-cpp"});
    let found = dir.extract(settings.clone());
    (dir, settings, found)
}

/// The headers in `found`: domain and name.
fn headers(found: &Extracted) -> Vec<String> {
    let of = |i: &Item| format!("{} {}", i.domain.as_deref().unwrap(), i.name());
    found.items.iter().map(of).collect()
}

#[test]
fn an_obj_cpp_header() {
    let (_dir, _, found) = mixed("obj-cpp", &[("a.h", MIXED)]);
    assert_eq!(messages(&found), [""; 0]);
    assert_eq!(headers(&found), ["cpp a.h", "obj-c a.h"]);
    let kinds = |item: &Item| -> Vec<String> {
        let items = item.members.iter().flat_map(Item::walk);
        items.map(|i| i.path.join("::")).collect()
    };
    assert_eq!(
        kinds(&found.items[0]),
        [
            "LIMIT",
            "geo",
            "geo::Point",
            "geo::Point::x",
            "geo::Way",
            "geo::Way::Up",
            "draw",
            "Side",
            "Side::SideLeft",
            "Side::SideRight",
            "plain",
            "twice",
        ]
    );
    assert_eq!(
        paths(&found.items[1]),
        [
            "protocol Drawable",
            "method Drawable.drawAt:",
            "class Shape",
            "ivar Shape.origin",
            "property Shape.holder",
            "method Shape.place",
            "method Shape.drawAt:",
            "method Shape.more",
            "category Shape(Area)",
            "method Shape.area",
            "class Inner",
        ]
    );
    for header in &found.items {
        assert_eq!(header.docs.as_deref(), Some("Of both."));
    }
    let shown = |path: &str| Lang::Cpp.signature(find(&found.items[..1], path));
    assert_eq!(shown("draw"), "void draw(Shape *shape, id<Drawable> other)");
    assert_eq!(shown("Side"), "typedef NS_ENUM(NSInteger, Side)");
    assert_eq!(shown("plain"), "int plain(void)");
    let shown = |path: &str| Lang::ObjC.signature(find(&found.items[1..], path));
    assert_eq!(
        shown("Shape::holder"),
        "@property (readonly) geo::Holder<int> holder"
    );
    assert_eq!(shown("Shape::place"), "- (geo::Holder<geo::Point>)place");
    // `extern \"C\"` is what makes one C's here.
    let in_c = |path: &str| Clang.also_in(find(&found.items, path));
    assert_eq!(in_c("plain"), [("c".to_owned(), vec!["plain".to_owned()])]);
    assert_eq!(in_c("draw"), []);
    assert_eq!(in_c("Shape"), []);
    let side = find(&found.items, "Side");
    assert_eq!(side.docs.as_deref(), Some("Which side."));
}

#[tokio::test]
async fn links_between_both() {
    let (dir, settings, found) = mixed("obj-cpp-links", &[("a.h", MIXED)]);
    assert_eq!(
        linked_in(find(&found.items, "draw")),
        ["Shape -> Shape (class)", "Drawable -> Drawable (protocol)"]
    );
    assert_eq!(
        linked_in(find(&found.items, "Shape::place")),
        [
            "Holder -> geo::Holder<geo::Point> (type)",
            "Point -> geo::Point (type)"
        ]
    );
    let text = format!(
        "```{{cpp:auto-header}} a.h\n```\n\n```{{cpp:auto-namespace}} geo\n```\n\n{ALL}{{obj-c:class}}`Shape` {{obj-c:category}}`Shape(Area)` {{obj-c:meth}}`Shape.drawAt:` {{cpp:struct}}`geo::Point` {{cpp:func}}`draw` {{cpp:class}}`Shape` {{obj-c:type}}`geo::Point`\n"
    );
    let out = build(&dir.0, settings, &[("a.md", &text)]).await;
    let (last, problems) = last_links(&out);
    assert_eq!(problems, [""; 0]);
    let url = |link: &String| link.split(" -> ").nth(1).unwrap().to_owned();
    let urls: Vec<String> = last.iter().map(url).collect();
    assert_eq!(urls.len(), 7, "{last:?}");
    assert_eq!(urls[5], urls[0]);
    assert_eq!(urls[6], urls[3]);
    // Each is linked from a comment too.
    let all = links(&out.documents[0].0.children);
    let count = |url: &String| {
        all.iter()
            .filter(|l| l.ends_with(&format!("-> {url}")))
            .count()
    };
    for (url, link) in urls.iter().zip(&last) {
        assert!(count(url) > 1, "{link}: {all:#?}");
    }
    let method = all.iter().find(|l| l.starts_with("-[Shape drawAt:]"));
    assert_eq!(method.map(url).as_ref(), Some(&urls[2]), "{all:#?}");
}

#[test]
fn an_obj_cpp_header_with_one_kind() {
    let files = [
        ("a.h", "namespace n { int f(); }\n"),
        (
            "b.h",
            "#import <Foundation/Foundation.h>\n@interface B : NSObject\n@end\n",
        ),
        ("c.h", "/// \\file\n/// Empty.\n"),
        // All of it is elsewhere in the end.
        (
            "d.h",
            "#import \"b.h\"\nint d();\n@interface B ()\n- (void)more;\n@end\n",
        ),
        ("e.h", "namespace n { int g(); }\n@protocol P\n@end\n"),
    ];
    let (_dir, _, found) = mixed("obj-cpp-one", &files);
    assert_eq!(messages(&found), [""; 0]);
    assert_eq!(
        headers(&found),
        [
            "cpp a.h",
            "obj-c b.h",
            "cpp c.h",
            "obj-c c.h",
            "cpp d.h",
            "cpp e.h",
            "obj-c e.h"
        ]
    );
}

/// A comment elsewhere may name an item of either.
#[test]
fn comments_that_name_items_of_both() {
    let header = "\
#import <Foundation/Foundation.h>
namespace geo {
struct Shape { void draw(); };
void only();
}
@interface Shape : NSObject
- (void)draw;
- (void)drawAt:(int)x;
@property int size;
@end
void free_one();
/** \\class Shape
 * The class. */
/** \\struct geo::Shape
 * The struct. */
/** \\fn -[Shape drawAt:]
 * At. */
/** \\fn geo::Shape::draw
 * In C++. */
/** \\fn Shape::draw
 * In Objective-C. */
/** \\property Shape::size
 * How large. */
/** \\fn void free_one()
 * Free. */
/** \\fn only
 * Only. */
/** \\fn nowhere
 * Lost. */
";
    let (_dir, _, found) = mixed("obj-cpp-naming", &[("a.h", header)]);
    let problems = messages(&found);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("nowhere"), "{problems:?}");
    let docs = |part: usize, path: &str| {
        let docs = find(&found.items[part..=part], path).docs.clone();
        docs.unwrap_or_default()
    };
    assert_eq!(docs(1, "Shape"), "The class.");
    assert_eq!(docs(0, "geo::Shape"), "The struct.");
    assert_eq!(docs(1, "Shape::drawAt:"), "At.");
    assert_eq!(docs(0, "geo::Shape::draw"), "In C++.");
    assert_eq!(docs(1, "Shape::draw"), "In Objective-C.");
    assert_eq!(docs(1, "Shape::size"), "How large.");
    assert_eq!(docs(0, "free_one"), "Free.");
    assert_eq!(docs(0, "geo::only"), "Only.");
}

/// The arguments of both languages, Objective-C's last.
#[test]
fn obj_cpp_args() {
    let header = "#if __cplusplus >= 202002L && WHICH == 3 && CPP && __has_feature(objc_arc)\nint right();\n#endif\n";
    let dir = Headers::new("obj-cpp-args", &[("a.mmh", header)]);
    let found = dir.extract(json!({
        "paths": [{"path": "a.mmh", "language": "obj-cpp"}],
        "args": ["-DWHICH=1"],
        "cpp_args": ["-UWHICH", "-DWHICH=2", "-DCPP=1"],
        "obj_c_args": ["-UWHICH", "-DWHICH=3"],
        "c_args": ["-DWHICH=4"],
    }));
    assert_eq!(messages(&found), [""; 0]);
    find(&found.items, "right");
}

#[test]
fn obj_cpp_without_apples_headers() {
    let header = "\
#import <UIKit/UIKit.h>
namespace kit {
/// Makes one.
UIColor *make(UIView *view, NSString *name) NS_SWIFT_NAME(f(a:b:));
}
@interface View : UIView
@property (nonatomic, weak) id<UITableViewDelegate> delegate;
- (kit::Missing)color DEPRECATED_MSG_ATTRIBUTE(\"No.\");
@end
typedef NS_OPTIONS(NSUInteger, Edge) { EdgeTop = 1 << 0 };
int old(void) __deprecated_msg(\"Older.\");
";
    let dir = Headers::new("obj-cpp-without", &[("a.h", header)]);
    let found = dir.extract(json!({"paths": ["a.h"], "extensions": {"h": "obj-cpp"}}));
    let problems = messages(&found);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].starts_with("not found: <UIKit/UIKit.h>: "));
    let cpp = |path: &str| Lang::Cpp.signature(find(&found.items[..1], path));
    assert_eq!(
        cpp("kit::make"),
        "UIColor *make(UIView *view, NSString *name)"
    );
    assert_eq!(cpp("Edge"), "typedef NS_OPTIONS(NSUInteger, Edge)");
    assert_eq!(cpp("Edge::EdgeTop"), "EdgeTop = 1 << 0");
    let old = find(&found.items, "old");
    assert_eq!(old.deprecated.as_deref(), Some("Older."));
    let color = find(&found.items, "View::color");
    assert_eq!(Lang::ObjC.signature(color), "- (kit::Missing)color");
    assert_eq!(color.deprecated.as_deref(), Some("No."));
    for item in found.items.iter().flat_map(Item::walk) {
        assert_eq!(item.ty, None, "{}", item.name());
    }
}

/// One read as C++ gives the same hint as one read as C.
#[test]
fn a_cpp_header_with_a_class_says_so() {
    let class = "namespace n {}\n@interface A\n@end\n";
    let dir = Headers::new("obj-cpp-in-cpp", &[("a.hpp", class)]);
    let found = dir.extract(json!({"paths": ["a.hpp"]}));
    let problems = messages(&found);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(
        problems[0].starts_with("a.hpp: read as C++, "),
        "{problems:?}"
    );
    assert!(
        problems[0].contains("`extensions = { hpp = \"obj-cpp\" }`"),
        "{problems:?}"
    );
}

/// What C++ has that looks like a macro, or is written like one.
#[test]
fn cpp_signatures_keep_what_is_theirs() {
    let header = "\
#import <Foundation/Foundation.h>
struct MY_BASE {}; struct IUNKNOWN {}; struct A1 {};
namespace STL { typedef unsigned char BYTE_T; struct VEC {}; }
class Listener : public IUNKNOWN, public MY_BASE {};
struct Two : A1, MY_BASE {};
class Four final : public MY_BASE {};
struct Three : public STL::VEC {};
enum class Way : STL::BYTE_T { Up };
struct Ops {
  ~Ops() NS_SWIFT_NAME(d());
  bool operator==(const Ops &other) const NS_SWIFT_NAME(eq(_:));
  Ops *operator->() NS_SWIFT_NAME(to());
  explicit operator bool() const NS_SWIFT_NAME(b());
  int bits : 3 NS_SWIFT_NAME(c);
  int *p;
};
void quoted(char c = '\"', int n = 1'000) NS_SWIFT_NAME(q());
extern Ops *v;
template <int N> struct Num {};
@interface Shape : NSObject
- (void)a:(Num<sizeof(v->p)>)x with:(int)y;
@end
";
    let (_dir, _, found) = mixed("obj-cpp-signatures", &[("a.h", header)]);
    assert_eq!(messages(&found), [""; 0]);
    let cpp = |path: &str| Lang::Cpp.signature(find(&found.items[..1], path));
    assert_eq!(
        cpp("Listener"),
        "class Listener : public IUNKNOWN, public MY_BASE"
    );
    assert_eq!(cpp("Two"), "struct Two : A1, MY_BASE");
    assert_eq!(cpp("Four"), "class Four final : public MY_BASE");
    assert_eq!(cpp("Three"), "struct Three : public STL::VEC");
    assert_eq!(cpp("Way"), "enum class Way : STL::BYTE_T");
    assert_eq!(linked_in(find(&found.items, "Listener")).len(), 2);
    assert_eq!(cpp("Ops::~Ops"), "~Ops()");
    assert_eq!(
        cpp("Ops::operator=="),
        "bool operator==(const Ops &other) const"
    );
    assert_eq!(cpp("Ops::operator->"), "Ops *operator->()");
    assert_eq!(cpp("Ops::operator bool"), "explicit operator bool() const");
    assert_eq!(cpp("Ops::bits"), "int bits : 3");
    assert_eq!(cpp("quoted"), "void quoted(char c = '\"', int n = 1'000)");
    let method = find(&found.items, "Shape::a:with:");
    assert_eq!(
        Lang::ObjC.signature(method),
        "- (void)a:(Num<sizeof(v->p)>)x with:(int)y"
    );
}

/// libclang 10 does not give the whole of such a declaration.
#[test]
fn conditions_are_no_macros() {
    for text in [
        "auto pick(T t) -> MY_TYPE",
        "void pick(T t) requires MY_CONCEPT<T>",
        "auto pick(T t) -> decltype(t) requires MY_CONCEPT<T>",
    ] {
        let mut signature = lsdocs_apidoc::Signature {
            text: Some(text.to_owned()),
            ..lsdocs_apidoc::Signature::default()
        };
        crate::obj_c::without_macros(&mut signature, "pick", false);
        assert_eq!(signature.text.as_deref(), Some(text));
    }
}

/// In C++, Apple's macro makes a type and an enum without a name.
#[test]
fn options_as_apple_has_them_in_cpp() {
    let kit = "\
#pragma GCC system_header
#define KIT_OPTIONS(_type, _name) _type _name; enum __attribute__((flag_enum)) : _name
#define KIT_OLDER(_type, _name) _type _name; enum : _type
";
    let header = "\
#import <Foundation/Foundation.h>
#include <kit.h>
/// The edges.
typedef KIT_OPTIONS(NSUInteger, Edge) {
  /// Above.
  EdgeTop = 1 << 0,
  EdgeLeft = 1 << 1
};
namespace n {
/// Older ones.
typedef KIT_OLDER(NSUInteger, Old) { OldOne };
}
enum { Loose };
/// Takes some.
void take(Edge edges);
";
    let files = [("a.h", header), ("sdk/kit.h", kit)];
    let (_dir, _, found) = mixed("obj-cpp-options", &files);
    assert_eq!(messages(&found), [""; 0]);
    let items = found.items[0].members.iter().flat_map(Item::walk);
    let paths: Vec<String> = items.map(|i| i.path.join("::")).collect();
    let expected = [
        "Edge",
        "Edge::EdgeTop",
        "Edge::EdgeLeft",
        "n",
        "n::Old",
        "n::Old::OldOne",
        "Loose",
        "take",
    ];
    assert_eq!(paths, expected);
    let edge = find(&found.items, "Edge");
    assert_eq!(edge.kind, ItemKind::Enum);
    assert_eq!(edge.docs.as_deref(), Some("The edges."));
    assert_eq!(
        Lang::Cpp.signature(edge),
        "typedef KIT_OPTIONS(NSUInteger, Edge)"
    );
    let old = find(&found.items, "n::Old");
    assert_eq!(old.docs.as_deref(), Some("Older ones."));
    let top = find(&found.items, "Edge::EdgeTop");
    assert_eq!(top.docs.as_deref(), Some("Above."));
}

#[tokio::test]
async fn links_from_overloads() {
    let header = "\
#import <Foundation/Foundation.h>
@interface Shape : NSObject
- (void)draw;
@end
@interface Shape (Area)
@end
/// See -[Shape draw].
void f(int);
/// See \\ref Shape(Area).
void f(char);
";
    let (dir, settings, _) = mixed("obj-cpp-overloads", &[("a.h", header)]);
    let page = format!("{ALL}```{{cpp:auto-function}} f\n```\n");
    let out = build(&dir.0, settings, &[("a.md", &page)]).await;
    let all = links(&out.documents[0].0.children);
    for link in [
        "-[Shape draw] -> #obj-c.Shape.draw",
        "Shape(Area) -> #obj-c.Shape(Area)",
    ] {
        let count = all.iter().filter(|l| *l == link).count();
        assert!(count > 0, "{link}: {all:#?}");
    }
}

/// A class that a macro of a header that is not there exports.
#[test]
fn exported_classes_without_the_header() {
    let header = "\
#import <UIKit/UIKit.h>
GEO_EXPORT int before();
class GEO_EXPORT Shape { public: void draw(); };
struct GEO_EXPORT Point { int x; };
OTHER_EXTERN int count;
";
    let dir = Headers::new("obj-cpp-exports", &[("a.h", header)]);
    let found = dir.extract(json!({"paths": ["a.h"], "extensions": {"h": "obj-cpp"}}));
    for path in ["before", "Shape", "Shape::draw", "Point::x", "count"] {
        find(&found.items, path);
    }
}

/// A comment in a class names what is there before what is outside.
#[test]
fn comments_in_a_class_name_its_own() {
    let header = "\
#import <Foundation/Foundation.h>
void draw(int);
extern int size;
extern int only;
@interface Shape : NSObject
/** \\fn draw
 * Draws. */
- (int)other;
- (void)draw;
@property int size;
@end
/** \\property size
 * How large. */
/** \\var only
 * One. */
";
    let (_dir, _, found) = mixed("obj-cpp-in-class", &[("a.h", header)]);
    assert_eq!(messages(&found), [""; 0]);
    let docs = |part: usize, path: &str| find(&found.items[part..=part], path).docs.clone();
    assert_eq!(docs(1, "Shape::draw").as_deref(), Some("Draws."));
    assert_eq!(docs(0, "draw"), None);
    assert_eq!(docs(1, "Shape::size").as_deref(), Some("How large."));
    assert_eq!(docs(0, "size"), None);
    assert_eq!(docs(0, "only").as_deref(), Some("One."));
}

/// Two of one name, of which one is empty in the end.
#[test]
fn headers_of_one_name() {
    let extension = "#import \"../x/a.h\"\n@interface B ()\n- (void)more;\n@end\n";
    let files = [
        (
            "x/a.h",
            "#import <Foundation/Foundation.h>\nint f();\n@interface B : NSObject\n@end\n",
        ),
        ("y/a.h", extension),
    ];
    let (_dir, _, found) = mixed("obj-cpp-one-name", &files);
    let file = |i: &Item| i.location.as_ref().unwrap().file.clone();
    let files: Vec<String> = found.items.iter().map(file).collect();
    assert_eq!(files, ["x/a.h", "x/a.h", "y/a.h"]);
}

#[test]
fn hints_that_can_be_pasted() {
    let class = "namespace n {}\n@interface A\n@end\n";
    let dir = Headers::new("obj-cpp-hints", &[("a.h++", class), ("plain", class)]);
    let found = dir.extract(json!({
        "paths": ["a.h++", {"path": "plain", "language": "cpp"}],
    }));
    let problems = messages(&found);
    assert_eq!(problems.len(), 2, "{problems:?}");
    assert!(problems[0].ends_with(": set the `language` of the entry in `paths` to `obj-cpp`"));
    assert!(
        problems[1].contains("`extensions = { \"h++\" = \"obj-cpp\" }`"),
        "{problems:?}"
    );
}

/// The standard that `.h` headers are read by is not that of C++.
#[test]
fn the_standard_of_c_is_not_that_of_obj_cpp() {
    let dir = Headers::new("obj-cpp-std", &[("a.hh", "namespace n { int f(); }\n")]);
    for (std, is_known) in [("-std=gnu11", true), ("-std=c++17", false)] {
        let found = dir.extract(json!({
            "paths": ["a.hh"],
            "extensions": {"hh": "obj-cpp"},
            "obj_c_args": [std],
        }));
        assert_eq!(messages(&found), [""; 0], "{std}: {is_known}");
        find(&found.items, "n::f");
    }
}

#[test]
fn deprecated_templates() {
    let header = "\
template <class T> struct [[deprecated(\"Use b.\")]] a {};
template <class T> struct [[deprecated]] b { [[deprecated(\"Own.\")]] int x; };
template <class T> struct c { [[deprecated(\"Own.\")]] int x; };
template <class T> [[deprecated(\"Not f.\")]] void f(T t);
";
    let (_dir, _, found) = mixed("obj-cpp-deprecated", &[("a.h", header)]);
    let why = |path: &str| find(&found.items, path).deprecated.clone();
    assert_eq!(why("a").as_deref(), Some("Use b."));
    assert_eq!(why("b").as_deref(), Some(""));
    assert_eq!(why("c"), None);
    assert_eq!(why("c::x").as_deref(), Some("Own."));
    assert_eq!(why("f").as_deref(), Some("Not f."));
}

/// A role of one of the languages finds what is of its kind in the others.
#[tokio::test]
async fn roles_across_languages() {
    let header = "\
#import <objc/NSObject.h>
struct Glob {};
class Ball {};
union Both { int a; };
enum class Color { red };
enum Size { small };
typedef int Number;
namespace geo { struct Point {}; void draw(); }
/** S. */
@interface Shape
@property int side;
- (void)grow;
@end
/** D. */
@protocol Drawn
@end
/** A. */
@interface Shape (Area)
@end
";
    let dir = Headers::new("roles-across", &[("a.hh", header)]);
    let settings = json!({"paths": ["a.hh"], "extensions": {"hh": "obj-cpp"}});
    let roles = "{obj-c:struct}`Glob` {obj-c:struct}`geo::Point` {obj-c:class}`Ball` \
        {obj-c:union}`Both` {obj-c:enum}`Color` {obj-c:enum}`Size` {obj-c:enumerator}`Color::red` \
        {obj-c:type}`Number` {obj-c:type}`Glob` {obj-c:type}`Color` {obj-c:func}`geo::draw` \
        {obj-c:member}`Both::a` {cpp:class}`Shape` {cpp:type}`Shape` {cpp:type}`Drawn`\n";
    let page = format!(
        "```{{cpp:auto-header}} a.hh\n```\n\n```{{obj-c:auto-header}} a.hh\n```\n\n```{{cpp:auto-namespace}} geo\n```\n\n{roles}"
    );
    let run = build(&dir.0, settings, &[("a.md", &page)]).await;
    let last = run.documents[0].0.children.last().unwrap();
    let open: Vec<&str> = last
        .descendants()
        .filter_map(|n| match n {
            Node::PendingReference(r) => Some(r.target.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(open, [""; 0]);
    assert_eq!(links(std::slice::from_ref(last)).len(), 15);
}

/// Nor does a name that says it is a method find a C++ one.
#[tokio::test]
async fn methods_are_of_their_language() {
    let header = "\
#import <objc/NSObject.h>
namespace geo { struct Shape { void only(); }; }
struct Ball { void roll(); };
/** S. */
@interface Shape
@property int side;
+ (void)only;
@end
";
    let dir = Headers::new("methods-across", &[("a.hh", header)]);
    let settings = json!({"paths": ["a.hh"], "extensions": {"hh": "obj-cpp"}});
    let page = "```{cpp:auto-header} a.hh\n```\n\n```{obj-c:auto-header} a.hh\n```\n\n\
        ```{cpp:auto-namespace} geo\n```\n\n{obj-c:meth}`-[Shape only]` \
        {obj-c:meth}`-[Ball roll]` {obj-c:meth}`-[Shape side]`\n";
    let run = build(&dir.0, settings, &[("a.md", page)]).await;
    let last = run.documents[0].0.children.last().unwrap();
    assert_eq!(
        links(std::slice::from_ref(last)),
        ["-[Shape side] -> #obj-c.Shape.side"]
    );
    let missing: Vec<&str> = run.documents[0]
        .1
        .iter()
        .filter(|d| d.code.as_deref() == Some("missing-reference"))
        .map(|d| d.message.as_str())
        .collect();
    assert_eq!(missing, ["no target for `obj-c:meth` `-[Shape only]`"]);
}
