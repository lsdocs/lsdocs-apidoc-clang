//! Objective-C headers.

use super::signature_links::linked_in;
use super::*;

const OBJ_C: &str = "obj-c";

/// What the framework says of the headers, joined.
pub(super) fn messages(found: &Extracted) -> Vec<&str> {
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
        assert!(
            error.contains("`c`, `cpp`, `obj-c` or `obj-cpp`"),
            "{error}"
        );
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
            (
                "b.h",
                "__attribute__((visibility(\"default\"))) @protocol P\n@end\n",
            ),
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
    let dir = read_with(name, files);
    let found = dir.extract(settings(&dir));
    (dir, found)
}

/// The headers `files`, with Foundation.
pub(super) fn read_with(name: &str, files: &[(&str, &str)]) -> Headers {
    let system = [("sdk/Foundation/Foundation.h", FOUNDATION)];
    Headers::new(name, &[files, &system].concat())
}

pub(super) fn settings(dir: &Headers) -> Value {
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
- (void)log:(NSString *)format, ... __attribute__((format(__NSString__, 1, 2)));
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
    let string = "NSString -> NSString (class)";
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
    let (a, p, key) = ("A -> A (class)", "P -> P (protocol)", "Key -> Key (type)");
    assert_eq!(linked("A"), ["NSObject -> NSObject (class)", p]);
    let copying = "NSCopying -> NSCopying (protocol)";
    assert_eq!(linked("B"), [a, a, p, copying]);
    assert_eq!(linked("B::make"), [a, key, p]);
    assert_eq!(linked("B::of:with:key:"), [a, p, key]);
    assert_eq!(linked("B::new"), [""; 0]);
    assert_eq!(linked("f"), [a, p]);
}

const NAMES: &str = "\
#import <Foundation/Foundation.h>
@protocol Shape
- (void)only;
@end
@interface Shape : NSObject
@property int count;
- (void)drawIn:(CGRect)r at:(int)n;
- (int)count;
+ (int)count;
+ (instancetype)make;
@end
void ShapeDraw(Shape *shape);
";

pub(super) const ALL: &str = "```{obj-c:auto-header} a.h\n```\n\n";

/// The links of the last paragraph of `out`'s first page, and what is wrong
/// with the page.
pub(super) fn last_links(out: &TestRun) -> (Vec<String>, Vec<String>) {
    let (document, own) = (&out.documents[0].0, &out.documents[0].1);
    let last = document.children.last().unwrap();
    let mut texts: Vec<String> = own.iter().map(|d| d.message.clone()).collect();
    texts.extend(out.project_diagnostics.iter().map(|d| d.message.clone()));
    (links(std::slice::from_ref(last)), texts)
}

#[tokio::test]
async fn names_of_methods() {
    let (dir, _) = read("obj-c-names", &[("a.h", NAMES)]);
    let forms = [
        "Shape.drawIn:at:",
        "Shape::drawIn:at:",
        "-[Shape drawIn:at:]",
        "-[Shape(Area) drawIn:at:]",
    ];
    let to = "#obj-c.Shape.drawIn:at:";
    for form in forms {
        for domain in ["obj-c", "obj-cpp"] {
            let md = format!("{ALL}{{{domain}:meth}}`{form}` {{obj-c:meth}}`~{form}`\n");
            let rst = format!(
                ".. obj-c:auto-header:: a.h\n\n:{domain}:meth:`{form}` :obj-c:meth:`~{form}`\n"
            );
            for (page, text) in [("a.md", md), ("a.rst", rst)] {
                let out = build(&dir.0, settings(&dir), &[(page, &text)]).await;
                let expected = [format!("{form} -> {to}"), format!("drawIn:at: -> {to}")];
                assert_eq!(last_links(&out), (expected.to_vec(), vec![]), "{text}");
            }
        }
        for (page, text) in [
            ("a.md", format!("```{{obj-c:auto-method}} {form}\n```\n")),
            ("a.rst", format!(".. obj-c:auto-method:: {form}\n")),
        ] {
            let out = build(&dir.0, settings(&dir), &[(page, &text)]).await;
            assert_eq!(
                targets(&out),
                [format!("obj-c method Shape.drawIn:at: -> {page}{to}")],
                "{text}"
            );
            assert_eq!(last_links(&out).1, [""; 0]);
        }
    }
    // A class method, and a function, whose link has parentheses.
    let text = format!("{ALL}{{obj-c:meth}}`+[Shape make]` {{obj-c:func}}`ShapeDraw`\n");
    let out = build(&dir.0, settings(&dir), &[("a.md", &text)]).await;
    let expected = [
        "+[Shape make] -> #obj-c.Shape.make",
        "ShapeDraw() -> #obj-c.ShapeDraw",
    ];
    assert_eq!(last_links(&out).0, expected);
}

/// Each has an anchor of its own, and a role that finds it.
#[tokio::test]
async fn items_of_one_name() {
    let (dir, _) = read("obj-c-one-name", &[("a.h", NAMES)]);
    let roles = [
        "{obj-c:protocol}`Shape`",
        "{obj-c:class}`Shape`",
        "{obj-c:prop}`Shape.count`",
        "{obj-c:instance-meth}`Shape.count`",
        "{obj-c:class-meth}`Shape.count`",
        "{obj-c:meth}`Shape.count`",
        "{obj-c:meth}`Shape.only`",
    ];
    let text = format!("{ALL}{}\n", roles.join(" "));
    let out = build(&dir.0, settings(&dir), &[("a.md", &text)]).await;
    let (found, problems) = last_links(&out);
    assert_eq!(problems, [""; 0]);
    let mut anchors: Vec<&str> = found
        .iter()
        .map(|l| l.split_once(" -> #").unwrap().1)
        .collect();
    // Of both methods, the one declared first.
    assert_eq!(anchors[5], anchors[3]);
    anchors.remove(5);
    let unique: std::collections::BTreeSet<_> = anchors.iter().collect();
    assert_eq!(unique.len(), 6, "{found:?}");
    let targets = targets(&out);
    for (kind, at) in ["protocol", "class", "property", "method", "class-method"]
        .iter()
        .zip(&anchors)
    {
        let end = format!("a.md#{at}");
        let of = targets.iter().find(|t| t.ends_with(&end));
        let of = of.unwrap_or_else(|| panic!("no {end}: {targets:#?}"));
        assert!(of.starts_with(&format!("obj-c {kind} ")), "{of}");
    }
}

/// The sign says which of two methods is meant.
#[tokio::test]
async fn signs_of_methods() {
    let (dir, _) = read("obj-c-page-signs", &[("a.h", NAMES)]);
    let text = format!(
        "{ALL}{{obj-c:instance-meth}}`Shape.count` {{obj-c:class-meth}}`Shape.count` \
         {{obj-c:meth}}`-[Shape count]` {{obj-c:meth}}`+[Shape count]` \
         {{obj-c:obj}}`~+[Shape count]` {{obj-c:meth}}`+[Shape only]`\n"
    );
    let out = build(&dir.0, settings(&dir), &[("a.md", &text)]).await;
    let (found, _) = last_links(&out);
    let to: Vec<&str> = found
        .iter()
        .map(|l| l.split_once(" -> ").unwrap().1)
        .collect();
    assert_ne!(to[0], to[1]);
    assert_eq!(to[2..], [to[0], to[1], to[1]], "{found:?}");

    for (directive, places) in [
        ("method} -[Shape count]", Ok("method")),
        ("class-method} +[Shape count]", Ok("class-method")),
        (
            "method} +[Shape count]",
            Err("obj-c:auto-method: \"+[Shape count]\" is a class-method, not a method"),
        ),
        (
            "class-method} +[Shape drawIn:at:]",
            Err("obj-c:auto-class-method: no item named \"+[Shape drawIn:at:]\""),
        ),
    ] {
        let text = format!("```{{obj-c:auto-{directive}\n```\n");
        let out = build(&dir.0, settings(&dir), &[("a.md", &text)]).await;
        let placed = targets(&out);
        let problems: Vec<&str> = out.documents[0].1.iter().map(|d| &*d.message).collect();
        match places {
            Ok(kind) => {
                assert_eq!(placed.len(), 1, "{placed:?}");
                assert!(
                    placed[0].starts_with(&format!("obj-c {kind} ")),
                    "{placed:?}"
                );
                assert_eq!(problems, [""; 0], "{directive}");
            }
            Err(problem) => {
                assert_eq!(placed, [""; 0], "{directive}");
                assert_eq!(problems, [problem]);
            }
        }
    }
}

/// All that is wrong with `out`.
fn problems(out: &TestRun) -> Vec<&str> {
    let own = out.documents.iter().flat_map(|(_, own)| own);
    let all = own.chain(&out.project_diagnostics);
    all.map(|d| &*d.message).collect()
}

/// Patterns take the names pages do, and a group has all items of a name.
#[tokio::test]
async fn patterns_of_methods() {
    let (dir, _) = read("obj-c-patterns", &[("a.h", NAMES)]);
    let draw = "method Shape.drawIn:at:";
    let (counts, make) = ("method Shape.count", "class-method Shape.make");
    let class_count = "class-method Shape.count";
    let property = "property Shape.count";
    for (pattern, places) in [
        ("Shape.drawIn:at:", vec![draw]),
        ("Shape::drawIn:at:", vec![draw]),
        ("-[Shape drawIn:at:]", vec![draw]),
        ("+[Shape count]", vec![property, class_count]),
        ("-[Shape count]", vec![property, counts]),
        ("+[Shape *]", vec![property, class_count, make]),
        ("Shape::make", vec![make]),
        ("Shape::count", vec![property, counts, class_count]),
    ] {
        let mut options = settings(&dir);
        options["groups"] = json!({ "g": [pattern] });
        let text = "```{obj-c:auto-group} g\n```\n";
        let out = build(&dir.0, options.clone(), &[("a.md", text)]).await;
        assert_eq!(problems(&out), [""; 0], "{pattern}");
        let mut placed: Vec<String> = targets(&out)
            .iter()
            .map(|t| t.split(" -> ").next().unwrap().replacen("obj-c ", "", 1))
            .collect();
        placed.sort_unstable();
        let mut places = places;
        places.sort_unstable();
        assert_eq!(placed, places, "{pattern}");

        options["groups"] = json!({});
        options["pages"] = json!({"root": "api", "exclude": [pattern]});
        let out = build(&dir.0, options, &[("a.md", "Text.\n")]).await;
        assert_eq!(problems(&out), [""; 0], "{pattern}");
    }
}

/// A class and a protocol of one name are both in the group.
#[tokio::test]
async fn a_group_of_a_class_and_its_protocol() {
    let header = "\
#import <Foundation/Foundation.h>
/// P.
/// \\ingroup g
@protocol Shape
@end
/// C.
/// \\ingroup g
@interface Shape : NSObject
/// \\ingroup counts
- (int)count;
/// \\ingroup counts
+ (int)count;
@end
";
    let (dir, _) = read("obj-c-both-grouped", &[("a.h", header)]);
    for (group, kinds) in [
        ("g", ["protocol", "class"]),
        ("counts", ["method", "class-method"]),
    ] {
        let text = format!("```{{obj-c:auto-group}} {group}\n:no-members:\n```\n");
        let out = build(&dir.0, settings(&dir), &[("a.md", &text)]).await;
        let placed = targets(&out);
        for kind in kinds {
            let kind = format!("obj-c {kind} ");
            let of = placed.iter().filter(|t| t.starts_with(&kind));
            assert_eq!(of.count(), 1, "{kind}: {placed:?}");
        }
        assert_eq!(placed.len(), 2, "{placed:?}");
    }
}

/// A property is named as its getter is, and a name of C++ is left as it is.
#[tokio::test]
async fn bracketed_properties() {
    let header = "\
#import <Foundation/Foundation.h>
/// See -[Shape name], +[Shape colour] and -[Shape size].
@interface Shape : NSObject
@property int name;
@property (class) int colour;
@property int size;
- (int)size;
@end
";
    let (dir, _) = read("obj-c-properties", &[("a.h", header)]);
    let text = format!(
        "{ALL}{{obj-c:obj}}`-[Shape name]` {{obj-c:prop}}`-[Shape size]` \
         {{obj-c:obj}}`-[Shape size]` {{obj-c:func}}`std::move`\n"
    );
    let out = build(&dir.0, settings(&dir), &[("a.md", &text)]).await;
    let (last, problems) = last_links(&out);
    assert_eq!(problems, [""; 0]);
    let to = "#obj-c.Shape";
    assert_eq!(
        last,
        [
            format!("-[Shape name] -> {to}.name"),
            format!("-[Shape size] -> {to}.size"),
            format!("-[Shape size] -> {to}.size-method"),
        ]
    );
    let all = links(&out.documents[0].0.children);
    for (name, end) in [
        ("-[Shape name]", "name"),
        ("+[Shape colour]", "colour"),
        ("-[Shape size]", "size-method"),
    ] {
        assert!(all.contains(&format!("{name} -> {to}.{end}")), "{all:?}");
    }
    let pending: Vec<&str> = out.documents[0]
        .0
        .descendants()
        .filter_map(|n| match n {
            Node::PendingReference(p) if p.role == "func" => Some(&*p.target),
            _ => None,
        })
        .collect();
    assert_eq!(pending, ["std::move"]);
}

/// The members of a class, not of the protocol of its name.
#[tokio::test]
async fn a_group_in_the_comment_of_a_class() {
    let group = "/// ```{obj-c:auto-group} g\n/// ```";
    let header = format!(
        "#import <Foundation/Foundation.h>\n{group}\n@interface Shape : NSObject\n\
         /// \\ingroup g\n- (void)own;\n@end\n\
         {group}\n@protocol Shape\n/// \\ingroup g\n- (void)theirs;\n@end\n"
    );
    let (dir, _) = read("obj-c-group-in-class", &[("a.h", &header)]);
    for (kind, member) in [("class", "own"), ("protocol", "theirs")] {
        let text = format!("```{{obj-c:auto-{kind}}} Shape\n```\n");
        let out = build(&dir.0, settings(&dir), &[("a.md", &text)]).await;
        assert_eq!(problems(&out), [""; 0], "{kind}");
        let placed = targets(&out);
        assert_eq!(placed.len(), 2, "{placed:?}");
        assert!(
            placed
                .iter()
                .any(|t| t.contains(&format!("Shape.{member} "))),
            "{placed:?}"
        );
    }
}

/// Doc comments name methods as code and as Doxygen do.
#[tokio::test]
async fn references_in_obj_c_comments() {
    let header = "\
#import <Foundation/Foundation.h>
/// See \\ref -[A go:to:], \\link +[A make] making\\endlink or #ShapeDraw.
///
/// Also -[A go:to:], (+[A make]), A::go:to:, #A and -[Missing it].
@interface A : NSObject
/// Like #go:to: or #go: with 1. The first, #go: is short; \\ref go:to:.
/// Not #make: as that has no parameter.
- (void)go:(int)a;
- (void)go:(int)a to:(int)b;
+ (instancetype)make;
@end
void ShapeDraw(A *a);
";
    let (dir, found) = read("obj-c-references", &[("a.h", header)]);
    assert_eq!(messages(&found), [""; 0]);
    let out = build(&dir.0, settings(&dir), &[("a.md", ALL)]).await;
    assert_eq!(last_links(&out).1, [""; 0]);
    let children = &out.documents[0].0.children;
    let of_docs: Vec<String> = links(children)
        .into_iter()
        .filter(|l| !l.starts_with("NSObject") && !l.starts_with("A ->"))
        .collect();
    let to = "#obj-c.A.go:to:";
    assert_eq!(
        of_docs,
        [
            format!("-[A go:to:] -> {to}"),
            "making -> #obj-c.A.make".to_owned(),
            "ShapeDraw -> #obj-c.ShapeDraw".to_owned(),
            format!("-[A go:to:] -> {to}"),
            "+[A make] -> #obj-c.A.make".to_owned(),
            format!("A::go:to: -> {to}"),
            format!("go:to: -> {to}"),
            "go: -> #obj-c.A.go:".to_owned(),
            "go: -> #obj-c.A.go:".to_owned(),
            format!("go:to: -> {to}"),
            "make -> #obj-c.A.make".to_owned(),
        ]
    );
    let text = plain_text(children);
    for part in [
        ", (+[A make]), ",
        "and -[Missing it].",
        "or go: with 1.",
        "Not make: as that",
    ] {
        assert!(text.contains(part), "{part}: {text}");
    }
}

#[test]
fn comments_that_name_obj_c_items() {
    let header = "\
#import <Foundation/Foundation.h>
@protocol A
- (int)count;
@end
@interface A : NSObject {
  int kept;
}
@property int size;
@property int width;
- (void)go:(int)a to:(int)b;
- (void)go:(int)a;
- (int)count;
+ (int)count;
@end
/** \\protocol A
 * A protocol. */
/** \\class A
 * A class. */
/** \\property A::size
 * A size. */
/** \\property int A::width
 * A width. */
/** \\fn -[A go:to:]
 * Goes to. */
/** \\fn - (void)go:(int)a
 * Goes. */
/** \\fn +[A count]
 * Counts all. */
/** \\var A::kept
 * Kept. */
";
    let (_dir, found) = read("obj-c-naming", &[("a.h", header)]);
    assert_eq!(messages(&found), [""; 0]);
    let docs: Vec<(&str, Option<&str>)> = found.items[0]
        .members
        .iter()
        .flat_map(Item::walk)
        .map(|i| (i.name(), i.docs.as_deref()))
        .collect();
    assert_eq!(
        docs,
        [
            ("A", Some("A class.")),
            ("kept", Some("Kept.")),
            ("size", Some("A size.")),
            ("width", Some("A width.")),
            ("go:to:", Some("Goes to.")),
            ("go:", Some("Goes.")),
            ("count", None),
            ("count", Some("Counts all.")),
            ("A", Some("A protocol.")),
            ("count", None),
        ]
    );
}

#[tokio::test]
async fn methods_by_hand() {
    let text = "\
::::{obj-c:class} @interface Shape : NSObject <Drawable>
```{obj-c:method} - (void)drawIn:(CGRect)r at:(int)n NS_SWIFT_NAME(draw(in:at:))
```
```{obj-c:class-method} + (instancetype)make;
```
```{obj-c:property} @property (nonatomic, copy) NSString *name API_AVAILABLE(ios(13.0))
```
```{obj-c:property} @property (copy) void (^done)(BOOL ok)
```
```{obj-c:ivar} int sides
```
::::
```{obj-c:protocol} Drawable
```
```{obj-c:function} void ShapeDraw(Shape *shape)
```
";
    let dir = Headers::new("obj-c-by-hand", &[]);
    let out = build(&dir.0, json!({"paths": []}), &[("a.md", text)]).await;
    assert_eq!(last_links(&out).1, [""; 0]);
    let names: Vec<String> = targets(&out)
        .iter()
        .map(|t| t.split(" -> ").next().unwrap().to_owned())
        .collect();
    assert_eq!(
        names,
        [
            "obj-c class Shape",
            "obj-c method Shape.drawIn:at:",
            "obj-c class-method Shape.make",
            "obj-c property Shape.name",
            "obj-c property Shape.done",
            "obj-c ivar Shape.sides",
            "obj-c protocol Drawable",
            "obj-c function ShapeDraw",
        ]
    );
}

const KIT: &str = "\
#import <UIKit/UIKit.h>
#import <TargetConditionals.h>
NS_ASSUME_NONNULL_BEGIN
/// How.
typedef NS_ENUM(NSInteger, Fit) {
  /// All.
  FitAll,
  FitNone
} NS_SWIFT_NAME(View.Fit);
typedef NS_OPTIONS(NSUInteger, Edge) { EdgeTop API_AVAILABLE(ios(13.0)) = 1 << 0, EdgeLeft = 1 << 1 };
typedef NSString *Kind NS_TYPED_EXTENSIBLE_ENUM;
/// A view.
UIKIT_EXTERN API_AVAILABLE(ios(13.0))
@interface MyView : UIView <UITableViewDelegate, NSCopying> {
@public
  UIColor *shade;
}
/// Its tint.
@property (nonatomic, weak, nullable) UIColor *tint API_AVAILABLE(ios(13.0));
@property (nonatomic, copy) void (^done)(BOOL ok, UIEvent *_Nullable event);
/// Draws.
- (nullable UIColor *)drawIn:(UIView *)view at:(CGPoint)p NS_SWIFT_NAME(draw(in:at:));
- (instancetype)initWithFrame:(CGRect)frame NS_UNAVAILABLE;
@end
FOUNDATION_EXPORT NSNotificationName const MyViewDidDraw;
FOUNDATION_EXPORT NSString *const MyViewKey;
struct MyPair { UIColor *color; CGFloat at; };
UIColor *MyViewColor(MyView *view, UIEvent *event) NS_SWIFT_NAME(color(view:event:));
void MyViewShow(MyView *view);
NS_ASSUME_NONNULL_END
";

/// A machine without Apple's headers documents all the same.
#[tokio::test]
async fn without_apples_headers() {
    let dir = Headers::new(
        "obj-c-without",
        &[
            ("a.h", KIT),
            (
                "b.h",
                "@import Foundation;\n#import \"a.h\"\n@interface B : MyView\n@end\n",
            ),
        ],
    );
    let options = json!({"paths": ["a.h", "b.h"], "extensions": {"h": "obj-c"}});
    let found = dir.extract(options.clone());
    let warnings = messages(&found);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(
        warnings[0].starts_with("not found: <Foundation>, <TargetConditionals.h>, <UIKit/UIKit.h>"),
        "{warnings:?}"
    );
    assert!(warnings[0].contains("`obj_c_args`"), "{warnings:?}");
    let shown: Vec<(String, String)> = found.items[0]
        .members
        .iter()
        .flat_map(Item::walk)
        .map(|i| (i.name().to_owned(), Lang::ObjC.signature(i)))
        .collect();
    let shown: Vec<(&str, &str)> = shown.iter().map(|(a, b)| (&**a, &**b)).collect();
    assert_eq!(
        shown,
        [
            ("Fit", "typedef NS_ENUM(NSInteger, Fit)"),
            ("FitAll", "FitAll"),
            ("FitNone", "FitNone"),
            ("Edge", "typedef NS_OPTIONS(NSUInteger, Edge)"),
            ("EdgeTop", "EdgeTop = 1 << 0"),
            ("EdgeLeft", "EdgeLeft = 1 << 1"),
            ("Kind", "typedef NSString *Kind"),
            (
                "MyView",
                "@interface MyView : UIView <UITableViewDelegate, NSCopying>"
            ),
            ("shade", "UIColor *shade"),
            (
                "tint",
                "@property (nonatomic, weak, nullable) UIColor *tint"
            ),
            (
                "done",
                "@property (nonatomic, copy) void (^done)(BOOL ok, UIEvent *_Nullable event)"
            ),
            (
                "drawIn:at:",
                "- (nullable UIColor *)drawIn:(UIView *)view at:(CGPoint)p"
            ),
            (
                "initWithFrame:",
                "- (instancetype)initWithFrame:(CGRect)frame"
            ),
            (
                "MyViewDidDraw",
                "FOUNDATION_EXPORT NSNotificationName const MyViewDidDraw"
            ),
            ("MyViewKey", "FOUNDATION_EXPORT NSString *const MyViewKey"),
            ("MyPair", "struct MyPair"),
            ("color", "UIColor *color"),
            ("at", "CGFloat at"),
            (
                "MyViewColor",
                "UIColor *MyViewColor(MyView *view, UIEvent *event)"
            ),
            ("MyViewShow", "void MyViewShow(MyView *view)"),
        ]
    );
    // Nothing clang made up for what it does not know.
    for item in found.items.iter().flat_map(Item::walk) {
        assert_eq!(item.ty, None, "{}", item.name());
    }
    assert_eq!(
        find(&found.items, "MyView").docs.as_deref(),
        Some("A view.")
    );
    assert_eq!(members(&found.items[1]), ["class B"]);
    let to_view = "MyView -> MyView (class)";
    assert_eq!(linked_in(find(&found.items, "MyViewShow")), [to_view]);
    // libclang 10 has none beside a type it does not know.
    let beside = linked_in(find(&found.items, "MyViewColor"));
    assert!(beside.iter().all(|link| link == to_view), "{beside:?}");
    // It is nowhere, and nothing waits for it.
    assert!(!dir.0.join("lsdocs-stand-in.h").exists());
    let files = format!("{:?}", found.files);
    assert!(!files.contains("stand-in"), "{files}");

    let out = build(&dir.0, options, &[("a.md", ALL)]).await;
    let text = plain_text(&out.documents[0].0.children);
    assert!(!text.contains("int *"), "{text}");
}

#[test]
fn with_headers_given() {
    let header = "\
#import <Foundation/Foundation.h>
@interface A : NSObject
- (Missing *)f;
@end
";
    let (_dir, found) = read("obj-c-given", &[("a.h", header)]);
    let messages = messages(&found);
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(messages[0].starts_with("a.h:3: "), "{messages:?}");
}

#[test]
fn a_missing_quoted_include_is_an_error() {
    let dir = Headers::new(
        "obj-c-quoted",
        &[("a.h", "#import \"Mine.h\"\n@protocol P\n@end\n")],
    );
    let found = dir.extract(json!({"paths": [{"path": "a.h", "language": "obj-c"}]}));
    let messages = messages(&found);
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(messages[0].starts_with("a.h:1: 'Mine.h'"), "{messages:?}");
    find(&found.items, "P");
}

/// The macros left out of C's declarations may be names in others.
#[test]
fn names_like_macros() {
    let header = "\
#import <Foundation/Foundation.h>
@interface MY_BASE : NSObject
@end
@interface MY_CLASS : MY_BASE
@property int MY_SIZE;
@end
extern int MY_COUNT NS_SWIFT_NAME(count);
int f(int MY_A) NS_SWIFT_NAME(g(a:)) API_AVAILABLE(ios(13.0));
enum { ONE_A = 1, TWO_B = ONE_A };
#define MY_ALIAS NS_ENUM
";
    let (_dir, found) = read("obj-c-like-macros", &[("a.h", header)]);
    assert_eq!(messages(&found), [""; 0]);
    let items = found.items[0].members.iter().flat_map(Item::walk);
    let shown: Vec<String> = items.map(|i| Lang::ObjC.signature(i)).collect();
    assert_eq!(
        shown,
        [
            "#define MY_ALIAS NS_ENUM",
            "@interface MY_BASE : NSObject",
            "@interface MY_CLASS : MY_BASE",
            "@property int MY_SIZE",
            "extern int MY_COUNT",
            "int f(int MY_A)",
            "ONE_A = 1",
            "TWO_B = ONE_A",
        ]
    );
}

/// The sample, on generated pages: one for the class and the protocol each.
#[tokio::test]
async fn sample_pages() {
    let settings = |split: &str| {
        json!({
            "paths": ["include-obj-c"],
            "extensions": {"h": "obj-c", "hh": "obj-cpp"},
            "pages": {"root": "api", "split": split},
            "auto_directive_defaults": {"with-summary": true},
        })
    };
    let out = build(&root(), settings("item"), &[]).await;
    for (doc, _) in &out.documents {
        assert!(!doc.source.contains(':'), "{}", doc.source);
    }
    let out = build(&root(), settings("class"), &[]).await;
    let page = |name: &str| {
        let sources: Vec<&str> = out.documents.iter().map(|(d, _)| &*d.source).collect();
        let found = out.documents.iter().find(|(d, _)| d.source == name);
        &found
            .unwrap_or_else(|| panic!("no {name} in {sources:?}"))
            .0
    };
    let class = plain_text(&page("api/obj-c/Turtle.h/Turtle.md").children);
    for part in ["Methods", "Class methods", "Properties", "walk:turn:"] {
        assert!(class.contains(part), "no {part}: {class}");
    }
    assert!(!class.contains("_angle"), "{class}");
    let class = links(&page("api/obj-c/Turtle.h/Turtle.md").children);
    assert!(
        class.contains(&"walk:turn: -> #obj-c.Turtle.walk:turn:".to_owned()),
        "{class:#?}"
    );
    let category = plain_text(&page("api/obj-c/Turtle.h/Turtle(Distance).md").children);
    assert!(category.contains("distanceFromStart"), "{category}");
    assert!(category.contains("Use the distance itself."), "{category}");
    let protocol = plain_text(&page("api/obj-c/Turtle.h/TurtleDelegate.md").children);
    assert!(protocol.contains("didMoveBy:"), "{protocol}");
    // C++ and Objective-C lead to each other.
    let trail = links(&page("api/obj-c/TurtleTrail.hh/TurtleTrail.md").children);
    let to_point = |l: &String| l.starts_with("Point -> ") && l.contains("cpp.turtles");
    assert!(trail.iter().any(to_point), "{trail:#?}");
    let sources: Vec<&str> = out.documents.iter().map(|(d, _)| &*d.source).collect();
    let all = out.documents.iter().flat_map(|(d, _)| links(&d.children));
    let to_method = |l: String| l.starts_with("-[TurtleTrail add:] -> ");
    assert!(all.into_iter().any(to_method), "{sources:?}");
    let problems: Vec<&str> = out
        .documents
        .iter()
        .flat_map(|(_, d)| d)
        .chain(&out.project_diagnostics)
        .map(|d| d.message.as_str())
        .collect();
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(
        problems[0].contains("<Foundation/Foundation.h>"),
        "{problems:?}"
    );
}

/// Items of one name are on pages of their own.
#[tokio::test]
async fn pages_of_one_name() {
    let (dir, _) = read("obj-c-one-page", &[("a.h", NAMES)]);
    for split in ["class", "item"] {
        let mut settings = settings(&dir);
        settings["pages"] = json!({"root": "api", "split": split});
        let out = build(&dir.0, settings, &[]).await;
        let mut sources: Vec<String> = Vec::new();
        for (doc, problems) in &out.documents {
            assert!(problems.is_empty(), "{}: {problems:?}", doc.source);
            sources.push(doc.source.to_lowercase());
        }
        assert!(out.project_diagnostics.is_empty(), "{sources:?}");
        let count = sources.len();
        sources.sort();
        sources.dedup();
        assert_eq!(sources.len(), count, "{sources:?}");
        let targets = targets(&out);
        for item in [
            "protocol Shape",
            "class Shape",
            "method Shape.only",
            "property Shape.count",
            "method Shape.count",
            "class-method Shape.count",
        ] {
            let item = format!("obj-c {item} -> ");
            let of = targets.iter().filter(|t| t.starts_with(&item));
            assert_eq!(of.count(), 1, "{split} {item}: {targets:#?}");
        }
    }
}

/// The names and signatures of all in the first header of `found`.
fn shown(found: &Extracted) -> Vec<String> {
    let items = found.items[0].members.iter().flat_map(Item::walk);
    items
        .map(|i| format!("{}: {}", i.name(), Lang::ObjC.signature(i)))
        .collect()
}

/// A colon after a name is punctuation, but in a selector.
#[test]
fn colons_after_named_functions() {
    let dir = Headers::new(
        "fn-colon",
        &[(
            "a.h",
            "int g(int a);\n/** \\fn g:\n * Does it. */\nstruct s { int n; };\n",
        )],
    );
    let found = dir.extract(json!({"paths": ["a.h"]}));
    assert_eq!(messages(&found), [""; 0]);
    assert_eq!(find(&found.items, "g").docs.as_deref(), Some("Does it."));

    let header = "\
#import <Foundation/Foundation.h>
@interface A : NSObject
- (void)go;
- (void)go:(int)a;
@end
/** \\fn A::go:
 * With one. */
/** \\fn A::go
 * Without. */
";
    let (_dir, found) = read("obj-c-fn-colon", &[("a.h", header)]);
    assert_eq!(messages(&found), [""; 0]);
    let docs = |name: &str| find(&found.items, name).docs.clone().unwrap();
    assert_eq!(docs("A::go:"), "With one.");
    assert_eq!(docs("A::go"), "Without.");
}

/// Some of Apple's headers may be there and others not.
#[test]
fn with_some_headers_given() {
    let header = "\
#import <Foundation/Foundation.h>
#import <UIKit/UIKit.h>
#import <MyKit/MyKitDefines.h>
#if NS_BLOCKS_AVAILABLE
int blocks(void);
#else
int none(void);
#endif
UIKIT_EXTERN NSString *const ViewKey;
UIKIT_EXTERN UIColor *ViewColor(CGFloat a);
MYKIT_EXTERN int ViewCount;
NS_CLASS_DEPRECATED_IOS(2_0, 9_0) @interface Old : UIView
@end
typedef NS_ENUM(NSInteger, Fit) {
  FitAll NS_ENUM_AVAILABLE_IOS(8_0),
  FitNone
};
";
    let (_dir, found) = read("obj-c-some", &[("a.h", header)]);
    let warnings = messages(&found);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(
        warnings[0].starts_with("not found: <MyKit/MyKitDefines.h>, <UIKit/UIKit.h>: "),
        "{warnings:?}"
    );
    assert_eq!(
        shown(&found),
        [
            "none: int none(void)",
            "ViewKey: UIKIT_EXTERN NSString *const ViewKey",
            "ViewColor: UIKIT_EXTERN UIColor *ViewColor(CGFloat a)",
            "ViewCount: MYKIT_EXTERN int ViewCount",
            "Old: @interface Old : UIView",
            "Fit: typedef NS_ENUM(NSInteger, Fit)",
            "FitAll: FitAll",
            "FitNone: FitNone",
        ]
    );
}

#[test]
fn enums_without_a_name() {
    let dir = Headers::new(
        "obj-c-no-name",
        &[(
            "a.h",
            "#import <UIKit/UIKit.h>\n/// Sizes.\nNS_ENUM(NSInteger) {\n  /// Small.\n  SizeS,\n  SizeL\n};\n",
        )],
    );
    let found = dir.extract(json!({"paths": [{"path": "a.h", "language": "obj-c"}]}));
    assert_eq!(
        members(&found.items[0]),
        ["enumerator SizeS", "enumerator SizeL"]
    );
}

/// A reference leads to the class, as code does.
#[tokio::test]
async fn a_class_comes_before_its_protocol() {
    let header = "\
#import <Foundation/Foundation.h>
@interface First : NSObject
@end
@protocol Shape
/// Of the protocol.
- (void)draw;
@end
@interface Shape : NSObject <Shape>
/// Of the class.
- (void)draw;
@end
@interface Square : Shape
@end
";
    let (dir, found) = read("obj-c-class-first", &[("a.h", header)]);
    assert_eq!(
        members(&found.items[0]),
        [
            "class First",
            "class Shape",
            "protocol Shape",
            "class Square"
        ]
    );
    assert_eq!(
        linked_in(&found.items[0].members[3]),
        ["Shape -> Shape (class)"]
    );
    let text = format!("{ALL}{{obj-c:type}}`Shape` {{obj-c:class}}`Shape`\n");
    let out = build(&dir.0, settings(&dir), &[("a.md", &text)]).await;
    let found = last_links(&out).0;
    assert_eq!(found.len(), 2);
    assert_eq!(found[0], found[1]);
}

/// The sign tells which of two methods a comment means.
#[tokio::test]
async fn signs_in_obj_c_comments() {
    let header = "\
#import <Foundation/Foundation.h>
/// See -[A k], +[A k], \\ref -[A k], \\ref +[A k] and \\link -[A k] it\\endlink.
@interface A : NSObject
+ (int)k;
- (int)k;
@end
";
    let (dir, _) = read("obj-c-signs", &[("a.h", header)]);
    let text = format!("{ALL}{{obj-c:instance-meth}}`A.k` {{obj-c:class-meth}}`A.k`\n");
    let out = build(&dir.0, settings(&dir), &[("a.md", &text)]).await;
    let (last, problems) = last_links(&out);
    assert_eq!(problems, [""; 0]);
    let url = |link: &str| link.split_once(" -> ").unwrap().1.to_owned();
    let (instance, class) = (url(&last[0]), url(&last[1]));
    assert_ne!(instance, class);
    let all = links(&out.documents[0].0.children);
    let of_docs: Vec<&String> = all
        .iter()
        .filter(|l| l.contains(" k]") || l.starts_with("it"))
        .collect();
    assert_eq!(
        of_docs,
        [
            &format!("-[A k] -> {instance}"),
            &format!("+[A k] -> {class}"),
            &format!("-[A k] -> {instance}"),
            &format!("+[A k] -> {class}"),
            &format!("it -> {instance}"),
        ]
    );
}

#[test]
fn conditions_in_declarations() {
    let header = "\
#import <Foundation/Foundation.h>
#define NEW 1
@interface A :
#if NEW
  NSObject
#else
  NSString
#endif
#if !NEW
- (void)gone;
#endif
@property (nonatomic,
#if !NEW
  assign
#else
  copy
#endif
  ) NSString *name;
- (void)f:(int)a
#if NEW
  b:(int)b
#endif
  c:(int)c;
@end
";
    let (_dir, found) = read("obj-c-conditions", &[("a.h", header)]);
    assert_eq!(messages(&found), [""; 0]);
    assert_eq!(
        shown(&found),
        [
            "NEW: #define NEW 1",
            "A: @interface A : NSObject",
            "name: @property (nonatomic, copy ) NSString *name",
            "f:b:c:: - (void)f:(int)a b:(int)b c:(int)c",
        ]
    );
}

#[test]
fn what_is_no_macro() {
    let header = "\
#import <Foundation/Foundation.h>
#define MY_BITS 3
#define MY_INT int
struct S { unsigned a : MY_BITS; unsigned b : 2 NS_SWIFT_NAME(c); };
enum F : MY_INT { FA };
int f(void) DEPRECATED;
@interface A : NSObject
@property (copy) int (^b1)(int), (^b2)(void);
@end
";
    let system = format!("{FOUNDATION}#define DEPRECATED __attribute__((deprecated))\n");
    let dir = Headers::new(
        "obj-c-no-macro",
        &[("a.h", header), ("sdk/Foundation/Foundation.h", &system)],
    );
    let found = dir.extract(settings(&dir));
    assert_eq!(messages(&found), [""; 0]);
    assert_eq!(
        shown(&found)[2..],
        [
            "S: struct S",
            "a: unsigned a : MY_BITS",
            "b: unsigned b : 2",
            "F: enum F : MY_INT",
            "FA: FA",
            "f: int f(void)",
            "A: @interface A : NSObject",
            "b1: @property (copy) int (^b1)(int)",
            "b2: @property (copy) int (^b2)(void)",
        ]
    );
}

/// Each item in the first header of `found`, with its path.
pub(super) fn paths(item: &Item) -> Vec<String> {
    let items = item.members.iter().flat_map(Item::walk);
    items
        .map(|i| {
            format!(
                "{} {}",
                i.construct.as_deref().unwrap_or("-"),
                i.path.join(".")
            )
        })
        .collect()
}

#[test]
fn categories() {
    let header = "\
#import <Foundation/Foundation.h>
@interface Shape : NSObject
- (void)draw;
@end
/// Sizes.
@interface Shape (Area) <NSCopying>
/// How large.
- (int)area;
+ (int)unit;
@property int width;
- (void)draw;
@end
NS_CLASS_AVAILABLE_IOS(2_0)
@interface NSString(Trim)
- (NSString *)trimmed;
@end
@interface Missing (More)
- (void)more;
@end
/** \\category Shape(Late)
 * Named. */
/** \\fn -[Shape late]
 * Late. */
@interface Shape (Late)
- (void)late;
@end
";
    let (_dir, found) = read("obj-c-categories", &[("a.h", header)]);
    let problems = messages(&found);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("'Missing'"), "{problems:?}");
    assert_eq!(
        paths(&found.items[0]),
        [
            "class Shape",
            "method Shape.draw",
            "category Shape(Area)",
            "method Shape.area",
            "class-method Shape.unit",
            "property Shape.width",
            "category NSString(Trim)",
            "method NSString.trimmed",
            "category Missing(More)",
            "method Missing.more",
            "category Shape(Late)",
            "method Shape.late",
        ]
    );
    let area = find(&found.items, "Shape(Area)");
    assert_eq!(area.docs.as_deref(), Some("Sizes."));
    assert_eq!(area.bases, ["NSCopying"]);
    assert_eq!(
        Lang::ObjC.signature(area),
        "@interface Shape (Area) <NSCopying>"
    );
    assert!(linked_in(area).contains(&"Shape -> Shape (class)".to_owned()));
    assert_eq!(
        Lang::ObjC.signature(find(&found.items, "NSString(Trim)")),
        "@interface NSString(Trim)"
    );
    let docs = |name: &str| find(&found.items, name).docs.clone();
    assert_eq!(docs("Shape(Late)").as_deref(), Some("Named."));
}

#[tokio::test]
async fn a_class_lists_its_categories() {
    let first = "\
#import <Foundation/Foundation.h>
/// A shape.
@interface Shape : NSObject
@end
/// Here.
@interface Shape (Area)
/// Its area. See \\ref Shape(Color).
- (int)area;
@end
/// \\private
@interface Shape (Hidden)
- (void)hidden;
@end
";
    let second = "\
#import \"a.h\"
@interface Shape (Color)
- (int)color;
@end
";
    let (dir, _) = read("obj-c-lists", &[("a.h", first), ("b.h", second)]);
    let mut settings = settings(&dir);
    settings["paths"] = json!(["a.h", "b.h"]);
    let text = format!(
        "{ALL}```{{obj-c:auto-header}} b.h\n```\n\n{{obj-c:category}}`Shape(Color)` {{obj-c:meth}}`Shape.color` {{obj-c:meth}}`-[Shape(Color) color]`\n"
    );
    let out = build(&dir.0, settings, &[("a.md", &text)]).await;
    let (last, problems) = last_links(&out);
    assert_eq!(problems, [""; 0]);
    assert_eq!(last.len(), 3);
    assert_eq!(last[1].split(" -> ").nth(1), last[2].split(" -> ").nth(1));
    let page = &out.documents[0].0.children;
    let text = plain_text(page);
    let listed = text.find("Categories").unwrap();
    assert!(
        text[listed..].starts_with("CategoriesShape(Area)Shape(Color)"),
        "{text}"
    );
    assert!(!text.contains("Hidden"), "{text}");
    let color = last[0].split(" -> ").nth(1).unwrap();
    let to_color = links(page).iter().filter(|l| l.ends_with(color)).count();
    // The list, the comment and the role.
    assert_eq!(to_color, 3, "{:?}", links(page));
}

/// A class extension is a part of its class.
#[test]
fn extensions() {
    let class = "\
#import <Foundation/Foundation.h>
@interface Shape : NSObject
/// Its name.
@property (readonly) int name;
- (void)draw;
@end
";
    // Read before the class, and after it.
    let own = "\
#import \"m.h\"
/// Not shown.
@interface Shape () {
@public
  int seed;
}
@property (readwrite) int name;
/// Resets it.
- (void)reset;
@end
@interface NSString ()
- (void)gone;
@end
";
    let hidden = "\
#import \"m.h\"
/// \\private
@interface Shape ()
- (void)hidden;
@end
";
    let files = [("a.h", own), ("m.h", class), ("z.h", hidden)];
    let (dir, _) = read("obj-c-extensions", &files);
    let mut settings = settings(&dir);
    settings["paths"] = json!(["a.h", "m.h", "z.h"]);
    let found = dir.extract(settings);
    assert_eq!(messages(&found), [""; 0]);
    assert_eq!(paths(&found.items[0]), [""; 0]);
    assert_eq!(
        paths(&found.items[1]),
        [
            "class Shape",
            "property Shape.name",
            "method Shape.draw",
            "ivar Shape.seed",
            "method Shape.reset",
            "method Shape.hidden",
        ]
    );
    let name = find(&found.items, "Shape::name");
    assert_eq!(name.docs.as_deref(), Some("Its name."));
    let reset = find(&found.items, "Shape::reset");
    assert_eq!(reset.location.as_ref().unwrap().file, "a.h");
    let hidden = find(&found.items, "Shape::hidden");
    assert_eq!(hidden.visibility, Visibility::Private);
}

/// A category by hand and by its auto directive, in both markups.
#[tokio::test]
async fn category_directives() {
    let header = "\
#import <Foundation/Foundation.h>
/// Sizes.
@interface Shape (Area)
- (int)area;
@end
";
    let (dir, _) = read("obj-c-auto-category", &[("a.h", header)]);
    let auto = [
        ("a.md", "# A\n\n```{obj-c:auto-category} Shape(Area)\n```\n"),
        ("a.rst", "A\n=\n\n.. obj-c:auto-category:: Shape(Area)\n"),
    ];
    let hand = [
        (
            "a.md",
            "# A\n\n::::{obj-c:category} @interface Shape (Area)\n```{obj-c:method} - (int)area\n```\n::::\n",
        ),
        (
            "a.rst",
            "A\n=\n\n.. obj-c:category:: @interface Shape (Area)\n\n   .. obj-c:method:: - (int)area\n",
        ),
    ];
    for file in auto.into_iter().chain(hand) {
        let out = build(&dir.0, settings(&dir), &[file]).await;
        assert!(out.documents[0].1.is_empty(), "{:?}", out.documents[0].1);
        let targets = targets(&out);
        for item in ["category Shape(Area)", "method Shape.area"] {
            let item = format!("obj-c {item} -> ");
            assert!(targets.iter().any(|t| t.starts_with(&item)), "{targets:?}");
        }
    }
}

/// A member without a comment has that of what it is declared as before.
#[test]
fn inherited_comments() {
    let header = "\
#import <Foundation/Foundation.h>
@protocol Root
/// Of the root.
- (void)deep;
/// How wide.
@property int width;
@end
@protocol Drawable <Root>
/// Draws. See size().
- (void)draw;
/// A class's.
+ (void)draw;
/// Of the protocol.
- (void)both;
@end
@interface Base : NSObject
/// Of the class.
- (void)both;
/// Of the base.
- (void)own;
@end
@interface Middle : Base
@end
@interface Shape : Middle <Drawable>
- (void)draw;
- (void)deep;
- (void)both;
/// Its own.
- (void)own;
@property int width;
- (void)none;
@end
@interface Base (More) <Drawable>
- (void)draw;
@end
";
    let (_dir, found) = read("obj-c-inherited", &[("a.h", header)]);
    assert_eq!(messages(&found), [""; 0]);
    let docs = |name: &str| find(&found.items, name).docs.clone().unwrap_or_default();
    assert!(docs("Shape::draw").starts_with("Draws."));
    assert_eq!(docs("Shape::deep"), "Of the root.");
    assert_eq!(docs("Shape::both"), "Of the class.");
    assert_eq!(docs("Shape::own"), "Its own.");
    assert_eq!(docs("Shape::width"), "How wide.");
    assert_eq!(docs("Shape::none"), "");
    assert!(docs("Base::draw").starts_with("Draws."));
    let draw = find(&found.items, "Shape::draw");
    let scopes: Vec<_> = draw.docs_nodes.iter().map(|n| &n.node).collect();
    assert!(
        matches!(&scopes[..], [DocNode::Mention { scope: Some(path), .. }] if path.join(".") == "Drawable.draw"),
        "{scopes:?}"
    );
}

/// The tags of Apple's own headers.
#[tokio::test]
async fn header_doc_commands() {
    let comment = "\
/*!
 @abstract   Draws it.
 @discussion Slowly. See {nope}`x`.

 @code
 @abstract x;
 @endcode
 */
";
    let header = format!("{comment}void draw(void);\n");
    let (dir, found) = read("obj-c-header-doc", &[("a.h", &header)]);
    let docs = find(&found.items, "draw").docs.clone().unwrap();
    assert!(
        docs.contains(" @abstract x;") || docs.contains("\n@abstract x;"),
        "{docs}"
    );
    let page = "# A\n\n```{obj-c:auto-function} draw\n```\n";
    let out = build(&dir.0, settings(&dir), &[("a.md", page)]).await;
    let text = plain_text(&out.documents[0].0.children);
    assert!(text.contains("Draws it.Slowly."), "{text}");
    assert!(!text.contains("discussion"), "{text}");
    // A finding in the text is where it is in the header.
    let draw = find(&found.items, "draw");
    let docs = draw.docs.as_deref().unwrap();
    for word in ["Draws", "Slowly", "{nope}", "x;"] {
        let at = docs.find(word).unwrap();
        let mut spans = draw.docs_map.iter();
        let span = spans.find(|s| s.text[0] as usize <= at && at < s.text[1] as usize);
        let span = span.unwrap_or_else(|| panic!("no place for {word}"));
        let source = span.source[0] as usize + at - span.text[0] as usize;
        assert!(header[source..].starts_with(word), "{word}");
    }

    // They are not C's.
    let found = dir.extract(json!({"paths": ["a.h"]}));
    let docs = find(&found.items, "draw").docs.clone().unwrap();
    assert!(docs.starts_with("@abstract   Draws it."), "{docs}");
}

const DEPRECATED: &str = "\
#import <Foundation/Foundation.h>
__attribute__((deprecated(\"Use \\\"B\\\" @ home.\")))
@interface A : NSObject
- (void)a __attribute__((deprecated(\"Use b.\")));
- (void)b;
- (void)c __attribute__((deprecated));
- (void)d __attribute__((availability(macos, introduced=10.1, deprecated=10.9, message=\"Use e.\")));
- (void)e __attribute__((availability(macos, introduced=10.1)));
@property int f __attribute__((deprecated(\"One \" \"two.\")));
- (void)g __attribute__((unavailable(\"No.\")));
- (void)h __attribute__((availability(macos, introduced=10.1, deprecated=100000)));
@end
typedef NS_ENUM(NSInteger, Side) {
  SideA __attribute__((deprecated(\"Use SideB.\"))) = 1,
  SideB
} __attribute__((deprecated(\"No sides.\")));
struct S { int x __attribute__((deprecated(\"Inner.\"))); } __attribute__((deprecated));
int i(void) __attribute__((deprecated(\"Use j.\")));
int j(void);
__attribute__((deprecated(\"Old.\"))) int k(void);
static inline int l(void) __attribute__((deprecated)) { return 1; }
int m(void) __attribute__((deprecated(\"Not l.\")));
";

/// The names of what is deprecated in `found`, and why.
fn deprecated(found: &Extracted) -> Vec<String> {
    let items = found.items.iter().flat_map(Item::walk);
    items
        .filter_map(|i| Some(format!("{}: {}", i.name(), i.deprecated.as_ref()?)))
        .collect()
}

#[test]
fn deprecated_items() {
    let (_dir, found) = read("obj-c-deprecated", &[("a.h", DEPRECATED)]);
    assert_eq!(messages(&found), [""; 0]);
    assert_eq!(
        deprecated(&found),
        [
            "A: Use \"B\" @ home.",
            "a: Use b.",
            "c: ",
            "d: Use e.",
            "f: One two.",
            "Side: No sides.",
            "SideA: Use SideB.",
            "S: ",
            "x: Inner.",
            "i: Use j.",
            "k: Old.",
            "l: ",
            "m: Not l.",
        ]
    );
}

/// Apple's macros, without the headers that define them.
#[test]
fn deprecated_by_macros() {
    let header = "\
#import <UIKit/UIKit.h>
NS_CLASS_DEPRECATED_IOS(2_0, 9_0, \"Use B.\") @interface A : UIView
- (void)a API_DEPRECATED(\"Use b.\", ios(2.0, 9.0));
- (void)b API_DEPRECATED_WITH_REPLACEMENT(\"c\", ios(2.0, 9.0));
- (void)c DEPRECATED_MSG_ATTRIBUTE(\"No.\");
- (void)d API_AVAILABLE(ios(2.0));
- (void)e NS_DEPRECATED_IOS(2_0, 9_0);
@end
typedef NS_ENUM(NSInteger, Side) {
  SideA NS_ENUM_DEPRECATED_IOS(2_0, 9_0, \"Use SideB.\"),
  SideB
};
";
    let dir = Headers::new("obj-c-deprecated-macros", &[("a.h", header)]);
    let found = dir.extract(json!({"paths": ["a.h"], "extensions": {"h": "obj-c"}}));
    assert_eq!(messages(&found).len(), 1, "{:?}", messages(&found));
    assert_eq!(
        deprecated(&found),
        [
            "A: Use B.",
            "a: Use b.",
            "b: Use `c`.",
            "c: No.",
            "e: ",
            "SideA: Use SideB.",
        ]
    );
}

/// A reason is that of its own declaration only.
#[test]
fn reasons_of_others() {
    let older = "  /// More.\n".repeat(25);
    let header = format!(
        "\
#import <UIKit/UIKit.h>
#define MYKIT_DEPRECATED(m) __attribute__((deprecated(m)))
MYKIT_DEPRECATED(\"Class.\")
@interface A : NSObject
- (void)first DEPRECATED_ATTRIBUTE;
- (void)second __deprecated_msg(\"Third, now.\");
@property int third __deprecated;
@property int q DEPRECATED_ATTRIBUTE, r MYKIT_DEPRECATED(\"r only\");
@property (copy) NSDictionary<NSString *, NSString *> *map MYKIT_DEPRECATED(\"Map.\");
- (void)later API_DEPRECATED(\"m\", macos(10.1, API_TO_BE_DEPRECATED));
@end
MYKIT_DEPRECATED(\"Protocol.\") @protocol P
@property int own NS_DEPRECATED_IOS(2_0, 9_0);
@end
typedef NS_ENUM(NSInteger, Side) {{
{older}  Old MYKIT_DEPRECATED(\"Use V1.\"), Older NS_ENUM_DEPRECATED_IOS(2_0, 9_0)
}};
int f(void) __deprecated_msg(\"f\");
int a DEPRECATED_ATTRIBUTE, b MYKIT_DEPRECATED(\"b\"), c DEPRECATED_ATTRIBUTE;
"
    );
    let dir = Headers::new("obj-c-reasons", &[("a.h", &header)]);
    let found = dir.extract(json!({"paths": ["a.h"], "extensions": {"h": "obj-c"}}));
    assert_eq!(
        deprecated(&found),
        [
            "A: Class.",
            "first: ",
            "second: Third, now.",
            "third: ",
            "q: ",
            "r: r only",
            "map: Map.",
            "P: Protocol.",
            "own: ",
            "Old: Use V1.",
            "Older: ",
            "f: f",
            "a: ",
            "b: b",
            "c: ",
        ]
    );
    assert_eq!(signature(&found.items, "f"), "int f(void)");
}

/// What a class is a type argument of is not its base.
#[test]
fn type_arguments_are_no_bases() {
    let header = "\
#import <Foundation/Foundation.h>
@protocol Arg
/// Of the argument.
- (void)same;
@end
@protocol Real
/// Of a base.
- (void)real;
@end
@interface Foo : NSObject
/// Of Foo.
- (void)same;
@end
@interface Box<T : id<Arg>> : NSObject
@end
@interface Foos : Box<Foo *>
- (void)same;
@end
@interface Args : Box<id<Arg>> <Real>
- (void)same;
- (void)real;
@end
@interface Foo (More) <Real>
- (void)real;
@end
@interface Root<T : id<Arg>> : NSObject <Real>
- (void)same;
- (void)real;
@end
";
    let (_dir, found) = read("obj-c-arguments", &[("a.h", header)]);
    let docs = |name: &str| find(&found.items, name).docs.clone();
    for class in ["Foos", "Args", "Root"] {
        assert_eq!(docs(&format!("{class}::same")), None, "{class}");
    }
    for class in ["Args", "Foo", "Root"] {
        let real = docs(&format!("{class}::real"));
        assert_eq!(real.as_deref(), Some("Of a base."), "{class}");
    }
    assert_eq!(find(&found.items, "Args").bases, ["Box", "Real"]);
    assert_eq!(find(&found.items, "Foos").bases, ["Box"]);
}

/// Categories of one name are one, and what is declared again is not
/// lost if only that has a comment.
#[tokio::test]
async fn parts_in_several_headers() {
    let first = "\
#import <Foundation/Foundation.h>
@interface Shape : NSObject
- (void)draw;
- (void)erase;
@end
@interface Shape (Area)
- (int)area;
@end
";
    let second = "\
#import \"a.h\"
/// \\addtogroup io
/// @{

/// Sizes.
@interface Shape (Area)
/// Again.
- (int)area;
- (int)other;
/// Draws it.
- (void)draw;
@end
@interface Shape ()
- (void)grouped;
/// Erases it.
- (void)erase;
@end
/// @}
";
    let (dir, _) = read("obj-c-parts", &[("a.h", first), ("b.h", second)]);
    let mut settings = settings(&dir);
    settings["paths"] = json!(["a.h", "b.h"]);
    let found = dir.extract(settings.clone());
    assert_eq!(messages(&found), [""; 0]);
    assert_eq!(
        paths(&found.items[0]),
        [
            "class Shape",
            "method Shape.draw",
            "method Shape.erase",
            "method Shape.grouped",
            "category Shape(Area)",
            "method Shape.area",
            "method Shape.other",
        ]
    );
    let docs = |name: &str| find(&found.items, name).docs.clone().unwrap_or_default();
    assert_eq!(docs("Shape(Area)"), "Sizes.");
    let groups = |name: &str| find(&found.items, name).groups.clone();
    assert_eq!(groups("Shape::grouped"), ["io"]);
    assert_eq!(groups("Shape::other"), ["io"]);
    assert_eq!(docs("Shape::area"), "Again.");
    assert_eq!(docs("Shape::draw"), "Draws it.");
    assert_eq!(docs("Shape::erase"), "Erases it.");
    let text = "# A\n\n```{obj-c:auto-group} io\n```\n";
    let out = build(&dir.0, settings, &[("a.md", text)]).await;
    // Which has their signatures, without a comment.
    let targets = targets(&out);
    for item in [
        "obj-c method Shape.grouped ->",
        "obj-c method Shape.other ->",
    ] {
        assert!(targets.iter().any(|t| t.starts_with(item)), "{targets:?}");
    }
}

#[test]
fn category_comments_with_spaces() {
    let header = "\
#import <Foundation/Foundation.h>
/** \\category Shape (Area)
 * Above. */
@interface NSObject (Area)
@end
/** \\category NSObject (Area)
 * Its own. */
@interface NSObject (Color)
@end
/** \\category NSObject( Late )
 * Late. */
int x;
@interface NSObject (Late)
@end
/** @category NSObject (Same)
 * Same. */
@interface NSObject (Same)
@end
";
    let (_dir, found) = read("obj-c-category-spaces", &[("a.h", header)]);
    let problems = messages(&found);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(
        problems[0].contains("no `Shape(Area)` here"),
        "{problems:?}"
    );
    let docs = |name: &str| find(&found.items, name).docs.clone().unwrap_or_default();
    assert_eq!(docs("NSObject(Area)"), "Its own.");
    assert_eq!(docs("NSObject(Late)"), "Late.");
    assert_eq!(docs("NSObject(Same)"), "Same.");
}

#[test]
fn header_doc_in_one_line() {
    let header = "\
/*! @abstract Short. @discussion Long é text, `@discussion`. */
void f(void);
/// What @discussion means.
void g(void);
";
    let (_dir, found) = read("obj-c-header-doc-line", &[("a.h", header)]);
    let f = find(&found.items, "f");
    let docs = f.docs.as_deref().unwrap();
    let (short, long) = docs.split_once('\n').unwrap();
    assert!(short.starts_with("@brief ") && short.trim_end().ends_with("Short."));
    assert!(long.starts_with("@details ") && long.ends_with("text, `@discussion`."));
    let at = docs.find("text").unwrap();
    let span = f.docs_map.iter().find(|s| s.text[1] as usize > at).unwrap();
    let source = span.source[0] as usize + at - span.text[0] as usize;
    assert!(header[source..].starts_with("text"));
    let g = find(&found.items, "g").docs.clone().unwrap();
    assert_eq!(g, "What @discussion means.");
}

/// The getter of a property is a method, named as the property.
#[tokio::test]
async fn a_role_of_methods_finds_the_property_of_a_getter() {
    let header = "\
#import <Foundation/Foundation.h>
@interface Shape : NSObject
@property int side;
@property (class) Shape *shared;
@property int count;
- (int)count;
@end
";
    let (dir, _) = read("obj-c-getters", &[("a.h", header)]);
    let roles = [
        "{obj-c:meth}`-[Shape side]`",
        "{obj-c:instance-meth}`-[Shape side]`",
        "{obj-c:meth}`+[Shape shared]`",
        "{obj-c:class-meth}`+[Shape shared]`",
    ];
    let text = format!("{ALL}{}\n", roles.join(" "));
    let out = build(&dir.0, settings(&dir), &[("a.md", &text)]).await;
    let (found, problems) = last_links(&out);
    assert_eq!(problems, [""; 0]);
    assert_eq!(
        found,
        [
            "-[Shape side] -> #obj-c.Shape.side",
            "-[Shape side] -> #obj-c.Shape.side",
            "+[Shape shared] -> #obj-c.Shape.shared",
            "+[Shape shared] -> #obj-c.Shape.shared",
        ]
    );
}
