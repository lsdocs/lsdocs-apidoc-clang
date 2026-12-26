//! Objective-C headers.

use super::signature_links::linked_in;
use super::*;

const OBJ_C: &str = "obj-c";

/// What the framework says of the headers, joined.
fn messages(found: &Extracted) -> Vec<&str> {
    found
        .diagnostics
        .iter()
        .map(|d| d.message.as_str())
        .collect()
}

#[test]
fn obj_c_headers_by_settings() {
    let class = "@interface A\n@end\n";
    let dir = Headers::new(
        "obj-c-settings",
        &[
            ("inc/a.h", class),
            ("inc/c/b.h", "int b(void);\n"),
            ("m.objh", class),
        ],
    );
    let found = dir.extract(json!({
        "paths": ["inc", {"path": "inc/c", "language": "c"}, {"path": "m.objh", "language": "obj-c"}],
        "extensions": {"h": "obj-c"},
    }));
    assert_eq!(messages(&found), [""; 0]);
    assert_eq!(domain_of(&found, "a.h"), OBJ_C);
    assert_eq!(domain_of(&found, "b.h"), "c");
    assert_eq!(domain_of(&found, "m.objh"), OBJ_C);

    for options in [
        json!({"paths": [{"path": "inc", "language": "objc"}]}),
        json!({"paths": ["inc"], "extensions": {"h": "objc"}}),
    ] {
        let error = Clang
            .extract(&options, &dir.0, &Run::detached())
            .unwrap_err();
        assert!(error.contains("`c`, `cpp` or `obj-c`"), "{error}");
        assert!(error.contains("not `objc`"), "{error}");
    }
}

#[test]
fn obj_c_args_come_last() {
    let dir = Headers::new(
        "obj-c-args",
        &[(
            "a.h",
            "#if WHICH == 2 && __has_feature(objc_arc) && __has_feature(blocks)\nint right(void);\n#endif\n",
        )],
    );
    let found = dir.extract(json!({
        "paths": [{"path": "a.h", "language": "obj-c"}],
        "args": ["-DWHICH=1"],
        "obj_c_args": ["-UWHICH", "-DWHICH=2"],
        "c_args": ["-UWHICH"],
    }));
    assert_eq!(messages(&found), [""; 0]);
    find(&found.items, "right");
}

/// clang gives up after 20 errors, if it is let.
#[test]
fn errors_do_not_end_a_header() {
    let lines: String = (0..25)
        .map(|i| format!("missing{i} f{i}(void);\n"))
        .collect();
    let dir = Headers::new(
        "many-errors",
        &[("a.h", &format!("{lines}int last(void);\n"))],
    );
    let found = dir.extract(json!({"paths": ["a.h"]}));
    assert_eq!(found.diagnostics.len(), 25);
    find(&found.items, "last");
}

#[test]
fn a_c_header_with_a_class_says_so() {
    let class = "#pragma once\n@interface A\n- (void)f;\n- (missing)g;\n@end\n";
    let guarded = "/*\n@interface In a comment\n*/\n#ifdef __OBJC__\n@interface B\n@end\n#endif\nint c(void);\n";
    let dir = Headers::new(
        "obj-c-in-c",
        &[
            ("a.h", class),
            ("b.h", "@protocol P\n@end\n"),
            ("c.h", guarded),
        ],
    );
    let found = dir.extract(json!({"paths": ["a.h", "b.h", "c.h"]}));
    let messages = messages(&found);
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(messages[0].starts_with("a.h, b.h: "), "{messages:?}");
    assert!(
        messages[0].contains("`extensions = { h = \"obj-c\" }`"),
        "{messages:?}"
    );
}

/// What Foundation declares, for headers that are complete with it.
const FOUNDATION: &str = "\
#pragma GCC system_header
typedef signed char BOOL;
typedef long NSInteger;
typedef unsigned long NSUInteger;
typedef struct { double x; } CGRect;
#define NS_ENUM(_type, _name) enum _name : _type _name; enum _name : _type
#define NS_DESIGNATED_INITIALIZER __attribute__((objc_designated_initializer))
#define NS_SWIFT_NAME(_name) __attribute__((swift_name(#_name)))
#define NS_CLASS_AVAILABLE_IOS(_v) __attribute__((visibility(\"default\")))
#define API_AVAILABLE(...)
#define FOUNDATION_EXPORT extern
#define NS_NOESCAPE __attribute__((noescape))
@protocol NSObject
@end
@protocol NSCopying
@end
__attribute__((objc_root_class)) @interface NSObject <NSObject>
- (instancetype)init;
@end
@interface NSString : NSObject
@end
";

const SHAPE: &str = "\
#import <Foundation/Foundation.h>
@class Other;
@protocol Later;

/// What can be drawn.
@protocol Drawable <NSObject>
/// Draws it.
- (void)drawIn:(CGRect)rect;
@optional
- (void)erase;
@property (readonly) int depth;
@required
+ (instancetype)make;
@end

/// A shape.
@interface Shape<__covariant T : id> : NSObject <Drawable> {
  int before;
@public
  /// The sides.
  int sides;
@private
  int secret, other;
}
/// Its name.
@property (nonatomic, copy, readonly, getter=isNamed) NSString *name;
@property int size;
/// Makes one.
+ (nullable instancetype)shapeWithSides:(NSUInteger)sides color:(NSString *)color;
- (instancetype)init NS_DESIGNATED_INITIALIZER;
/// The size, written out.
- (int)size;
- (int)count;
+ (int)count;
@end

/// Which side.
typedef NS_ENUM(NSInteger, Side) {
  /// The left one.
  SideLeft,
  SideRight
};
FOUNDATION_EXPORT NSString *const ShapeName;
/// Draws a shape.
void ShapeDraw(Shape *shape, Side side);
";

/// The headers `files`, found by `obj_c_args` where they include
/// Foundation, and what is extracted of `a.h`.
fn read(name: &str, files: &[(&str, &str)]) -> (Headers, Extracted) {
    let system = [("sdk/Foundation/Foundation.h", FOUNDATION)];
    let dir = Headers::new(name, &[files, &system].concat());
    let found = dir.extract(settings(&dir));
    (dir, found)
}

fn settings(dir: &Headers) -> Value {
    json!({
        "paths": ["a.h"],
        "extensions": {"h": "obj-c"},
        "obj_c_args": [format!("-isystem{}", dir.0.join("sdk").display())],
    })
}

/// The members of `item`: construct, or else kind, and name.
fn members(item: &Item) -> Vec<String> {
    let of = |i: &Item| {
        let construct = i.construct.clone();
        let construct = construct.unwrap_or_else(|| format!("{:?}", i.kind).to_lowercase());
        format!("{construct} {}", i.name())
    };
    item.members.iter().map(of).collect()
}

#[test]
fn classes_and_protocols() {
    let (_dir, found) = read("obj-c-classes", &[("a.h", SHAPE)]);
    assert_eq!(messages(&found), [""; 0]);
    let header = &found.items[0];
    assert_eq!(
        members(header),
        [
            "protocol Drawable",
            "class Shape",
            "enum Side",
            "variable ShapeName",
            "function ShapeDraw"
        ]
    );
    let shape = find(&found.items, "Shape");
    assert_eq!(shape.kind, ItemKind::Class);
    assert_eq!(shape.docs.as_deref(), Some("A shape."));
    assert_eq!(shape.bases, ["NSObject", "Drawable"]);
    assert_eq!(shape.location.as_ref().unwrap().line, Some(17));
    assert_eq!(
        members(shape),
        [
            "ivar before",
            "ivar sides",
            "ivar secret",
            "ivar other",
            "property name",
            "property size",
            "class-method shapeWithSides:color:",
            "method init",
            "method size",
            "method count",
            "class-method count",
        ]
    );
    let method = &shape.members[6];
    assert_eq!(method.kind, ItemKind::Function);
    assert_eq!(method.path, ["Shape", "shapeWithSides:color:"]);
    assert_eq!(method.docs.as_deref(), Some("Makes one."));
    let drawable = find(&found.items, "Drawable");
    assert_eq!(drawable.kind, ItemKind::Interface);
    assert_eq!(drawable.bases, ["NSObject"]);
    assert_eq!(
        members(drawable),
        [
            "method drawIn:",
            "method erase",
            "property depth",
            "class-method make"
        ]
    );
    let side = find(&found.items, "Side");
    assert_eq!(side.docs.as_deref(), Some("Which side."));
    assert_eq!(members(side), ["variant SideLeft", "variant SideRight"]);
    let left = &side.members[0];
    assert_eq!(left.docs.as_deref(), Some("The left one."));
}

#[test]
fn instance_variables() {
    let (_dir, found) = read("obj-c-ivars", &[("a.h", SHAPE)]);
    let shape = find(&found.items, "Shape");
    let ivars = shape.members[..4].iter();
    let seen: Vec<_> = ivars.map(|i| (i.name(), i.visibility)).collect();
    assert_eq!(
        seen,
        [
            ("before", Visibility::Protected),
            ("sides", Visibility::Public),
            ("secret", Visibility::Private),
            ("other", Visibility::Private),
        ]
    );
    assert_eq!(shape.members[1].docs.as_deref(), Some("The sides."));
}

/// Those of a property are clang's, unless they are written.
#[test]
fn accessors() {
    let header = "\
#import <Foundation/Foundation.h>
@interface A : NSObject
@property (getter=isOn, setter=turn:) BOOL on;
@property int a, b;
@property (class) int c;
/// Written.
- (void)setA:(int)a;
@end
@protocol P
@property int p;
@end
";
    let (_dir, found) = read("obj-c-accessors", &[("a.h", header)]);
    assert_eq!(messages(&found), [""; 0]);
    assert_eq!(
        members(find(&found.items, "A")),
        [
            "property on",
            "property a",
            "property b",
            "property c",
            "method setA:"
        ]
    );
    assert_eq!(members(find(&found.items, "P")), ["property p"]);
}

const EVERYTHING: &str =
    "```{obj-c:auto-header} a.h\n```\n\n{c:func}`ShapeDraw` {c:enumerator}`Side.SideLeft`\n";

#[tokio::test]
async fn c_in_an_obj_c_header() {
    let (dir, _) = read("obj-c-and-c", &[("a.h", SHAPE)]);
    let out = build(&dir.0, settings(&dir), &[("a.md", EVERYTHING)]).await;
    let targets = targets(&out);
    for target in [
        "obj-c function ShapeDraw -> a.md#obj-c.ShapeDraw",
        "c function ShapeDraw -> a.md#obj-c.ShapeDraw",
        "obj-c enum Side -> a.md#obj-c.Side",
        "c enum Side -> a.md#obj-c.Side",
        "c enumerator Side.SideLeft -> a.md#obj-c.Side.SideLeft",
        "obj-c class Shape -> a.md#obj-c.Shape",
    ] {
        assert!(
            targets.contains(&target.to_owned()),
            "{target}: {targets:#?}"
        );
    }
    let of_c = targets.iter().filter(|t| t.starts_with("c "));
    assert!(of_c.clone().all(|t| !t.contains("Shape.")), "{targets:#?}");
    assert!(!of_c.clone().any(|t| t.contains(" Shape ")), "{targets:#?}");
    assert_eq!(
        links(&out.documents[0].0.children)
            .iter()
            .rev()
            .take(2)
            .collect::<Vec<_>>(),
        [
            "Side.SideLeft -> #obj-c.Side.SideLeft",
            "ShapeDraw() -> #obj-c.ShapeDraw"
        ]
    );
}

fn signature(items: &[Item], path: &str) -> String {
    sig(Lang::ObjC, items, path)
}

#[test]
fn signatures() {
    let (_dir, found) = read("obj-c-signatures", &[("a.h", SHAPE)]);
    let signature = |path: &str| signature(&found.items, path);
    assert_eq!(
        signature("Shape"),
        "@interface Shape<__covariant T : id> : NSObject <Drawable>"
    );
    assert_eq!(signature("Drawable"), "@protocol Drawable <NSObject>");
    assert_eq!(
        signature("Shape::shapeWithSides:color:"),
        "+ (nullable instancetype)shapeWithSides:(NSUInteger)sides color:(NSString *)color"
    );
    assert_eq!(signature("Shape::init"), "- (instancetype)init");
    assert_eq!(
        signature("Shape::name"),
        "@property (nonatomic, copy, readonly, getter=isNamed) NSString *name"
    );
    assert_eq!(signature("Shape::sides"), "int sides");
    assert_eq!(signature("Side"), "typedef NS_ENUM(NSInteger, Side)");
    assert_eq!(signature("Side::SideLeft"), "SideLeft");
    assert_eq!(
        signature("ShapeName"),
        "FOUNDATION_EXPORT NSString *const ShapeName"
    );
    let method = find(&found.items, "Shape::shapeWithSides:color:");
    let params = &method.signature.as_ref().unwrap().params;
    let params: Vec<_> = params
        .iter()
        .map(|p| (p.name.as_str(), p.ty.as_deref().unwrap()))
        .collect();
    assert_eq!(params, [("sides", "NSUInteger"), ("color", "NSString *")]);
}

#[test]
fn optional_members() {
    let (_dir, found) = read("obj-c-optional", &[("a.h", SHAPE)]);
    let signature = |path: &str| signature(&found.items, path);
    assert_eq!(signature("Drawable::erase"), "@optional\n- (void)erase");
    assert_eq!(
        signature("Drawable::depth"),
        "@optional\n@property (readonly) int depth"
    );
    assert_eq!(
        signature("Drawable::drawIn:"),
        "- (void)drawIn:(CGRect)rect"
    );
    assert_eq!(signature("Drawable::make"), "+ (instancetype)make");
}

#[test]
fn macros_around_declarations() {
    let header = "\
#import <Foundation/Foundation.h>
NS_CLASS_AVAILABLE_IOS(2_0) @interface A : NSObject
@property (nonatomic) NSString *name NS_SWIFT_NAME(title) API_AVAILABLE(ios(13.0), macos(10.15));
@property (copy) void (^done)(BOOL ok, int (^more)(int)) API_AVAILABLE(ios(13.0));
@property (copy) NSString *(^make)(void);
@property int *first, second NS_SWIFT_NAME(two);
@property int plain API_AVAILABLE(ios(13.0));
- (NSString *)textIn:(CGRect)r // where
    at:(int)n NS_SWIFT_NAME(text(in:at:)) API_AVAILABLE(ios(13.0), macos(10.15));
- (void)log:(NSString *)format, ... __attribute__((format(printf, 1, 2)));
- (void)each:(void (NS_NOESCAPE ^)(int i, BOOL *stop))block;
- (void)use:(int) __attribute__((unused)) n;
@end
";
    let (_dir, found) = read("obj-c-macros", &[("a.h", header)]);
    assert_eq!(messages(&found), [""; 0]);
    let shown: Vec<String> = find(&found.items, "A")
        .walk()
        .iter()
        .map(|i| Lang::ObjC.signature(i))
        .collect();
    assert_eq!(
        shown,
        [
            "@interface A : NSObject",
            "@property (nonatomic) NSString *name",
            "@property (copy) void (^done)(BOOL ok, int (^more)(int))",
            "@property (copy) NSString *(^make)(void)",
            "@property int *first",
            "@property int second",
            "@property int plain",
            "- (NSString *)textIn:(CGRect)r at:(int)n",
            "- (void)log:(NSString *)format, ...",
            "- (void)each:(void (NS_NOESCAPE ^)(int i, BOOL *stop))block",
            "- (void)use:(int) __attribute__((unused)) n",
        ]
    );
}

#[test]
fn odd_selectors() {
    let header = "\
#import <Foundation/Foundation.h>
@interface A : NSObject
- (NSString *)URL;
- (NSString *)URL:(NSString *)HTML;
- (void):(int)a :(int)b;
- (void)add:(int)a :(int)b;
- untyped;
- with:x and:(int)y;
- (void)class:(int)in for:(int)out;
@end
";
    let (_dir, found) = read("obj-c-odd", &[("a.h", header)]);
    let shown: Vec<(String, String)> = find(&found.items, "A")
        .members
        .iter()
        .map(|i| (i.name().to_owned(), Lang::ObjC.signature(i)))
        .collect();
    let shown: Vec<(&str, &str)> = shown.iter().map(|(a, b)| (&**a, &**b)).collect();
    assert_eq!(
        shown,
        [
            ("URL", "- (NSString *)URL"),
            ("URL:", "- (NSString *)URL:(NSString *)HTML"),
            ("::", "- (void):(int)a :(int)b"),
            ("add::", "- (void)add:(int)a :(int)b"),
            ("untyped", "- untyped"),
            ("with:and:", "- with:x and:(int)y"),
            ("class:for:", "- (void)class:(int)in for:(int)out"),
        ]
    );
}

/// One part of the selector on each line, the colons below each other.
#[test]
fn long_methods() {
    let header = "\
#import <Foundation/Foundation.h>
@interface A : NSObject
- (instancetype)initWithTheVeryLongNameOfIt:(NSString *)name size:(int)size andTheOtherThingItNeeds:(NSString *)thing;
- (instancetype)aSelectorWithoutAnyOtherPartsWhoseOnlyParameterMakesItLongerThanThat:(NSString *)parameter;
@end
";
    let (_dir, found) = read("obj-c-long", &[("a.h", header)]);
    let class = find(&found.items, "A");
    assert_eq!(
        Lang::ObjC.signature(&class.members[0]),
        "\
- (instancetype)initWithTheVeryLongNameOfIt:(NSString *)name
                                       size:(int)size
                    andTheOtherThingItNeeds:(NSString *)thing"
    );
    let one = Lang::ObjC.signature(&class.members[1]);
    assert_eq!(one.lines().count(), 1, "{one}");
    let linked = linked_in(&class.members[0]);
    let string = "NSString -> NSString (type)";
    assert_eq!(linked, [string, string]);
}

#[test]
fn types_in_obj_c_signatures() {
    let header = "\
#import <Foundation/Foundation.h>
typedef int Key;
@protocol P
@end
@interface A : NSObject <P>
@end
@interface B<T : A *> : A <P, NSCopying>
@property (copy) A *(^make)(Key key, id<P> p);
- (A *)of:(T)t with:(id<P>)p key:(Key)key;
+ (instancetype)new;
@end
void f(A *a, id<P> p);
";
    let (_dir, found) = read("obj-c-types", &[("a.h", header)]);
    let linked = |path: &str| linked_in(find(&found.items, path));
    let (a, p, key) = ("A -> A (type)", "P -> P (protocol)", "Key -> Key (type)");
    assert_eq!(linked("A"), ["NSObject -> NSObject (type)", p]);
    let copying = "NSCopying -> NSCopying (protocol)";
    assert_eq!(linked("B"), [a, a, p, copying]);
    assert_eq!(linked("B::make"), [a, key, p]);
    assert_eq!(linked("B::of:with:key:"), [a, p, key]);
    assert_eq!(linked("B::new"), [""; 0]);
    assert_eq!(linked("f"), [a, p]);
}
