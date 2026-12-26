# Objective-C in `apidoc-clang`

Design for [#9](https://github.com/lsdocs/lsdocs-apidoc-clang/issues/9). Status: proposed.

## Goal

Document Objective-C headers, and the Objective-C in Objective-C++ headers, with
the plugin that documents C and C++: same settings, comments, groups, pages and
signature links. It has to work where docs are usually built, which is often a
Linux machine without Apple's headers.

Not goals: documenting `.m` and `.mm` sources, showing Swift names, finding
Apple's SDK, a second plugin or another build for it.

## Languages and settings

Two more values wherever a language is named (`extensions`, `language` in `paths`):

| Value | Parsed as | Domains |
|---|---|---|
| `objc` | `-x objective-c` | `objc` |
| `objcpp` | `-x objective-c++ -std=c++20` | `cpp` and `objc` |

- `.h` stays C unless mapped: `extensions = { h = "objc" }`. A C header with a line
  that starts with `@interface` or `@protocol` gives one warning naming the setting.
- `objc_args` holds arguments for both, after `args`. An `objcpp` header gets
  `cpp_args` too, before them.
- Both get `-fblocks -fobjc-arc -fobjc-runtime=macosx`, so blocks and `weak`
  properties parse on every platform. `objc_args` can override them.

## What is documented

The `objc` domain has what `c` has, as `cpp` does, plus:

| Directive (`objc:`, `objc:auto-`) | For | Role |
|---|---|---|
| `class` | `@interface` | `objc:class` |
| `protocol` | `@protocol` | `objc:protocol` |
| `category` | `@interface Shape (Area)` | `objc:category` |
| `method` | `- (void)draw` | `objc:meth` |
| `class-method` | `+ (instancetype)make` | `objc:meth`, `objc:class-meth` |
| `property` | `@property` | `objc:prop` |
| `ivar` | instance variables | `objc:ivar` |

`objc:type` also takes classes and protocols; `objc:obj` takes anything.

- **C in an `objc` header** (functions, enums, structs, constants, macros) is
  documented as `objc`'s, on the same page as the classes, and is `c`'s too: `c`
  roles and other projects find it. That is what `extern "C"` items of a C++
  header do.
- **C++ in an `objcpp` header** stays in `cpp`. The header is then an item of both
  domains, each with its part. Of what is neither a class of Objective-C nor
  its member, all is `cpp`'s.
- References of `objc` fall back to `c`, then `cpp`; those of `cpp` to `c`, then
  `objc`. So a C++ function that takes a `Shape *` links to the class.

## Names

- A member is `Shape.drawIn:at:`: the class, a dot, the selector with its colons.
  Directives, roles, settings and comments also take `-[Shape drawIn:at:]`,
  `+[Shape make]` and `Shape::drawIn:at:`.
- `+count` and `-count` of one class are two items. `objc:meth` prefers the
  instance method; `objc:class-meth` takes class methods only.
- A class and a protocol of one name are two items, told apart by the role.
  Members they both have share a name: a reference leads to the class's.
- **A category** is an item, `Shape(Area)`, that holds its methods. Their names are
  the class's (`Shape.area`), as code calls them. The class lists its categories,
  as a C++ template lists its specializations. A category of a class from elsewhere
  is `NSString(Trim)`, with `NSString.trimmed`.
- **A class extension** (`@interface Shape ()`) adds its members to the class. If
  the class is not documented, it is left out.

## Signatures and visibility

- As written in the header, laid out as those of C and C++, without the macros and
  attributes at the end (`NS_SWIFT_NAME(...)`, `API_AVAILABLE(...)`). An optional
  protocol member has `@optional` on a line above.
- The class, protocol, parameter and property types are links.
- The accessors clang makes for a property are not listed. One that is written
  itself is.
- Instance variables that are not `@public` are private, or protected. libclang
  does not tell, so this is read from the source.
- Deprecated by an attribute: marked so, with its message if there is one.
- A method without a comment has that of the method it overrides, in a class or
  protocol, as in C++.

## Comments

Doxygen's, as now. In addition HeaderDoc's `@abstract` and `@discussion`, which Apple's
own headers use: the first is `@brief`, the second starts a paragraph.
`\ref`, `\link` and `#name` take the names above, as do `\class`, `\protocol`,
`\category` and `\property` in a comment that is not above its item.

## Without Apple's headers

Tried with libclang 19 on Windows: with `UIKit` missing, `NS_ENUM` types are lost,
`NSString *` is reported as `int *`, and clang gives up after 20 errors, losing
the rest of the header.

1. If a `<Framework/Header.h>` is not found, the header is parsed again with a
   small stand-in, built into the plugin and never written to disk. It defines the
   common macros (`NS_ENUM`, `NS_OPTIONS`, `NS_ASSUME_NONNULL_BEGIN`,
   `NS_SWIFT_NAME`, `API_AVAILABLE`, `FOUNDATION_EXPORT`, ...) and declares the
   basic types (`NSObject`, `NSString`, `NSInteger`, ...).
2. Nothing is shown from what clang made of an unknown type: signatures, superclasses
   and property types come from the source.
3. One warning lists the missing headers. Errors in a header that lacks one are not
   reported, as they follow from it.
4. No error limit (`-ferror-limit=0`), for C and C++ as well.

With the sample, this finds every class, category, method, property and enum. Real
headers (an SDK, or GNUstep's) are used if `args` lead to them.

## Approaches considered

- **Where C declarations of an Objective-C header go.** Chosen: `objc`, and `c` too.
  Only in `c`: no doubled vocabulary, but an `NS_ENUM` would be on another page than
  the class that uses it, and every header would need two directives.
- **Categories.** Chosen: items of their own, listed by the class. Merged into the
  class: shorter pages to look through, but a category from another header, with a
  comment of its own, would vanish into the class, and one of `NSString` has no
  class to go to.
- **Which `.h` are Objective-C.** Chosen: a setting, with a warning. Guessing from the
  text: a header with only `NS_ENUM`s looks like C, so the domain of a header would
  depend on what is in it.
- **Missing headers.** Chosen: the stand-in. Requiring an SDK: exact, but docs could be
  built on macOS only.

## Order of work

All in `lsdocs-apidoc-clang`; no change of the protocol or the shared library is
expected.

1. `objc`: settings, parsing, classes, protocols, methods, properties, instance
   variables, names, signatures, C declarations, the stand-in.
2. Categories and extensions, inherited comments, HeaderDoc, deprecation, links in
   signatures.
3. `objcpp`.

Then lsdocs and the guide. Tests use a sample of headers written for them, on the
three platforms and with the oldest and newest libclang the CI has. libclang 10 was
not at hand for the trials above; its CI job is what shows whether it tells as much.
