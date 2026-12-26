# Objective-C in `apidoc-clang`: Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The C/C++ plugin documents Objective-C headers in a domain `obj-c`, and both halves of Objective-C++ headers.

**Architecture:** `Lang` gets `ObjC`, whose vocabulary is C's and the Objective-C constructs. A header's parse mode (`Mode`) is separate from the domain, since an `obj-cpp` header has two. What is particular to Objective-C is in `src/obj_c.rs` (items, signatures, names) and `src/stand_in.rs` (headers without Apple's); the walker calls it for its entity kinds. Extensions and lists of categories are settled after all headers are read, as specializations are.

**Tech Stack:** Rust 2024, `clang` 2.1 (libclang 10 or later, loaded at run time), nur tasks (`mise exec -- nur ci`).

**Spec:** `docs/superpowers/specs/2026-12-25-objective-c-design.md`

## Global Constraints

- Domain `obj-c`, its alias `obj-cpp`; no `objc` domain. Language values `obj-c`, `obj-cpp`. Setting `obj_c_args`. Code language `objective-c`.
- `.h` stays C. Conventions are defaults: every `doc_style` and `doc_format` works for `obj-c`.
- Only what libclang 10 has; what a newer one adds may only add. One build for all versions.
- Nothing particular to a language in `lsdocs-apidoc` beyond a hook.
- No `unwrap`, `expect` or `panic!` outside tests. Comments and docs in ASCII, never of earlier behavior.
- C and C++ output does not change, except that a header with more than 20 errors is read to its end.
- One PR per stage, the next after the merge; each waits for the user's review. An independent reviewer (opus) reads each feature branch first.
- Commits: Conventional Commits, ending with `Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>`.

## Review Focus

- A real framework header, macros after everything (`NS_SWIFT_NAME`, `API_AVAILABLE(ios(13.0), macos(10.15))`) and before (`UIKIT_EXTERN`, `NS_CLASS_AVAILABLE_IOS(2_0) @interface`): signatures hold none, names are right. Test: Task 4 `macros_around_declarations`.
- A selector in capitals or of colons only (`- (id)URL;`, `- (void):(int)a :(int)b;`): not taken for a macro, no crash. Test: Task 4 `odd_selectors`.
- A project where Apple's headers are missing: one warning, everything documented, no made-up type (`int *`). Test: Task 6 `without_apples_headers`.
- A property with accessors written out, and one redeclared in an extension as `readwrite`: one item each, none twice. Tests: Task 3 `accessors`, Task 7 `extensions`.
- A class and protocol of one name, and `+count`, `-count` and a property `count`: each has its own anchor, and each role finds its own. Test: Task 5 `items_of_one_name`.

---

## Stage 1a: the shared library (`lsdocs-apidoc`, branch `feat/link-parentheses`)

### Task 1: a language says which names links show with `()`

**Files:** `crates/apidoc-plugin/src/lib.rs`, `domain.rs`, `summary.rs`; test `src/tests/written_names.rs`.

**Produces:** in `trait Language`:

```rust
/// Whether a link to the item of `kind` at `path` shows `()` after its
/// name. Functions, methods and constructors do, by default.
fn shows_parentheses(&self, kind: &ItemKind, path: &[String]) -> bool {
    kind.links_with_parentheses()
}
```

- [ ] Test `a_language_says_which_links_show_parentheses`: a test language that returns `false` for paths of two parts. A role to the function `f` shows `f()`; to the method `C.m`, and to a missing `C.x` by a role that takes methods only, no `()`; the summary table shows `m`. Run `cargo test -p lsdocs-apidoc-plugin parentheses`; it fails with `C.m()`.
- [ ] Use the hook in `role` (`domain.rs`, for a found entry with its kind and path; for a missing one with the target's path and the kinds of the constructs the role takes) and in `Renderer::name` (`summary.rs`).
- [ ] `nur ci`, `nur msrv`; commit `feat: a language says which links show parentheses`. Review, PR.

## Stage 1b: Objective-C (`lsdocs-apidoc-clang`, branch `feat/objective-c`)

### Task 2: languages, settings and vocabulary

**Files:** `src/lib.rs`, `src/extract.rs`; create `src/tests/obj_c.rs`.

**Produces:**

```rust
pub enum Lang { C, Cpp, ObjC }          // domains `c`, `cpp`, `obj-c`
pub(crate) enum Mode { C, Cpp, ObjC }   // how a header is parsed; Task 10 adds `ObjCpp`
impl Mode { fn named(name: &str) -> Option<Self>; fn domains(self) -> &'static [Lang]; }
```

`Settings::by_extension` and `Settings::language` return `Mode`.

- Arguments of `ObjC`: `-x objective-c -fblocks -fobjc-arc -fobjc-runtime=macosx`, include directories, `args`, `obj_c_args`. For every mode, `-ferror-limit=0` before `args`.
- Vocabulary of `obj-c`: C's constructs and roles, and

| Construct | Kind | Object type |
|---|---|---|
| `class` | `Class` | `class` |
| `protocol` | `Interface` | `protocol` |
| `category` | `Class` | `category` |
| `method` | `Method` | `method` |
| `class-method` | `Function` | `class-method` |
| `property` | `Property` | `property` |
| `ivar` | `Field` | `ivar` |

  `class` before `category`, C's `function` before `class-method`, `member` before `ivar` (the first of a kind is its generic one). Roles: `class`, `protocol`, `category`, `meth` (`method`, `class-method`), `instance-meth`, `class-meth`, `prop`, `ivar`; `type` also takes `class` and `protocol`. `domain_alias` `obj-cpp`; fallback `c`, `cpp`. The fallback of `cpp` becomes `c`, `obj-c`.

- [ ] Tests: `family_problems(&Clang)` is empty; `obj_c_headers_by_settings` (an extension, a `language` of an entry, a wrong name listing all accepted ones); `errors_do_not_end_a_header` (a C header with 25 bad lines, then `int last(void);`: `last` is found); `obj_c_args_come_last`.
- [ ] See them fail, implement, see all pass.
- [ ] Test and implement `a_c_header_with_a_class_says_so`: a `.h` parsed as C with a line starting `@interface` or `@protocol` (not in a comment) gives one warning, `` `extensions = { h = "obj-c" }` `` in it, in place of clang's errors for that header.
- [ ] Commit `feat: headers in Objective-C`.

### Task 3: classes, protocols and their members

**Files:** create `src/obj_c.rs`; modify `Walker::members` in `extract.rs`.

**Consumes:** `Walker::{item, seen, scoped, location}`, `push`.
**Produces:** `Walker::obj_c(&mut self, entity: &Entity, path: &[String]) -> Option<Item>` for `ObjCInterfaceDecl`, `ObjCProtocolDecl`, `ObjCInstanceMethodDecl`, `ObjCClassMethodDecl`, `ObjCPropertyDecl`, `ObjCIvarDecl`. Members have the path `[class, selector]`.

- Forward declarations (`@class A;`, `@protocol P;`) are nothing.
- A method that starts within the range of a property of the same class is clang's accessor: skipped.
- Visibility of an instance variable: the last `@public`, `@protected`, `@private` or `@package` token before it in the class's braces; `@protected` if none; `@package` is private.
- `push` merges callables of one name only if their kinds are the same: `+count` is no overload of `-count`.
- C declarations of the header are the C walker's, in the domain `obj-c`, each and its members with `extra["in_c"]`; `Clang::also_in` gives `("c", item.path)` for those.

- [ ] Tests over one header `shape.h`: `classes_and_protocols` (the paths, kinds and constructs of each), `accessors` (`@property (getter=isNamed) ... name;` gives `name` only; a written `- (int)count;` beside a property `size` is there), `instance_variables` (public, protected, private), `class_and_instance_methods_of_one_name`, `c_in_an_obj_c_header` (`ShapeDraw` and an `NS_ENUM` with its enumerators are targets of `obj-c` and `c` at one anchor).
- [ ] See them fail, implement, see all pass. Commit `feat: classes, protocols, methods and properties`.

### Task 4: signatures

**Files:** `src/obj_c.rs`, `src/text.rs`.

**Produces:** `obj_c::signature(entity: &Entity) -> Option<Signature>`, on the layout and links of `text::declaration`.

- Class, protocol, category: from `@interface` or `@protocol` to the end of the name, the type parameters, the category's parentheses, the superclass and the protocols; nothing of the body, nor macros before the `@`.
- Method and property: to the end of the name, last parameter or `...`. What follows is left out if it is a word in capitals, with or without arguments, or `__attribute__((...))`. Nothing at or before the name or a parameter is.
- A method longer than `MAX_LINE` has one selector part per line, the colons aligned as Xcode does.
- An optional member of a protocol has the line `@optional` first.
- `signature.params` and their types are read from the source. `item.ty` is not set: clang's type of an unknown name is a wrong one.
- `text::types` also reads `ObjCClassRef`, `ObjCSuperClassRef` (role `type`) and `ObjCProtocolRef` (role `protocol`).

- [ ] Tests: `signatures` (each construct, exact text), `macros_around_declarations`, `odd_selectors`, `long_methods`, `optional_members`, `types_in_obj_c_signatures` (superclass, protocols, parameters, property type, a block's parameters; no link for a type parameter).

```rust
assert_eq!(sig("Shape"), "@interface Shape<__covariant T : id> : NSObject <Drawable>");
assert_eq!(sig("Shape.shapeWithSides:color:"),
    "+ (nullable instancetype)shapeWithSides:(NSUInteger)sides color:(NSString *)color");
assert_eq!(sig("Shape.name"), "@property (nonatomic, copy, readonly, getter=isNamed) NSString *name");
assert_eq!(sig("Drawable.erase"), "@optional\n- (void)erase");
```

- [ ] See them fail, implement, see all pass. Commit `feat: Objective-C signatures`.

### Task 5: names

**Files:** `src/obj_c.rs`, `src/lib.rs`, `src/marks.rs`, `src/text.rs`.

**Produces:** `obj_c::read_name(name: &str) -> Cow<str>`: `-[Shape drawIn:at:]` and `+[Shape make]` are `Shape.drawIn:at:` and `Shape.make`; `-[Shape(Area) area]` is `Shape.area`; anything else is as it is. `Language::read_name` and `Language::shows_parentheses` of `Lang::ObjC` (`path.len() < 2` for callables).

- `Language::describe` reads hand-written `- (void)drawIn:(CGRect)r at:(int)n`, `@property ...`, `@interface ...` and `@protocol ...` with the parser of Task 4.
- In comments of `obj-c` headers: `\ref`, `\link` and `#name` take `-[Shape drawIn:]` (which holds a space), `Shape::drawIn:` and `drawIn:` in the class; their last `:` is part of a selector if the item has it, or else punctuation. `NAMING` gets `protocol`, `category` and `property`, and `\fn` a method.

- [ ] Tests: `names_of_methods` (each form as a role and as the argument of `obj-c:auto-method`, in MyST and reStructuredText, by `obj-cpp:` too), `items_of_one_name`, `references_in_obj_c_comments`, `comments_that_name_obj_c_items`, `methods_by_hand`.
- [ ] See them fail, implement, see all pass. Commit `feat: names as Objective-C writes them`.

### Task 6: headers without Apple's

**Files:** create `src/stand_in.rs`, `src/stand_in.h`; modify the parse in `extract.rs`.

**Produces:** `stand_in::missing(tu: &TranslationUnit) -> Vec<String>`: the angled includes with a `/` that were not found.

- If there are any, the header is parsed again with `-include <root>/lsdocs-stand-in.h`, an unsaved file with the text of `stand_in.h` (`include_str!`). Diagnostics of that header are dropped; after all headers there is one warning: `not found: <UIKit/UIKit.h>, ... (their names stay text; give the headers with args or obj_c_args)`.
- `stand_in.h` defines, each if not defined: `NS_ENUM`, `NS_OPTIONS`, `NS_CLOSED_ENUM`, `NS_ERROR_ENUM`, `NS_TYPED_ENUM`, `NS_TYPED_EXTENSIBLE_ENUM`, `NS_STRING_ENUM`, `NS_ASSUME_NONNULL_BEGIN`, `NS_ASSUME_NONNULL_END`, `NS_DESIGNATED_INITIALIZER`, `NS_UNAVAILABLE`, `NS_REQUIRES_SUPER`, `NS_SWIFT_NAME`, `NS_SWIFT_UNAVAILABLE`, `NS_REFINED_FOR_SWIFT`, `NS_REQUIRES_NIL_TERMINATION`, `NS_FORMAT_FUNCTION`, `NS_NOESCAPE`, `NS_INLINE`, `FOUNDATION_EXPORT`, `FOUNDATION_EXTERN`, `UIKIT_EXTERN`, `APPKIT_EXTERN`, `API_AVAILABLE`, `API_UNAVAILABLE`, `API_DEPRECATED`, `API_DEPRECATED_WITH_REPLACEMENT`, `NS_AVAILABLE`, `NS_AVAILABLE_IOS`, `NS_DEPRECATED`, `NS_CLASS_AVAILABLE_IOS`; `BOOL`, `NSInteger`, `NSUInteger`, `CGFloat`, `NSTimeInterval`, `CGPoint`, `CGSize`, `CGRect`, `NSRange`; the protocols `NSObject`, `NSCopying`, `NSCoding`, `NSSecureCoding`, `NSFastEnumeration`; the class `NSObject`, and as empty subclasses `NSString`, `NSMutableString`, `NSNumber`, `NSValue`, `NSData`, `NSDate`, `NSURL`, `NSError`, `NSException`, `NSBundle`, `NSArray`, `NSMutableArray`, `NSDictionary`, `NSMutableDictionary`, `NSSet`, `NSMutableSet`. It is written for this plugin, not copied.

- [ ] Tests: `without_apples_headers` (the probe's `UIKit` sample: every item by name, signatures with `UIColor *`, one warning), `with_headers_given` (a `Foundation/Foundation.h` in the test's directory given by `obj_c_args`: used, no warning, errors reported), `the_stand_in_leaves_no_file`, `a_missing_quoted_include_is_an_error`.
- [ ] See them fail, implement, see all pass. Commit `feat: read headers without Apple's`.

### Task 7 (closes stage 1): sample, README, PR

- [ ] Add `examples/clang-sample/include-obj-c/` (a class, a protocol, an enum, a function), used by a test that builds pages of the domain (`pages`, `split = "class"`): a page each for the class and the protocol, tables titled `Methods`, `Class methods`, `Properties`.
- [ ] README and crate docs: settings, the domain, names, what happens without Apple's headers. `cache_key` of `Clang` `"2"`.
- [ ] `nur ci`, `nur deny`, `nur msrv`; compare the pages of the C and C++ samples before and after: no difference. Review, PR.

## Stage 2: categories and comments (branch `feat/obj-c-categories`)

### Task 8: categories and extensions

**Files:** `src/obj_c.rs`, `src/extract.rs`.

**Produces:** `obj_c::settle(headers: &mut Vec<Item>, private: bool)`, after `merge_namespaces`.

- `ObjCCategoryDecl` with a name: the item `Shape(Area)`, construct `category`, its members' paths `["Shape", selector]`. The class's name is that of its `ObjCClassRef`, or else read from the source.
- Without a name: its members join the class, in whatever header that is; one the class has already is dropped; without the class they are left out.
- A class gets the section `Categories`, a list of links, as `list_specializations` makes; private ones only with `private`.

- [ ] Tests: `categories` (one here, one of `NSString`), `a_class_lists_its_categories` (from two headers), `extensions` (before and after the class, a property redeclared `readwrite`, a class that is not here), and `obj-c:auto-category` with `Shape(Area)` in both markups.
- [ ] See them fail, implement, see all pass. Commit `feat: categories and class extensions`.

### Task 9 (closes stage 2): comments and deprecation

- A method or property without a comment has that of what `get_overridden_methods` gives, with its scope, as in `Walker::function`; else that of the same selector in a protocol the class adopts.
- `\abstract` is read as `\brief` and `\discussion` as `\details`, in headers of `obj-c` only, where the comment is stripped, so spans still fit.
- `item.deprecated` is the message of a `deprecated` or `availability` attribute, or empty, from `get_platform_availability` and the attribute's source.

- [ ] Tests: `inherited_comments` (superclass, protocol, own wins), `header_doc_commands` (and unchanged in a C header; a finding after `\discussion` points at its line), `deprecated_items` (`__attribute__((deprecated("m")))`, `API_DEPRECATED`, none).
- [ ] See them fail, implement, see all pass. README. Checks as in Task 7. Review, PR.

## Stage 3: Objective-C++ (branch `feat/obj-cpp`)

### Task 10: `obj-cpp` headers

**Files:** `src/lib.rs`, `src/extract.rs`.

- `Mode::ObjCpp`, domains `cpp` and `obj-c`; arguments `-x objective-c++ -std=c++20`, the same three flags, `args`, `cpp_args`, `obj_c_args`.
- `Walker::members` keeps the items of the other domain apart; the header becomes up to two header items of one name and location, `cpp`'s first. One without members is left out, unless both are; the `\file` comment is on both.
- A comment above an Objective-C item is read for `obj-c`, one above a C++ item for `cpp`. `\fn` and the like look in the comment's domain, then the other.

- [ ] Tests: `an_obj_cpp_header` (a namespace, a class of each, `void draw(Shape *)`: domains, both header items), `links_between_both` (`draw` links to `Shape`, a method returning `geo::Holder` to that), `an_obj_cpp_header_with_one_kind`, `extern_c_in_an_obj_cpp_header` (`cpp` and `c`).
- [ ] See them fail, implement, see all pass. README: the item in "TODO" goes. `cache_key` `"3"`. Checks as in Task 7. Review, PR; it closes #9.

## After

Bump lsdocs, build the samples with the built-in plugin, then the guide's section on `apidoc-clang`. Bump the other language plugins for Task 1 with their next change.
