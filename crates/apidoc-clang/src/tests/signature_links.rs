//! The types in signatures, by what they stand for.

use super::*;

/// The links in the signature of the item at `path`: `written -> target`.
fn linked(items: &[Item], path: &str) -> Vec<String> {
    linked_in(find(items, path))
}

pub(super) fn linked_in(item: &Item) -> Vec<String> {
    let signature = item.signature.as_ref().unwrap();
    let text = signature.text.as_deref().unwrap();
    let of = |at: [u32; 2]| &text[at[0] as usize..at[1] as usize];
    let links = signature.links.iter();
    links
        .map(|l| format!("{} -> {} ({})", of(l.at), l.target.join("::"), l.role))
        .collect()
}

/// The standard library's reserved namespaces are nobody's.
const SYSTEM: &str = "\
#pragma GCC system_header
namespace std { inline namespace __1 { struct text {}; } }
";

const HEADER: &str = "\
#include \"geo.hpp\"
#include \"sys.hpp\"
#define API __attribute__((visibility(\"default\")))
#define RESULT geo::Id
namespace app {
using geo::Id;
struct Circle;
struct Holder { enum Late : int; friend struct Friend; };
typedef Id Key;
enum class Mode : unsigned { A };

Id /* why */ make(const Circle &c, geo::Shape::Kind kind, Mode m = Mode::A, int Id = 0);
API Id *exported();
RESULT hidden();
auto later(int n) -> Id;

template <class T, class U = Id> struct Box : geo::Shape, geo::Vec<T> {
  Id member(Box other);
  geo::Vec<bool> bits;
  geo::Vec< Id * > ids;
  typename geo::Vec<T>::item one(T t) { Circle *local; return {}; }
  Box(const Box<T, U> &);
  operator Id() const;
};
using Boxes = geo::Vec<Box<Id>>;
std::text name(geo::Inline);
Id table[sizeof(Circle *)];
Id very_long_function_name_for_wrapping(const Circle &first_parameter, const Circle &second_parameter, Id third);
template <class T> Id twice(T t);
}
enum app::Holder::Late : int { L };
struct Friend {};
app::Holder::Late late(Friend f);
";

const GEO: &str = "\
namespace geo {
struct Id {};
struct Shape { enum Kind { X }; };
template <class T> struct Vec { typedef T item; };
template <> struct Vec<bool> {};
inline namespace __v1 { struct Inline {}; }
}
";

#[test]
fn types_are_links() {
    let dir = Headers::new(
        "signature-links",
        &[("a.hpp", HEADER), ("geo.hpp", GEO), ("sys.hpp", SYSTEM)],
    );
    let found = dir.extract(json!({"paths": ["a.hpp"]}));
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
    let links = |path: &str| linked(&found.items, path);
    let id = "Id -> geo::Id (type)";
    // The parameter named like the type is no type.
    assert_eq!(
        links("app::make"),
        [
            id,
            "Circle -> app::Circle (type)",
            "Shape -> geo::Shape (type)",
            "Kind -> geo::Shape::Kind (type)",
            "Mode -> app::Mode (type)",
            "Mode -> app::Mode (type)",
        ]
    );
    assert_eq!(links("app::exported"), [id]);
    // What a macro stands for is not what is written.
    assert_eq!(links("app::hidden"), [""; 0]);
    assert_eq!(links("app::later"), [id]);
    assert_eq!(links("app::Key"), [id]);
    assert_eq!(
        links("app::Box"),
        [
            id,
            "Shape -> geo::Shape (type)",
            "Vec -> geo::Vec<T> (type)",
        ]
    );
    // Of a method's body there is nothing.
    assert_eq!(links("app::Box::one"), ["Vec -> geo::Vec<T> (type)"]);
    assert_eq!(links("app::Box::member"), [id, "Box -> app::Box (type)"]);
    assert_eq!(links("app::Box::bits"), ["Vec -> geo::Vec<bool> (type)"]);
    assert_eq!(links("app::Box::ids"), ["Vec -> geo::Vec<Id *> (type)", id]);
    assert_eq!(links("app::Box::operator Id"), [id]);
    assert_eq!(
        links("app::Boxes"),
        [
            "Vec -> geo::Vec<Box<Id>> (type)",
            "Box -> app::Box<Id> (type)",
            id,
        ]
    );
    assert_eq!(
        links("app::name"),
        [
            "text -> std::text (type)",
            "Inline -> geo::__v1::Inline (type)"
        ]
    );
    assert_eq!(links("app::table"), [id, "Circle -> app::Circle (type)"]);
    // Laid out on more lines.
    assert!(
        sig(
            Lang::Cpp,
            &found.items,
            "app::very_long_function_name_for_wrapping"
        )
        .contains('\n')
    );
    assert_eq!(
        links("app::very_long_function_name_for_wrapping"),
        [
            id,
            "Circle -> app::Circle (type)",
            "Circle -> app::Circle (type)",
            id
        ]
    );
    assert_eq!(links("app::twice"), [id]);
    assert_eq!(
        links("late"),
        [
            "Holder -> app::Holder (type)",
            "Late -> app::Holder::Late (type)",
            "Friend -> Friend (type)"
        ]
    );
}

#[test]
fn tags_and_long_values() {
    let long = "x".repeat(90);
    let header = format!(
        "struct point {{ int x; }};\n\
         typedef struct {{ struct point at; }} pin_t;\n\
         struct point *find(pin_t *pin, struct unknown *u);\n\
         struct outer {{ struct inner {{ int a; }} in; enum col {{ R }} c; struct later *l; }};\n\
         struct later {{ int x; }};\n\
         struct inner *nested(enum col c, struct outer *o, struct later *l);\n\
         struct point *all = (struct point *)\"{long}\" + sizeof(pin_t);\n"
    );
    let dir = Headers::new("signature-links-c", &[("a.h", &header)]);
    let found = dir.extract(json!({"paths": ["a.h"]}));
    let links = |path: &str| linked(&found.items, path);
    let point = "point -> point (type)";
    assert_eq!(
        links("find"),
        [point, "pin_t -> pin_t (type)", "unknown -> unknown (type)"]
    );
    assert_eq!(links("pin_t"), [""; 0]);
    assert_eq!(
        links("nested"),
        [
            "inner -> outer::inner (type)",
            "col -> outer::col (type)",
            "outer -> outer (type)",
            "later -> later (type)",
        ]
    );
    find(&found.items, "outer::inner");
    find(&found.items, "outer::col");
    assert_eq!(links("pin_t::at"), [point]);
    // Nothing past where the value is cut.
    assert_eq!(links("all"), [point, point]);
    // Cut by less than the dots add.
    let name = "v".repeat(65);
    let header = format!("struct Id {{}};\nint {name} = sizeof(Id);\n");
    let dir = Headers::new("signature-links-cut", &[("a.hpp", &header)]);
    let found = dir.extract(json!({"paths": ["a.hpp"]}));
    let text = sig(Lang::Cpp, &found.items, &name);
    assert!(text.ends_with("sizeof(I..."), "{text}");
    assert_eq!(linked(&found.items, &name), [""; 0]);
}

#[test]
fn concepts() {
    let header = "\
template <class T> concept Shape = true;
template <Shape T> void draw(T t);
template <class T> requires Shape<T> void fill(T t);
#if __clang_major__ == 10
int is_10;
#endif
";
    let dir = Headers::new("signature-links-concepts", &[("a.hpp", header)]);
    let found = dir.extract(json!({"paths": ["a.hpp"], "args": ["-std=c++20"]}));
    let links = |path: &str| linked(&found.items, path);
    // 10 does not tell of them.
    if found
        .items
        .iter()
        .flat_map(Item::walk)
        .any(|i| i.name() == "is_10")
    {
        assert_eq!(links("draw"), [""; 0]);
        assert_eq!(links("fill"), [""; 0]);
        return;
    }
    assert_eq!(links("draw"), ["Shape -> Shape (concept)"]);
    assert_eq!(links("fill"), ["Shape -> Shape<T> (concept)"]);
}

#[tokio::test]
async fn placed_types_are_links() {
    let dir = Headers::new(
        "signature-links-page",
        &[
            ("p.h", "/** C. */\nstruct point { int x; };\n"),
            (
                "a.hpp",
                "#include \"p.h\"\n/** V. */\ntemplate <class T> struct Vec {};\n\
                 /** B. */\ntemplate <> struct Vec<bool> {};\n\
                 /** M. */\nVec<bool> make(Vec<int> v, point p, struct Gone *g);\n",
            ),
        ],
    );
    let page = "\
```{cpp:auto-function} make
```
```{cpp:auto-struct} Vec
```
```{cpp:auto-struct} Vec<bool>
```
```{c:auto-struct} point
```
";
    let out = build(
        &dir.0,
        json!({"paths": ["p.h", "a.hpp"]}),
        &[("a.md", page)],
    )
    .await;
    let (doc, diagnostics) = &out.documents[0];
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let block = doc.descendants().find_map(|n| match n {
        Node::CodeBlock(b) if b.value.contains("make") => Some(b),
        _ => None,
    });
    let block = block.unwrap();
    assert_eq!(plain_text(&block.children), block.value);
    let urls: Vec<String> = block
        .children
        .iter()
        .filter_map(|n| match n {
            Node::Link(l) => Some(l.url.clone()),
            Node::PendingReference(r) if r.optional => Some(format!("? {}", r.target)),
            _ => None,
        })
        .collect();
    assert_eq!(urls, ["#cpp.Vec<bool>", "#cpp.Vec", "#c.point", "? Gone"]);
}

/// libclang's range of a function may end at its name, or before `requires`.
#[test]
fn whole_signatures_of_functions() {
    let header = "\
#define NOTHING
#define AFTER(x)
struct Id {};
template <class T> concept Shape = true;
template <class T> auto a(T t) -> decltype(t);
template <class T> auto b(T t = {1}) noexcept -> decltype(Id{}, t) requires Shape<T>;
template <class T> void c(T t) /* why; */ requires Shape<T>;
template <class T> void d(T t) requires Shape<T> { return; }
auto e(int n) -> decltype(n);
auto f(int n) -> decltype(n) { return n; }
template <class T> struct S {
  auto g(T t) const -> decltype(t);
  void h() const requires Shape<T>;
  S(int n) requires Shape<T> : x(n) {}
  ~S() requires Shape<T>;
  static auto i() -> decltype(Id{});
  auto operator()(T t) -> decltype(t);
  int x;
};
int j(), k(int);
void l(int n) NOTHING;
void m() AFTER(1);
typedef int Made(int);
Made n;
auto o() -> Id;
";
    let dir = Headers::new("whole-signatures", &[("a.hpp", header)]);
    let found = dir.extract(json!({"paths": ["a.hpp"]}));
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
    let shown = |path: &str| {
        let signature = Lang::Cpp.signature(find(&found.items, path));
        signature.replace("template <class T>\n", "")
    };
    for (path, expected) in [
        ("a", "auto a(T t) -> decltype(t)"),
        (
            "b",
            "auto b(T t = {1}) noexcept -> decltype(Id{}, t) requires Shape<T>",
        ),
        ("c", "void c(T t) requires Shape<T>"),
        ("d", "void d(T t) requires Shape<T>"),
        ("e", "auto e(int n) -> decltype(n)"),
        ("f", "auto f(int n) -> decltype(n)"),
        ("S::g", "auto g(T t) const -> decltype(t)"),
        ("S::h", "void h() const requires Shape<T>"),
        ("S::S", "S(int n) requires Shape<T>"),
        ("S::~S", "~S() requires Shape<T>"),
        ("S::i", "static auto i() -> decltype(Id{})"),
        ("S::operator()", "auto operator()(T t) -> decltype(t)"),
        ("j", "int j()"),
        ("l", "void l(int n)"),
        ("m", "void m()"),
        ("n", "Made n"),
        ("o", "auto o() -> Id"),
    ] {
        assert_eq!(shown(path), expected);
    }
    // What is added has its links.
    assert_eq!(linked(&found.items, "S::i"), ["Id -> Id (type)"]);
}

/// A `{` after `requires` may be that of a requires-expression, or of the
/// body.
#[test]
fn requires_expressions() {
    let header = "\
template <class T> concept Shape = true;
template <class T> requires requires(T x) { x + 1; } int a(T t);
template <class T> requires requires { typename T::x; } int b(T t) { return 1; }
template <class T> requires Shape<T> && requires(T x) { { x + 1 } -> Shape; x.y(); } void c(T t);
template <class T> requires (sizeof(T) > 1) void d(T t) { { return; } }
template <class T> void e(T t) requires requires(T x) { x + 1; };
template <class T> void f(T t) requires requires(T x) { x + 1; } { return; }
template <class T> void g(T t) requires Shape<T> || requires(T x) {
  x + 1;
}
{ return; }
template <class T> void h(T t) requires (sizeof(T) > 1) { return; }
template <class T> requires requires(T x) { x + 1; } struct R {
  /** One. */
  R(int n) requires requires(T x) { x + 2; } : x(n) {}
  /** Two. */
  auto i() -> decltype(1) requires requires(T x) { x + 3; } { return x; }
  int x;
};
template <class T> requires requires(T x) { x + 1; } int v = 1;
template <class T> constexpr bool w = requires(T x) { x + 1; };
int last();
";
    let dir = Headers::new("requires-expressions", &[("a.hpp", header)]);
    let found = dir.extract(json!({"paths": ["a.hpp"]}));
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
    for (path, expected) in [
        (
            "a",
            "template <class T>\nrequires requires(T x) { x + 1; } int a(T t)",
        ),
        (
            "b",
            "template <class T>\nrequires requires { typename T::x; } int b(T t)",
        ),
        (
            "c",
            "template <class T>\nrequires Shape<T> && requires(T x) { { x + 1 } -> Shape; x.y(); } void c(T t)",
        ),
        (
            "d",
            "template <class T>\nrequires (sizeof(T) > 1) void d(T t)",
        ),
        (
            "e",
            "template <class T>\nvoid e(T t) requires requires(T x) { x + 1; }",
        ),
        (
            "f",
            "template <class T>\nvoid f(T t) requires requires(T x) { x + 1; }",
        ),
        (
            "g",
            "template <class T>\nvoid g(T t) requires Shape<T> || requires(T x) { x + 1; }",
        ),
        (
            "h",
            "template <class T>\nvoid h(T t) requires (sizeof(T) > 1)",
        ),
        (
            "R",
            "template <class T>\nrequires requires(T x) { x + 1; } struct R",
        ),
        ("R::R", "R(int n) requires requires(T x) { x + 2; }"),
        (
            "R::i",
            "auto i() -> decltype(1) requires requires(T x) { x + 3; }",
        ),
        (
            "v",
            "template <class T>\nrequires requires(T x) { x + 1; } int v = 1",
        ),
        (
            "w",
            "template <class T>\nconstexpr bool w = requires(T x) { ... }",
        ),
        ("last", "int last()"),
    ] {
        let signature = Lang::Cpp.signature(find(&found.items, path));
        assert_eq!(signature, expected, "{path}");
    }
}

/// `&&` before `requires` may be a part of a type, or say on what a method is
/// called.
#[test]
fn requires_after_references() {
    let header = "\
template <class T> concept C = true;
template <bool B> struct E {};
template <class T> struct Box {
  T v;
  constexpr T&& a() && requires C<T> { int n = 1; return static_cast<T&&>(v); }
  auto b() && requires C<T> { return 1; }
  constexpr T&& c() && requires (sizeof(T) > 1) { return static_cast<T&&>(v); }
  decltype(auto) d() && requires C<T> { return 1; }
  T&& e() && requires C<T> { return static_cast<T&&>(v); }
  auto f() && requires requires(T x) { x + 1; } { return 1; }
  constexpr Box& operator=(int) && requires C<T> { return *this; }
  constexpr bool operator==(int) && requires C<T> { return true; }
  constexpr bool operator<(int) && requires C<T> { return true; }
};
template <class T> constexpr auto g(T t) -> T&& requires C<T> { return t; }
template <class T> requires C<T> constexpr T&& h(T t) requires C<T> { return t; }
template <class T> requires (sizeof(T) > 1) auto i(T t) -> T&& requires C<T> { return t; }
template <class T = int> requires requires(T x) { x + 1; } int j = 1;
template <class T> auto k(T t) requires C<E<requires { sizeof(T); }>> { return t; }
template <class T> auto l(T t) requires C<T> && (!requires(T x) { x + 1; } || C<T>) { return t; }
";
    let dir = Headers::new("requires-references", &[("a.hpp", header)]);
    let found = dir.extract(json!({"paths": ["a.hpp"]}));
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
    for (path, expected) in [
        ("Box::a", "constexpr T&& a() && requires C<T>"),
        ("Box::b", "auto b() && requires C<T>"),
        ("Box::c", "constexpr T&& c() && requires (sizeof(T) > 1)"),
        ("Box::d", "decltype(auto) d() && requires C<T>"),
        ("Box::e", "T&& e() && requires C<T>"),
        ("Box::f", "auto f() && requires requires(T x) { x + 1; }"),
        (
            "Box::operator=",
            "constexpr Box& operator=(int) && requires C<T>",
        ),
        (
            "Box::operator==",
            "constexpr bool operator==(int) && requires C<T>",
        ),
        (
            "Box::operator<",
            "constexpr bool operator<(int) && requires C<T>",
        ),
        ("g", "constexpr auto g(T t) -> T&& requires C<T>"),
        ("h", "requires C<T> constexpr T&& h(T t) requires C<T>"),
        (
            "i",
            "requires (sizeof(T) > 1) auto i(T t) -> T&& requires C<T>",
        ),
        ("j", "requires requires(T x) { x + 1; } int j = 1"),
        ("k", "auto k(T t) requires C<E<requires { sizeof(T); }>>"),
        (
            "l",
            "auto l(T t) requires C<T> && (!requires(T x) { x + 1; } || C<T>)",
        ),
    ] {
        let signature = Lang::Cpp.signature(find(&found.items, path));
        let shown = signature.lines().last().unwrap();
        assert_eq!(shown, expected, "{path}");
    }
}

/// A macro may hold the body of a function, or the `;` after it.
#[test]
fn signatures_that_end_in_a_macro() {
    let header = "\
#define RETURNS(...) noexcept -> decltype(__VA_ARGS__) { return __VA_ARGS__; }
#define BODY { return 1; }
#define END ;
template <class T> auto a(T &t) RETURNS(t.a())
template <class T> auto b(T &t) RETURNS(t.b())
#define OTHER
auto c(int n) -> decltype(n) BODY
int d();
auto e(int n) -> decltype(n) END
namespace n {
auto f(int n) -> decltype(n) BODY
}
struct S {
  template <class T> auto g(T t) const RETURNS(t + 1)
  int x;
  auto h(int n) -> decltype(n) BODY
};
";
    let dir = Headers::new("macro-bodies", &[("a.hpp", header)]);
    let found = dir.extract(json!({"paths": ["a.hpp"]}));
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
    for (path, expected) in [
        ("a", "auto a(T &t) RETURNS(t.a())"),
        ("b", "auto b(T &t) RETURNS(t.b())"),
        ("c", "auto c(int n) -> decltype(n) BODY"),
        ("e", "auto e(int n) -> decltype(n) END"),
        ("n::f", "auto f(int n) -> decltype(n) BODY"),
        ("S::g", "auto g(T t) const RETURNS(t + 1)"),
        ("S::h", "auto h(int n) -> decltype(n) BODY"),
    ] {
        let signature = Lang::Cpp.signature(find(&found.items, path));
        assert_eq!(signature.replace("template <class T>\n", ""), expected);
    }
}

#[test]
fn literals_in_signatures() {
    let header = "\
auto a(int n, const char *s = \");{\\\"(\") -> decltype(n);
auto b(int n, char c = ')', int m = int{1}) -> decltype(n);
auto c(char c = '(', int m = 1'0) -> decltype(c);
auto d(int n, const char *s = R\"x()\";{)x\", char c = u8'(') -> decltype(n);
int e();
";
    let dir = Headers::new("literals", &[("a.hpp", header)]);
    let found = dir.extract(json!({"paths": ["a.hpp"]}));
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
    for (name, line) in ["a", "b", "c", "d", "e"].iter().zip(header.lines()) {
        let signature = Lang::Cpp.signature(find(&found.items, name));
        assert_eq!(signature, line.trim_end_matches(';'));
    }
}
