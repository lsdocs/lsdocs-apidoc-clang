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
template <class T> concept MY_CONCEPT = true;
template <class T> auto pick(T t) -> decltype(t) requires MY_CONCEPT<T>;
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
    assert!(
        cpp("kit::pick").ends_with("requires MY_CONCEPT<T>"),
        "{}",
        cpp("kit::pick")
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
