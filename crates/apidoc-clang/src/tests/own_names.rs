//! An item's own name in its signature.

use super::*;

/// Each item with its signature, the name marked in it as `[name]`.
fn marked(language: Lang, items: &[Item]) -> Vec<String> {
    let all = items.iter().flat_map(Item::walk);
    all.map(|item| {
        let mut text = language.signature(item);
        for [start, end] in language.signature_names(item).into_iter().rev() {
            text.insert(end as usize, ']');
            text.insert(start as usize, '[');
        }
        text
    })
    .collect()
}

const CPP: &str = "\
#define API(x) x
/** E. */
#define input input
/** A. */
struct S {
  /** B. */ S(const S &S);
  /** C. */ ~S();
  /** D. */ S &operator=(const S &other);
  /** E. */ operator bool() const;
  /** F. */ bool operator()(int operator_);
  /** G. */ S *S_next, *next;
  /** H. */ int table[3];
};
/** I. */ template <class T> struct Vec { /** J. */ T at(int at_); };
/** K. */ template <> struct Vec< bool > { /** L. */ Vec(); };
/** M. */ template <class T> struct Vec<T*> {};
/** N. */ enum class Mode : unsigned { /** O. */ Mode = 1 };
/** P. */ typedef void (*handler)(int handler_);
/** Q. */ using Alias = Vec<S>;
/** R. */ int size(int size);
/** S. */ inline int operator+(S a, S b);
/** T. */ template <> int twice<int>(int);
/** U. */ struct Box {
  /** V. */ operator S&() const;
  /** W. */ bool operator == (const Box &) const;
  /** X. */ int operator[] (int);
};
/** Y. */ template <class T> struct Ptr { /** Z. */ operator T*(); };
/** A. */ template <class T> struct operators {};
/** B. */ template <class T> struct operators< T * > {};
/** C. */ __attribute__((annotate(\"attr\"))) int attr(int);
/** D. */ long double operator \"\" _km(long double);
";

const OBJ_C: &str = "\
/// A.
@interface Shape : Base
/// B.
@property (nonatomic, readonly) int size;
/// C.
- (void)draw;
/// D.
- (void)moveBy:(int)moveBy to:(int)y;
/// E.
+ (instancetype)shape;
@end
/// F.
@interface Shape (Drawing)
@end
/// G.
@protocol Drawable
@end
/// H.
@interface Odd
/// I.
@property (readonly) int readonly;
/// J.
- (void) spaced : (int)a;
/// K.
- (void)at:(int)to to:(int)at :(int)unnamed;
/// L.
- (id)id;
/// M.
- (void (^)(int then))then:(id)then;
@end
";

#[test]
fn the_own_name_is_marked() {
    let dir = Headers::new("own-names", &[("a.hpp", CPP)]);
    let cpp = dir.extract(json!({"paths": ["a.hpp"]}));
    assert_eq!(
        marked(Lang::Cpp, &cpp.items),
        [
            "#include \"[a.hpp]\"",
            "#define [API](x) x",
            "#define [input] input",
            "struct [S]",
            "[S](const S &S)",
            "[~S]()",
            "S &[operator=](const S &other)",
            "[operator bool]() const",
            "bool [operator()](int operator_)",
            "S *[S_next]",
            "S *S_next, *[next]",
            "int [table][3]",
            "template <class T>\nstruct [Vec]",
            "T [at](int at_)",
            "template <>\nstruct [Vec]< bool >",
            "[Vec]()",
            "template <class T>\nstruct [Vec]<T*>",
            "enum class [Mode] : unsigned",
            "[Mode] = 1",
            "typedef void (*[handler])(int handler_)",
            "using [Alias] = Vec<S>",
            "int [size](int size)",
            "inline int [operator+](S a, S b)",
            "template <>\nint [twice]<int>(int)",
            "struct [Box]",
            "[operator] S[&]() const",
            "bool [operator ==] (const Box &) const",
            "int [operator[]] (int)",
            "template <class T>\nstruct [Ptr]",
            "[operator] T*()",
            "template <class T>\nstruct [operators]",
            "template <class T>\nstruct [operators]< T * >",
            "__attribute__((annotate(\"attr\"))) int [attr](int)",
            "long double [operator \"\" _km](long double)",
        ]
    );
}

#[test]
fn the_own_name_is_marked_in_objective_c() {
    let dir = Headers::new("own-names-obj-c", &[("b.h", OBJ_C)]);
    let found = dir.extract(json!({"paths": [{"path": "b.h", "language": "obj-c"}]}));
    assert_eq!(
        marked(Lang::ObjC, &found.items),
        [
            "#include \"[b.h]\"",
            "@interface [Shape] : Base",
            "@property (nonatomic, readonly) int [size]",
            "- (void)[draw]",
            "- (void)[moveBy]:(int)moveBy [to]:(int)y",
            "+ (instancetype)[shape]",
            "@interface Shape ([Drawing])",
            "@protocol [Drawable]",
            "@interface [Odd]",
            "@property (readonly) int [readonly]",
            "- (void) [spaced] : (int)a",
            "- (void)[at]:(int)to [to]:(int)at :(int)unnamed",
            "- (id)[id]",
            "- (void (^)(int then))[then]:(id)then",
        ]
    );
}
