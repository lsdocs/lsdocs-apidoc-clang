//! What a later header says of what an earlier one declares.

use super::*;

/// What is found in `headers`, in this order.
fn read(name: &str, headers: &[(&str, &str)]) -> Extracted {
    let dir = Headers::new(&format!("again-{name}"), headers);
    let paths: Vec<&str> = headers.iter().map(|(file, _)| *file).collect();
    let found = dir.extract(json!({"paths": paths, "args": ["-std=c++20"]}));
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
    found
}

fn docs(found: &Extracted, name: &str) -> String {
    find(&found.items, name).docs.clone().unwrap_or_default()
}

/// `name: docs` for each overload of `name`.
fn overloads(found: &Extracted, name: &str) -> Vec<String> {
    let item = find(&found.items, name);
    let each = item.overloads.iter();
    each.map(|o| o.docs.clone().unwrap_or_default()).collect()
}

/// The paths of all items, headers aside.
fn paths(found: &Extracted) -> Vec<String> {
    let all = found.items.iter().flat_map(|h| h.members.iter());
    let all = all.flat_map(Item::walk);
    all.map(|i| i.path.join("::")).collect()
}

#[test]
fn a_definition_with_a_qualified_name_is_in_its_scope() {
    let a = "\
class A { public:
  /** Impl. */
  struct Impl;
  int last;
private:
  struct Own;
};
namespace ns {
/** N. */
struct N;
struct Bare;
void after();
}
";
    let b = "\
#include \"a.hpp\"
struct A::Impl { int x; };
struct A::Own { int z; };
struct ns::N { int y; };
struct ns::Bare { int b; };
";
    let found = read("qualified", &[("a.hpp", a), ("b.hpp", b)]);
    assert_eq!(
        paths(&found),
        [
            "A",
            "A::Impl",
            "A::Impl::x",
            "A::last",
            "A::Own",
            "A::Own::z",
            "ns",
            "ns::N",
            "ns::N::y",
            "ns::after",
            "ns::Bare",
            "ns::Bare::b"
        ]
    );
    assert_eq!(docs(&found, "A::Impl"), "Impl.");
    assert_eq!(docs(&found, "ns::N"), "N.");
    let own = find(&found.items, "A::Own");
    assert_eq!(own.visibility, Visibility::Private);
}

#[test]
fn an_opaque_type_stays_if_its_definition_is_hidden() {
    let a = "/** Handle. */\nstruct H;\n/** Other. */\nstruct I;\n";
    let b = "\
/// \\cond
struct H { int x; };
/// \\endcond
/** \\private */
struct I { int x; };
";
    // In one header, and with the definition first, too.
    let cond = &b[..b.find("/** ").unwrap()];
    for header in [format!("{a}{cond}"), format!("{cond}{a}")] {
        let found = read("hidden-one", &[("a.hpp", &header)]);
        is_shown(&found, "H", "Handle.");
    }
    let found = read("hidden-first", &[("b.hpp", cond), ("a.hpp", a)]);
    is_shown(&found, "H", "Handle.");
    let found = read("hidden", &[("a.hpp", a), ("b.hpp", b)]);
    assert_eq!(paths(&found), ["H", "I"]);
    for (name, text) in [("H", "Handle."), ("I", "Other.")] {
        assert_eq!(docs(&found, name), text);
        assert_eq!(find(&found.items, name).visibility, Visibility::Public);
    }
}

#[test]
fn an_opaque_type_stays_in_its_domain() {
    let a = "/** Handle. */\nstruct handle;\nint use(struct handle *h);\n";
    let b = "struct handle { int x; };\n";
    let dir = Headers::new("again-domains", &[("a.h", a), ("b.hpp", b)]);
    let found = dir.extract(json!({"paths": ["a.h", "b.hpp"]}));
    assert_eq!(domain_of(&found, "a.h"), "c");
    let names: Vec<&str> = found.items[0].members.iter().map(Item::name).collect();
    assert_eq!(names, ["handle", "use"]);
}

#[test]
fn a_definition_keeps_what_its_declaration_says() {
    let a = "\
/** \\defgroup g G
 * @{ */
/** A. */
struct A;
/** @} */
/** E. */
struct [[deprecated(\"old\")]] E;
/** Of int. */
template <class T> struct V;
template <class T> struct V {};
/** Of int. */
template <> struct V<int>;
";
    let b = "\
struct A { int x; };
struct E { int x; };
template <class T> struct V;
template <> struct V<int> { int b; };
";
    let found = read("keeps", &[("a.hpp", a), ("b.hpp", b)]);
    assert_eq!(find(&found.items, "A").groups, ["g"]);
    assert_eq!(find(&found.items, "A").members.len(), 1);
    assert_eq!(find(&found.items, "E").deprecated.as_deref(), Some("old"));
    let of_int = find(&found.items, "V<int>");
    assert_eq!(of_int.docs.as_deref(), Some("Of int."));
    assert_eq!(of_int.members.len(), 1);
}

#[test]
fn a_comment_of_its_own_comes_before_an_inherited_one() {
    let a = "\
struct B { /** Base. */ virtual void f(); /** Base. */ virtual void g(); };
struct D : B { void f() override; void g() override; };
";
    let b = "\
#include \"a.hpp\"
/** Own f. */
inline void D::f() {}
/** \\fn void D::g()
 * Own g. */
inline void D::g() {}
";
    let found = read("inherited", &[("a.hpp", a), ("b.hpp", b)]);
    assert_eq!(docs(&found, "D::f"), "Own f.");
    assert_eq!(docs(&found, "D::g"), "Own g.");
}

#[test]
fn what_is_hidden_says_nothing() {
    let a = "void f();\nstruct S { int x; };\n";
    let b = "\
/// \\cond
int z3;
/** Secret notes. */
void f();
/** Secret notes. */
struct S;
int z4;
/// \\endcond
";
    let c = "/** Public f. */\nvoid f();\n/** Public S. */\nstruct S;\n";
    let found = read("cond", &[("a.hpp", a), ("b.hpp", b), ("c.hpp", c)]);
    assert_eq!(docs(&found, "f"), "Public f.");
    assert_eq!(docs(&found, "S"), "Public S.");
}

#[test]
fn a_comment_that_is_of_no_item_does_not_count() {
    let not_own = [
        "/** @{ */\nvoid k();\n/** @} */\n",
        "/** \\name Functions */\nvoid k();\n",
        "/** \\file\n * A file. */\nvoid k();\n",
        "/// \\cond\nint z;\n/// \\endcond\nvoid k();\n",
        "/** \\fn void other()\n * Other. */\nvoid k();\nvoid other();\n",
    ];
    for (i, header) in not_own.into_iter().enumerate() {
        let last = "/** Public k. */\nvoid k();\n";
        let found = read(&format!("own-{i}"), &[("a.hpp", header), ("c.hpp", last)]);
        assert_eq!(docs(&found, "k"), "Public k.", "{header}");
        let headers = [("a.hpp", "void k();\n"), ("b.hpp", header), ("c.hpp", last)];
        let found = read(&format!("middle-{i}"), &headers);
        assert_eq!(docs(&found, "k"), "Public k.", "{header}");
    }
}

#[test]
fn the_first_comment_of_an_opaque_type_wins() {
    let a = "/** First. */\nstruct A;\n/** \\private */\nstruct P;\n";
    let b = "struct A { int x; };\nstruct P { int x; };\n";
    let c = "/** Third. */\nstruct A;\n/** Third. */\nstruct P;\n";
    let found = read("first", &[("a.hpp", a), ("b.hpp", b), ("c.hpp", c)]);
    assert_eq!(docs(&found, "A"), "First.");
    let private = find(&found.items, "P");
    assert_eq!(private.visibility, Visibility::Private);
}

#[test]
fn a_header_may_include_the_definition() {
    let a = "struct Shape { int x; };\ntemplate <class T> struct Box { T x; };\n";
    let b = "\
#include \"a.hpp\"
/** A shape. */
struct Shape;
/** A box. */
template <class T> struct Box;
";
    let found = read("included", &[("a.hpp", a), ("b.hpp", b)]);
    assert_eq!(paths(&found), ["Shape", "Shape::x", "Box", "Box::x"]);
    assert_eq!(docs(&found, "Shape"), "A shape.");
    assert_eq!(docs(&found, "Box"), "A box.");
}

#[test]
fn templates_may_be_written_in_another_way() {
    let a = "\
template <class T> T most(T a, T b);
struct S { template <class T> void m(T x); };
template <class T> struct V { template <class U> void n(U x); };
void g(auto x);
";
    let b = "\
#include \"a.hpp\"
/** Most. */
template <typename U> inline U most(U x, U y);
/** M. */
template <class T> void S::m(T y) {}
/** N. */
template <class T> template <class U> void V<T>::n(U y) {}
/** G. */
void g(const auto y);
/** G. */
void g(auto y);
";
    let found = read("templates", &[("a.hpp", a), ("b.hpp", b)]);
    assert_eq!(docs(&found, "most"), "Most.");
    assert_eq!(docs(&found, "S::m"), "M.");
    assert_eq!(docs(&found, "V::n"), "N.");
    assert_eq!(docs(&found, "g"), "G.");
}

#[test]
fn several_on_one_line() {
    let a = "\
struct stat { int a; }; int stat(const char *p);
void g(int); void g(char);
";
    let b = "\
/** Function. */
int stat(const char *p);
/** \\private */
void g(int);
/** \\private */
void g(char);
";
    let found = read("line", &[("a.hpp", a), ("b.hpp", b)]);
    let members = &found.items[0].members;
    let of: Vec<_> = members.iter().map(|i| i.docs.as_deref()).collect();
    assert_eq!(of, [None, Some("Function."), None]);
    assert_eq!(overloads(&found, "g"), ["", ""]);
    assert_eq!(members[2].visibility, Visibility::Private);
}

#[test]
fn a_struct_in_c_has_no_other_name() {
    let a = "\
struct ev { int type; union { struct key { int code; } key; }; };
/** Inner. */
struct inner;
int use(struct inner *h);
";
    let b = "struct outer { struct inner { int x; } i; };\n";
    let dir = Headers::new("again-c", &[("a.h", a), ("b.h", b)]);
    let found = dir.extract(json!({"paths": ["a.h", "b.h"]}));
    let paths = paths(&found);
    assert!(paths.iter().any(|p| p == "ev::key::code"), "{paths:?}");
    assert!(!paths.iter().any(|p| p.contains('(')), "{paths:?}");
    // It is not the one inside another.
    assert_eq!(docs(&found, "inner"), "Inner.");
}

#[test]
fn a_hidden_comment_is_not_that_of_another_declaration() {
    let a = "void f();\nstruct S { int x; };\n";
    let secret = "\
/// \\cond
int z;
/** Secret. */
void f();
/** Secret. */
struct S;
/// \\endcond
";
    let plain = "void f();\nstruct S;\n";
    let including = format!("#include \"_sec.hpp\"\n{plain}");
    let dir = Headers::new(
        "again-secret",
        &[("a.hpp", a), ("_sec.hpp", secret), ("b.hpp", &including)],
    );
    let found = dir.extract(json!({"paths": ["a.hpp", "b.hpp"]}));
    assert_eq!((docs(&found, "f"), docs(&found, "S")), Default::default());

    let both = format!("{secret}{plain}");
    let found = read("secret-both", &[("a.hpp", a), ("b.hpp", &both)]);
    assert_eq!((docs(&found, "f"), docs(&found, "S")), Default::default());

    // What is below them is not hidden.
    let below = "/// \\cond\nint z;\n/// \\endcond\n/// Public.\nvoid f();\n";
    let found = read("secret-below", &[("a.hpp", a), ("b.hpp", below)]);
    assert_eq!(docs(&found, "f"), "Public.");
}

#[test]
fn templates_that_differ_in_an_expression_are_others() {
    for (one, other) in [
        (
            "template <class T> decltype(T::to_string) show(T v);",
            "template <class T> decltype(T::name) show(T v);",
        ),
        (
            "template <class T, class = decltype(T::a)> void show(T v);",
            "template <class T, class = decltype(T::b)> void show(T v);",
        ),
        (
            "template <class T> void show(T v, int (*)[sizeof(T) != 1]);",
            "template <class T> void show(T v, int (*)[sizeof(T) != 2]);",
        ),
    ] {
        let two = format!("/** Other. */\n{other}\n");
        let found = read("expressions", &[("a.hpp", one), ("b.hpp", &two)]);
        let item = find(&found.items, "show");
        assert_eq!(item.overloads.first().unwrap_or(item).docs, None, "{one}");
    }
}

#[test]
fn definitions_come_where_their_declarations_were() {
    let a = "\
class Q { public:
  int first;
  /** X. */ struct X;
  /** Y. */ struct Y;
  int middle;
  /** Z. */ struct Z;
  int last;
};
";
    let b = "\
#include \"a.hpp\"
struct Q::Y { int b; };
struct Q::Z { int c; };
struct Q::X { int a; };
";
    let found = read("order", &[("a.hpp", a), ("b.hpp", b)]);
    let members = &find(&found.items, "Q").members;
    let names: Vec<&str> = members.iter().map(Item::name).collect();
    assert_eq!(names, ["first", "X", "Y", "middle", "Z", "last"]);
}

#[test]
fn an_instantiation_defines_nothing() {
    let template = "template <class T> struct V { int a; };\n";
    let a = format!("{template}/** VI. */\ntemplate <> struct V<int>;\n");
    let b = format!("{template}template struct V<int>;\n");
    let found = read("instance", &[("a.hpp", &a), ("b.hpp", &b)]);
    let signature = find(&found.items, "V<int>").signature.clone();
    let text = signature.unwrap().text.unwrap();
    assert!(text.starts_with("template <>"), "{text}");
}

/// Of an included header too, and of what is inherited.
#[test]
fn a_hidden_comment_is_not_shown_elsewhere() {
    let secret = "\
#pragma once
/// \\cond
int z;
/** Secret. */
void f();
/** Secret. */
struct S;
struct B { /** Secret. */ virtual void run(); };
/// \\endcond
struct C {
  /** \\private
   * Secret. */
  virtual void go();
  /** Open. */
  virtual void open();
};
";
    let a = "\
#include \"_sec.hpp\"
void f();
struct S { int x; };
struct D : B, C { void run() override; void go() override; void open() override; };
";
    let dir = Headers::new("again-leak", &[("_sec.hpp", secret), ("a.hpp", a)]);
    let found = dir.extract(json!({"paths": ["a.hpp"]}));
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
    for name in ["f", "S", "D::run", "D::go"] {
        assert_eq!(docs(&found, name), "", "{name}");
        let item = find(&found.items, name);
        assert_eq!(item.visibility, Visibility::Public, "{name}");
    }
    assert_eq!(docs(&found, "D::open"), "Open.");

    // What is hidden keeps its own, for the setting `private`.
    let found = read("leak-own", &[("_sec.hpp", secret)]);
    assert_eq!(docs(&found, "f"), "Secret.");
    assert_eq!(find(&found.items, "f").visibility, Visibility::Private);
    assert_eq!(docs(&found, "B::run"), "Secret.");
}

/// `f` of `a.hpp`, which includes `_s.hpp`, a header that is not documented.
fn of_included(name: &str, included: &[u8]) -> Item {
    let a = "#include \"_s.hpp\"\nvoid f();\n";
    let dir = Headers::new(&format!("again-{name}"), &[("a.hpp", a)]);
    std::fs::write(dir.0.join("_s.hpp"), included).unwrap();
    let found = dir.extract(json!({"paths": ["a.hpp"]}));
    assert!(found.diagnostics.is_empty(), "{:?}", found.diagnostics);
    find(&found.items, "f").clone()
}

#[test]
fn marks_in_inactive_lines_of_an_included_header_do_not_count() {
    let open = "#if 0\n/// \\cond\n#else\nint k;\n#endif\n/** Open. */\nvoid f();\n";
    let docs = of_included("inactive-open", open.as_bytes()).docs;
    assert_eq!(docs.as_deref(), Some("Open."));
    let secret = "/// \\cond\n#ifdef NEVER\n/// \\endcond\n#else\nint z;\n\
                  /** Secret. */\nvoid f();\n/// \\endcond\n#endif\n";
    assert_eq!(of_included("inactive-end", secret.as_bytes()).docs, None);
    // All of it is active, whatever a comment says.
    let active = "#ifndef NEVER\n/// \\cond\nint z;\n/** Secret. */\nvoid f();\n\
                  /// \\endcond\n#endif\n/*\n#else\n#if 0\n*/\n";
    assert_eq!(of_included("inactive-none", active.as_bytes()).docs, None);
}

#[test]
fn a_hidden_comment_need_not_be_utf_8() {
    let secret = b"/// \\cond\nint z;\n/** Secr\xe9t. */\nvoid f();\n/// \\endcond\n";
    assert_eq!(of_included("latin", secret).docs, None);
}

#[test]
fn what_is_in_something_private_is_not_inherited() {
    let header = "\
/** \\private */
struct B { /** Secret. */ virtual void run(); };
/** \\private */
namespace detail { struct C { /** Secret. */ virtual void go(); }; }
struct E { /** Open. */ virtual void run(); };
struct D : B, detail::C, E { void run() override; void go() override; };
";
    let found = read("within", &[("a.hpp", header)]);
    assert_eq!(docs(&found, "D::run"), "Open.");
    assert_eq!(docs(&found, "D::go"), "");

    let header = "\
/// \\private
@protocol P
/// Secret.
- (void)draw;
@end
@interface Shape <P>
- (void)draw;
@end
";
    let dir = Headers::new("again-within-objc", &[("a.h", header)]);
    let found = dir.extract(json!({"paths": ["a.h"], "extensions": {"h": "obj-c"}}));
    assert_eq!(docs(&found, "Shape::draw"), "");
}

#[test]
fn a_hidden_file_comment_is_not_shown() {
    let header = "/// \\cond\nint z;\n/** \\file\n * Secret. */\n/// \\endcond\nint y;\n";
    let found = read("file", &[("a.hpp", header)]);
    assert_eq!(found.items[0].docs, None);
}

/// Whether `name` is there once, visible, with `text`.
#[track_caller]
fn is_shown(found: &Extracted, name: &str, text: &str) {
    let all = paths(found);
    assert_eq!(all.iter().filter(|p| *p == name).count(), 1, "{all:?}");
    let item = find(&found.items, name);
    assert_eq!(item.visibility, Visibility::Public, "{name}");
    assert_eq!(item.docs.as_deref().unwrap_or_default(), text, "{name}");
    assert!(item.overloads.is_empty(), "{name}");
}

#[test]
fn a_visible_declaration_comes_before_a_hidden_one() {
    let hidden = "\
/// \\cond
int z;
/** Secret. */
void f();
void bare();
extern int count;
typedef int number;
/** Secret. */
struct Shape;
/** Secret. */
struct Opaque;
/// \\endcond
";
    let visible = "\
/** Public. */
void f();
void bare();
/** Public. */
extern int count;
/** Public. */
typedef int number;
struct Shape { int x; };
/** Public. */
struct Opaque;
";
    let both = format!("{hidden}{visible}");
    let one = read("shown-one", &[("a.hpp", &both)]);
    let two = read("shown-two", &[("a.hpp", hidden), ("b.hpp", visible)]);
    is_shown(&one, "number", "Public.");
    for found in [one, two] {
        for name in ["f", "count", "Opaque"] {
            is_shown(&found, name, "Public.");
        }
        is_shown(&found, "bare", "");
        is_shown(&found, "Shape", "");
        assert_eq!(find(&found.items, "Shape").members.len(), 1);
    }
}

#[test]
fn a_hidden_overload_may_be_visible_later() {
    let header = "\
/// \\cond
int z;
void g(int);
void g(char);
/// \\endcond
/** Of the long. */
void g(long);
/** Of the char. */
void g(char);
";
    let found = read("shown-overloads", &[("a.hpp", header)]);
    let g = find(&found.items, "g");
    assert_eq!(g.visibility, Visibility::Public);
    let of_each: Vec<_> = g
        .overloads
        .iter()
        .map(|o| (o.docs.as_deref(), &o.visibility))
        .collect();
    assert_eq!(
        of_each,
        [
            (None, &Visibility::Private),
            (Some("Of the long."), &Visibility::Public),
            (Some("Of the char."), &Visibility::Public),
        ]
    );
}

#[test]
fn what_is_defined_outside_of_something_hidden_stays_hidden() {
    let header = "\
/// \\cond
int z;
struct A { void f(); struct B; };
/// \\endcond
struct C {
  /// \\cond
  int y;
  void g();
  /// \\endcond
};
inline void A::f() {}
struct A::B { int x; };
inline void C::g() {}
";
    let found = read("shown-outside", &[("a.hpp", header)]);
    let all = paths(&found);
    assert!(!all.iter().any(|p| p == "f" || p == "g"), "{all:?}");
    assert_eq!(find(&found.items, "A").visibility, Visibility::Private);
    assert_eq!(find(&found.items, "A::B").visibility, Visibility::Private);
    assert_eq!(find(&found.items, "C::g").visibility, Visibility::Private);
}

#[test]
fn what_is_only_hidden_stays_so() {
    let header = "/// \\cond\nint z;\n/** Secret. */\nvoid f();\nvoid f();\n/// \\endcond\n";
    let found = read("shown-never", &[("a.hpp", header), ("b.hpp", header)]);
    let f = find(&found.items, "f");
    assert_eq!(f.visibility, Visibility::Private);
    assert_eq!(f.docs.as_deref(), Some("Secret."));
}

#[test]
fn a_comment_of_its_own_comes_before_that_of_an_included_header() {
    let a = "#include \"_s.hpp\"\n/** Own. */\nvoid f();\n/** Own. */\nstruct S { int x; };\n";
    let included = "/** Included. */\nvoid f();\n/** Included. */\nstruct S;\n";
    let dir = Headers::new("again-included-own", &[("a.hpp", a), ("_s.hpp", included)]);
    let found = dir.extract(json!({"paths": ["a.hpp"]}));
    assert_eq!(docs(&found, "f"), "Own.");
    assert_eq!(docs(&found, "S"), "Own.");
}

/// `declarations` in hidden lines.
fn hide(declarations: &str) -> String {
    format!("/// \\cond\nextern int z;\n{declarations}\n/// \\endcond\n")
}

/// How often `name` is there, and how often it is private.
fn count(found: &Extracted, name: &str) -> (usize, usize) {
    let all: Vec<_> = found.items.iter().flat_map(Item::walk).collect();
    let own = all.iter().filter(|i| i.path.join("::") == name);
    let private = own.clone().filter(|i| i.visibility == Visibility::Private);
    (own.count(), private.count())
}

#[test]
fn a_hidden_definition_leaves_a_visible_opaque_type_alone() {
    let opaque = "/** Pub. */\nstruct S;\n";
    let hidden = hide("struct S { int x; };");
    let one = format!("{opaque}{hidden}struct S;\n");
    is_shown(&read("three-one", &[("a.hpp", &one)]), "S", "Pub.");
    let again = [
        ("a.hpp", opaque),
        ("b.hpp", &hidden),
        ("c.hpp", "/** C. */\nstruct S;\n"),
    ];
    is_shown(&read("three-again", &again), "S", "Pub.");
    let defined = [
        ("a.hpp", opaque),
        ("b.hpp", &hidden),
        ("c.hpp", "struct S { int x; };\n"),
    ];
    let found = read("three-defined", &defined);
    is_shown(&found, "S", "Pub.");
    assert_eq!(find(&found.items, "S").members.len(), 1);
}

#[test]
fn a_record_defined_outside_of_hidden_lines_is_as_hidden() {
    for (nth, comment) in ["", "/** Secret. */ "].into_iter().enumerate() {
        for (at, own) in ["", "/** Own. */ "].into_iter().enumerate() {
            let hidden = hide(&format!("int y; {comment}struct D;")).replace("extern ", "");
            let a = format!("struct C {{\n{hidden}int last;\n}};\n");
            let b = format!("#include \"a.hpp\"\n{own}struct C::D {{ int x; }};\n");
            let name = format!("outside-{nth}{at}");
            let found = read(&name, &[("a.hpp", &a), ("b.hpp", &b)]);
            assert_eq!(count(&found, "C::D"), (1, 1), "{comment}{own}");
            let one = read(
                &format!("{name}-one"),
                &[("a.hpp", &b.replace("#include \"a.hpp\"\n", &a))],
            );
            assert_eq!(count(&one, "C::D"), (1, 1), "{comment}{own}");
        }
    }
}

#[test]
fn nested_records_of_c_are_shown_with_theirs() {
    let record =
        "/** D. */\nstruct D {\n/** B. */\nstruct B { int x; } b;\nunion U { int i; } u;\n};";
    let headers = [("a.h", &*hide(record)), ("b.h", record)];
    let dir = Headers::new("again-nested-c", &headers);
    let found = dir.extract(json!({"paths": ["a.h", "b.h"], "extensions": {"h": "c"}}));
    assert_eq!(count(&found, "D"), (1, 0));
    let d = find(&found.items, "D");
    for name in ["B", "U"] {
        let nested = d.members.iter().find(|m| m.name() == name).unwrap();
        assert_eq!(nested.visibility, Visibility::Public);
        assert_eq!(nested.members.len(), 1);
    }
}

#[test]
fn a_comment_above_attributes_is_its_own() {
    let header = hide("/** Secret. */ int f();\n/** Secret. */ int g();")
        + "/** Own. */\n[[nodiscard]] int f();\n/** Own. */\n[[deprecated(\"a[[b]]\")]] [[nodiscard]]\nint g();\n";
    let found = read("attributes", &[("a.hpp", &header)]);
    is_shown(&found, "f", "Own.");
    is_shown(&found, "g", "Own.");
    let header = "/// \\cond\nextern int z;\nextern \"C\" {\n/** Secret. */\nvoid h();\n}\n\
                  /// \\endcond\n/** Own. */\nextern \"C\" void h();\n";
    is_shown(&read("linkage", &[("a.hpp", header)]), "h", "Own.");
}

#[test]
fn a_visible_declaration_gives_the_definition_its_comment() {
    let header =
        hide("/** Secret. */\nclass W;") + "/** Pub. */\nclass W;\nclass W { public: int x; };\n";
    is_shown(&read("forward", &[("a.hpp", &header)]), "W", "Pub.");
}

#[test]
fn records_and_enums_named_by_a_typedef_are_shown() {
    for (nth, of) in ["struct {\n  int x;\n}", "enum {\n  A\n}"]
        .into_iter()
        .enumerate()
    {
        let hidden = hide(&format!("typedef {of} P;"));
        let visible = format!("/** Pub. */\ntypedef {of} P;\n");
        for lang in ["c", "cpp"] {
            let headers = [("a.h", &*hidden), ("b.h", &*visible)];
            let dir = Headers::new(&format!("again-named-{nth}-{lang}"), &headers);
            let options = json!({"paths": ["a.h", "b.h"], "extensions": {"h": lang}});
            let found = dir.extract(options);
            is_shown(&found, "P", "Pub.");
        }
    }
}

#[test]
fn a_comment_that_says_nothing_is_not_its_own() {
    let a = "#include \"_s.hpp\"\n/** Spec. */\ntemplate<> struct S<int> { int a; };\nint b;\n\
             /** @} */\ntemplate<class T> struct S { int x; };\n\
             /** Spec. */\ntemplate<> struct Q<int> { int a; };\nint c;\n\
             /** Own. */\ntemplate<class T> struct Q { int x; };\n";
    let included = "/** Included. */\ntemplate<class T> struct S;\n\
                    /** Included. */\ntemplate<class T> struct Q;\n";
    let dir = Headers::new("again-says-nothing", &[("a.hpp", a), ("_s.hpp", included)]);
    let found = dir.extract(json!({"paths": ["a.hpp"]}));
    assert_eq!(docs(&found, "S"), "Included.");
    assert_eq!(docs(&found, "Q"), "Own.");
}

#[test]
fn no_hidden_declaration_stays_beside_a_visible_one() {
    let hidden = hide("enum E { A };");
    let visible = "/** Pub. */\nenum E { A };\n";
    let last = [("a.hpp", &*hidden), ("b.hpp", &hidden), ("c.hpp", visible)];
    let first = [("a.hpp", visible), ("b.hpp", &*hidden)];
    for (name, headers) in [("enum-last", &last[..]), ("enum-first", &first)] {
        let found = read(name, headers);
        is_shown(&found, "E", "Pub.");
        assert_eq!(count(&found, "E::A"), (1, 0));
    }
    let (opaque, defined) = (
        hide("/** Secret. */\nstruct S;"),
        hide("struct S { int x; };"),
    );
    let headers = [
        ("a.hpp", &*opaque),
        ("b.hpp", &defined),
        ("c.hpp", "/** Pub. */\nstruct S;\n"),
    ];
    is_shown(&read("records-last", &headers), "S", "Pub.");
}

#[test]
fn members_hidden_in_both_stay() {
    let visible = format!(
        "struct S {{\n{}int x;\n}};\n",
        hide("void m();").replace("extern ", "")
    );
    let hidden = hide("struct S { void m(); };");
    let found = read("both-hidden", &[("a.hpp", &hidden), ("b.hpp", &visible)]);
    assert_eq!(count(&found, "S"), (1, 0));
    assert_eq!(count(&found, "S::m"), (1, 1));
}

#[test]
fn what_is_declared_visibly_in_its_scope_too_is_visible() {
    for (nth, (secret, public)) in [
        ("", "/** Pub. */ "),
        ("/** Secret. */ ", "/** Pub. */ "),
        ("/** Secret. */ ", ""),
    ]
    .into_iter()
    .enumerate()
    {
        for head in ["", "template<class T> "] {
            let hidden = hide(&format!("{secret}{head}struct E;"));
            let visible = format!("{public}{head}struct E;\n");
            let own = if public.is_empty() {
                "/** Pub. */ "
            } else {
                ""
            };
            let defined = format!("{own}{head}struct n::E {{ int x; }};\n");
            let a = format!("namespace n {{\n{hidden}{visible}}}\n");
            let b = format!("#include \"a.hpp\"\n{defined}");
            let name = format!("scope-{nth}-{}", head.len());
            for found in [
                read(
                    &format!("{name}-one"),
                    &[("a.hpp", &format!("{a}{defined}"))],
                ),
                read(&format!("{name}-two"), &[("a.hpp", &a), ("b.hpp", &b)]),
            ] {
                is_shown(&found, "n::E", "Pub.");
                assert_eq!(find(&found.items, "n::E").members.len(), 1, "{name}");
            }
        }
    }
}

#[test]
fn what_a_hidden_definition_declares_is_not_shown_outside_of_it() {
    let a = "/** Pub. */\nstruct S;\n";
    let outside =
        "/** Secret. */\ninline void S::m() {}\ninline int S::st = 1;\nstruct S::N { int y; };\n";
    let b = hide("struct S { void m(); static int st; struct N; };") + outside;
    let one = read("dropped-one", &[("a.hpp", &format!("{a}{b}"))]);
    let two = read("dropped-two", &[("a.hpp", a), ("b.hpp", &b)]);
    for found in [one, two] {
        is_shown(&found, "S", "Pub.");
        let all = paths(&found);
        let of_it = ["m", "st", "N", "S::m", "S::st", "S::N", "S::N::y"];
        assert!(!all.iter().any(|p| of_it.contains(&p.as_str())), "{all:?}");
    }
    let c = "struct S { void m(); static int st; };\n/** Of m. */\ninline void S::m() {}\n";
    let found = read(
        "dropped-three",
        &[("a.hpp", a), ("b.hpp", &b), ("c.hpp", c)],
    );
    is_shown(&found, "S::m", "Of m.");
    is_shown(&found, "S::st", "");
}

#[test]
fn attributes_may_hold_strings_and_have_comments() {
    for (nth, attributes) in [
        r#"[[deprecated("x ] y")]]"#,
        r#"[[deprecated("x [[ y")]]"#,
        r#"[[deprecated("a\"]")]] [[nodiscard]]"#,
        "[[nodiscard]] /* why ]] */",
        "[[nodiscard]] // why\n",
    ]
    .into_iter()
    .enumerate()
    {
        let header =
            hide("/** Secret. */ int f();") + &format!("/** Own. */\n{attributes} int f();\n");
        is_shown(
            &read(&format!("strings-{nth}"), &[("a.hpp", &header)]),
            "f",
            "Own.",
        );
    }
}
