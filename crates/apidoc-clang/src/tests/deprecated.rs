//! What an attribute of C or C++ deprecates.

use super::*;

/// The names of what is deprecated in `items`, and why, and its signature;
/// of each overload.
fn deprecated(language: Lang, items: &[Item]) -> Vec<String> {
    let mut out = Vec::new();
    for item in items.iter().flat_map(Item::walk) {
        let name = item.qualified(language.separator());
        for one in std::iter::once(item).chain(&item.overloads) {
            if let Some(why) = &one.deprecated {
                let text = one.signature.as_ref().and_then(|s| s.text.as_deref());
                let text = text.unwrap_or_default().replace('\n', " ");
                out.push(format!("{name}: {why} | {text}"));
            }
        }
    }
    out
}

#[test]
fn in_cpp() {
    let header = r#"
[[deprecated("Use b.")]] void a();
void b();
[[deprecated]] void c();
void d [[deprecated("After \"it\".")]] ();
[[nodiscard]] int d2();
[[nodiscard, deprecated("Of two.")]] int e();
[[nodiscard]] [[gnu::deprecated("Of gnu.")]] inline int f() { return 1; }
[[deprecated]] inline int f2() { return 1; }
[[deprecated("Not f2.")]] void f3();
template <class T> [[deprecated("T.")]] void g(T t);
class [[deprecated("Use I.")]] H {
public:
  [[deprecated("Use n.")]] void m() const;
  void n();
  [[deprecated("No default.")]] H();
  H(int);
  [[deprecated("Field.")]] int x = 1;
  int y;
  void o() {} [[deprecated("P.")]] void p() {}
};
struct I {};
template <class T> class [[deprecated("Use I<T>.")]] J {};
template <class T> struct K {};
/** Of pointers. */
template <class T> struct [[deprecated("Use K.")]] K<T *> {};
enum class [[deprecated("Use F.")]] E { a, b };
enum F { fa [[deprecated("Use fb.")]] = 1, fb };
using L [[deprecated("Use int.")]] = int;
template <class T> using M [[deprecated("Use T.")]] = T;
[[deprecated("Var.")]] extern int v;
int w, z [[deprecated("Only z.")]];
namespace [[deprecated("Use q.")]] p { void in_p(); }
namespace q { void in_q(); }
void r(int);
[[deprecated("Use r(int).")]] void r(char);
"#;
    let dir = Headers::new("deprecated-cpp", &[("a.hpp", header)]);
    let found = dir.extract(json!({"paths": ["a.hpp"]}));
    assert_eq!(found.diagnostics, []);
    assert_eq!(
        deprecated(Lang::Cpp, &found.items),
        [
            "a: Use b. | void a()",
            "c:  | void c()",
            "d: After \"it\". | void d ()",
            "e: Of two. | int e()",
            "f: Of gnu. | inline int f()",
            "f2:  | inline int f2()",
            "f3: Not f2. | void f3()",
            "g: T. | template <class T> void g(T t)",
            "H: Use I. | class H",
            "H::m: Use n. | void m() const",
            "H::H: No default. | H()",
            "H::x: Field. | int x = 1",
            "H::p: P. | void p()",
            "J: Use I<T>. | template <class T> class J",
            "K<T *>: Use K. | template <class T> struct K<T *>",
            "E: Use F. | enum class E",
            "F::fa: Use fb. | fa = 1",
            "L: Use int. | using L = int",
            "M: Use T. | template <class T> using M = T",
            "v: Var. | extern int v",
            "z: Only z. | int w, z",
            "p: Use q. | namespace p",
            "r: Use r(int). | void r(char)",
        ]
    );
}

#[test]
fn in_c() {
    let header = r#"
#define OLD(why) __attribute__((deprecated(why)))
#define OLD_API __attribute__((deprecated))
void a(void) __attribute__((deprecated("Use b.")));
void b(void) __attribute__((noreturn));
__attribute__((deprecated("Before."))) void c(void);
void d(void) __attribute__((noreturn, deprecated("Of two.")));
void e(void) __attribute__((__deprecated__));
OLD("By a macro.") void f(void);
void g(void) OLD_API;
LIB_NOT_DEPRECATED void h(void);
struct __attribute__((deprecated("Use t."))) s { int x; };
struct t { int y __attribute__((deprecated("Use z."))); int z; };
typedef int u __attribute__((deprecated("Use int.")));
typedef struct { int x; } v __attribute__((deprecated("Use t.")));
enum k { ka __attribute__((deprecated("Use kb."))), kb } __attribute__((deprecated));
#ifdef NOT_DEFINED
__attribute__((deprecated("Another.")))
#endif
__attribute__((deprecated)) void l(void);
"#;
    let dir = Headers::new("deprecated-c", &[("a.h", header)]);
    let found = dir.extract(json!({"paths": ["a.h"], "args": ["-DLIB_NOT_DEPRECATED="]}));
    assert_eq!(found.diagnostics, []);
    assert_eq!(
        deprecated(Lang::C, &found.items),
        [
            "a: Use b. | void a(void)",
            "c: Before. | void c(void)",
            "d: Of two. | void d(void) __attribute__((noreturn))",
            "e:  | void e(void)",
            "f: By a macro. | void f(void)",
            "g:  | void g(void)",
            "s: Use t. | struct s",
            "t.y: Use z. | int y",
            "u: Use int. | typedef int u",
            "v: Use t. | typedef struct { ... } v",
            "k:  | enum k",
            "k.ka: Use kb. | ka",
            "l:  | void l(void)",
        ]
    );
}

/// Its types are still links.
#[test]
fn links_stay_where_they_are() {
    let header = "struct I {};\n\
        template <class T> [[deprecated(\"No.\")]] I g(T t, I i);\n";
    let dir = Headers::new("deprecated-links", &[("a.hpp", header)]);
    let found = dir.extract(json!({"paths": ["a.hpp"]}));
    let item = find(&found.items, "g");
    let text = item.signature.as_ref().unwrap().text.as_deref().unwrap();
    assert_eq!(text, "template <class T>\nI g(T t, I i)");
    let links = &item.signature.as_ref().unwrap().links;
    let linked: Vec<&str> = links
        .iter()
        .map(|l| &text[l.at[0] as usize..l.at[1] as usize])
        .collect();
    assert_eq!(linked, ["I", "I"]);
}

/// What is before or after it has no say.
#[test]
fn a_reason_is_its_own() {
    let long = "Not deprecated (\"Quote\") as it's said.\n".repeat(25);
    let header = format!(
        r#"
template <class A, class B> struct map {{}};
enum f {{ fa [[deprecated]] = 1 << 0, fb = 1 << 1, fc [[deprecated("Use fb.")]] = 1 << 2 }};
struct X {{}};
[[deprecated]] bool operator<(X, X);
[[deprecated("After.")]] void a();
struct S {{ [[deprecated("Use n.")]] map<int, int> m; map<int, int> n; }};
[[deprecated("Both.")]] extern int b, c;
/** {long} */
[[deprecated("Use a.")]] void d();
/** {long} */
[[deprecated]] void e();
#define UNUSED [[deprecated("Of the macro.")]] /* old */
[[deprecated]] void g();
[[deprecated]] void use_deprecated(const char *why = "A default.");
template <int N, bool B = (N < 3)> [[deprecated]] void h();
struct T {{ [[deprecated("Gone.")]] T(char) = delete; }};
struct [[deprecated("Early.")]] O;
struct O {{}};
"#
    );
    let dir = Headers::new("deprecated-own", &[("a.hpp", &header)]);
    let found = dir.extract(json!({"paths": ["a.hpp"]}));
    assert_eq!(found.diagnostics, []);
    let shown = deprecated(Lang::Cpp, &found.items);
    let shown: Vec<&str> = shown
        .iter()
        .map(|s| s.split(" | ").next().unwrap())
        .collect();
    assert_eq!(
        shown,
        [
            "f::fa: ",
            "f::fc: Use fb.",
            "operator<: ",
            "a: After.",
            "S::m: Use n.",
            "b: Both.",
            "c: Both.",
            "d: Use a.",
            "e: ",
            "g: ",
            "use_deprecated: ",
            "h: ",
            "T::T: Gone.",
            "O: Early.",
        ]
    );
}

/// The text of the attribute is what the compiler has.
#[test]
fn reasons_are_read_as_the_compiler_does() {
    let header = r####"
#define V "2.0"
#define WHY "Use b" V "."
#define LEGACY __attribute__((deprecated("Use n.")))
#define SINCE(v, why) [[deprecated(why)]]
#define FOR(f) __attribute__((deprecated("Use '" #f "' instead")))
#define CAT(a, b) a##b
#define PASTED(why) __attribute__((CAT(depre, cated)(why)))
#define ANY(...) [[deprecated(__VA_ARGS__)]]
[[deprecated("Since " V " no")]] void a();
[[deprecated(WHY)]] void b();
LEGACY void c();
SINCE("1.2", "Use m.") void d();
FOR(g_new) void e();
[[deprecated(R"x(Use "b", it's)x")]] void f();
[[deprecated("tab\tslash\\ \"q\"")]] void g();
PASTED("Glued.") void h();
ANY("Any.") void i();
template <class T> FOR(vector) void j(T t);
template <class T> SINCE("1", "V.") T k = T{};
"####;
    let dir = Headers::new("deprecated-reasons", &[("a.hpp", header)]);
    let found = dir.extract(json!({"paths": ["a.hpp"]}));
    assert_eq!(found.diagnostics, []);
    assert_eq!(
        deprecated(Lang::Cpp, &found.items),
        [
            "a: Since 2.0 no | void a()",
            "b: Use b2.0. | void b()",
            "c: Use n. | void c()",
            "d: Use m. | void d()",
            "e: Use 'g_new' instead | void e()",
            "f: Use \"b\", it's | void f()",
            "g: tab slash\\ \"q\" | void g()",
            "h: Glued. | void h()",
            "i: Any. | void i()",
            "j: Use 'vector' instead | template <class T> void j(T t)",
            "k: V. | template <class T> T k = T{ ... }",
        ]
    );
}

/// An attribute or macro that says more, or something else, stays.
#[test]
fn what_does_not_deprecate_stays() {
    let header = r#"
#define AVAIL(i) __attribute__((availability(macos, introduced = i, deprecated = 100000)))
#define NOTE(deprecated) __attribute__((annotate(deprecated)))
int a(int) AVAIL(10.9);
template <class T> class AVAIL(10.9) b {};
template <class T> class NOTE("x") c {};
int d [[deprecated, gnu::noinline]] ();
int e(int) __attribute__((noinline, deprecated, cold));
int f [[using gnu: deprecated("x"), noinline]] ();
int g [[using gnu: noinline, deprecated("x")]] ();
void h(int x [[deprecated("Only x.")]], int y);
"#;
    let dir = Headers::new("deprecated-stays", &[("a.hpp", header)]);
    let found = dir.extract(json!({"paths": ["a.hpp"]}));
    assert_eq!(
        deprecated(Lang::Cpp, &found.items),
        [
            "d:  | int d [[gnu::noinline]] ()",
            "e:  | int e(int) __attribute__((noinline, cold))",
            "f: x | int f [[using gnu: noinline]] ()",
            "g: x | int g [[using gnu: noinline]] ()",
        ]
    );
    let shown = |path: &str| sig(Lang::Cpp, &found.items, path).replace('\n', " ");
    assert_eq!(
        ["a", "b", "c", "h"].map(shown),
        [
            "int a(int) AVAIL(10.9)",
            "template <class T> class AVAIL(10.9) b",
            "template <class T> class NOTE(\"x\") c",
            "void h(int x [[deprecated(\"Only x.\")]], int y)",
        ]
    );
}

/// Macros of macros are read up to a limit.
#[test]
fn macros_have_an_end() {
    let mut header = "#define A0\n#define SELF SELF2\n#define SELF2 SELF\n".to_owned();
    for i in 1..=40 {
        let before = i - 1;
        header.push_str(&format!("#define A{i} A{before} A{before}\n"));
    }
    header.push_str("#define B0 __attribute__((deprecated(\"Deep.\")))\n");
    for i in 1..=30 {
        header.push_str(&format!("#define B{i} B{}\n", i - 1));
    }
    // Not `A40`, which the compiler itself would be long at.
    header.push_str("#ifdef A40\n#endif\nvoid a(A12);\nB30 void b();\n");
    let dir = Headers::new("macros-end", &[("a.hpp", &header)]);
    let found = dir.extract(json!({"paths": ["a.hpp"]}));
    assert_eq!(deprecated(Lang::Cpp, &found.items), ["b: Deep. | void b()"]);
}
