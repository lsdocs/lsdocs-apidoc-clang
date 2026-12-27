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
