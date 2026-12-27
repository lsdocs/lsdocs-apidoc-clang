# lsdocs-apidoc-clang

Part of [lsdocs](https://github.com/lsdocs), a documentation processor
built on an LSP-style protocol, whose parsers, transformers and renderers
are plugins.

`crates/apidoc-clang` (`lsdocs-apidoc-clang`, builtin `apidoc-clang`):
documents C, C++, Objective-C and Objective-C++ headers with libclang, one plugin for
all: each header in its language (by its extension, or a setting),
its items in the `c`, `cpp` or `obj-c` domain, their comments read as Doxygen's:
references (`\ref`, `\link`, `#name`) here, sections (`\param`) by
lsdocs-apidoc, and markup (`\code`, `\b`) by parser-myst. It writes no
pages: pages place its items with the `auto-*` directives. C++
references the `cpp` domain lacks fall back to `c`, and items in
`extern "C"` blocks are `c` targets too. libclang (10 or later) is
loaded at run time; installing it on each platform is described in
`crates/apidoc-clang/README.md`. The crate's executable,
`lsdocs-apidoc-clang`, is the plugin on its own (`src/bin`;
`crates/apidoc-clang/pyproject.toml` puts it in a PyPI package).
`examples/clang-sample` is the header library its tests (and the docs'
API pages) document.

The plugin's settings and output are described in the lsdocs
documentation (https://lsdocs.github.io, "apidoc-clang").

## Objective-C

A header is Objective-C if a setting says so; `.h` alone is C:

```toml
paths = ["include"]
extensions = { h = "obj-c" }
# or, for some: paths = [{ path = "include/kit", language = "obj-c" }]
obj_c_args = ["-DKIT=1"]  # for these headers only, after `args`
```

The domain `obj-c` has the directives and roles of `c`, and these. `obj-cpp` is
another name for it.

| Directive | Auto directive | Role |
|---|---|---|
| `obj-c:class` | `obj-c:auto-class` | `obj-c:class` |
| `obj-c:protocol` | `obj-c:auto-protocol` | `obj-c:protocol` |
| `obj-c:category` | `obj-c:auto-category` | `obj-c:category` |
| `obj-c:method` | `obj-c:auto-method` | `obj-c:meth`, `obj-c:instance-meth` |
| `obj-c:class-method` | `obj-c:auto-class-method` | `obj-c:meth`, `obj-c:class-meth` |
| `obj-c:property` | `obj-c:auto-property` | `obj-c:prop` |
| `obj-c:ivar` | `obj-c:auto-ivar` | `obj-c:ivar` |

A method is named by its class and its selector, colons included. These all name
the same one, in roles, directives, settings and comments (`\copydoc` takes the first two):

```markdown
{obj-c:meth}`Shape.drawIn:at:`
{obj-c:meth}`Shape::drawIn:at:`
{obj-c:meth}`-[Shape drawIn:at:]`
```

- If a class has both `+count` and `-count`, `+[Shape count]` and `-[Shape count]` say
  which is meant. For `Shape.count`, `obj-c:meth` leads to the one declared first; the
  other two roles take one kind only.
- `-[Shape name]` is also the property `name` if there is no such method. In a pattern of
  the settings it is both.
- In comments, `-[Shape drawIn:at:]` is a link without a command. `\protocol`,
  `\category` and `\property` name what a comment documents, like `\class` and `\fn`.
- Functions, enums and other C in such a header are items of `obj-c`, and roles of
  `c` find them too.
- Signatures show no attributes after the name, nor macros named in capitals
  (`NS_SWIFT_NAME(...)`, `API_AVAILABLE(...)`). The accessors of a property are shown only if they are
  written out.
- Instance variables that are not `@public` are protected, or private.
- A reference to a class and a protocol of one name leads to the class;
  `obj-c:protocol` leads to the protocol.
- Methods and properties that a macro of the project's own declares are documented if
  there is a doc comment above it.
- A category is an item of its own, `Shape(Area)`, that its class lists. Its methods
  are named as the class's: `Shape.area`. One the class or an earlier category
  declares too is only there. Categories of one name are one.
- The members of a class extension (`@interface Shape ()`) are the class's. If the
  class is not documented, neither are they.
- A method or property without a comment has that of the same one in a class its
  class is based on, or else in a protocol, or else in a category of these classes or
  its protocols.
- What an attribute or a macro such as `API_DEPRECATED("Use b.", ...)` deprecates is
  marked so, with the reason if there is one.
- `@abstract` and `@discussion` are read as `@brief` and `@details`.

Apple's headers need not be there. Without them the plugin puts in a small stand-in
for the common macros and types (`NS_ENUM`, `NSString`), and warns once of the
headers it did not find. To have the types of a framework known, give clang its
headers, with `-isysroot`, `-F` or `-isystem` in `obj_c_args`; `@import` needs
`-fmodules` too.

### Objective-C++

A header of both is `obj-cpp`:

```toml
extensions = { h = "obj-c", hh = "obj-cpp" }
```

- Its classes, protocols and categories are items of `obj-c`; all else, C too, is of
  `cpp`. Place them with `cpp:auto-header` and `obj-c:auto-header`, or their own
  directives. It has a header item in each of the two domains, or in only one if there
  is nothing for the other.
- It is read as C++20, with `args`, then `cpp_args`, then `obj_c_args`, but for a
  `-std` of C in those.
- Types in signatures and names in comments lead to the items of either. If both have
  an item of the name, one of the domain the comment is in goes first.
- `\class Shape` or `\fn Shape::draw` in a comment that is not above its item names
  what is nearest to the comment, C++ first; `-[Shape draw]` names the method.
- Only what is in `extern "C"` is also found by the roles of `c`.

## Groups

A line of its own in a doc comment tags the item with groups, as
Doxygen's do:

```cpp
/**
 * Converts to pixels.
 * \ingroup helpers
 */
double to_px(double mm);
```

`cpp:auto-group` places the items of a group on a page. In a namespace's own
doc comment it places those among its members, so the comment can
lay them out under its headings; members it places are not listed again.
The setting `groups` gives items without a tag their groups, by pattern:

```toml
groups = { helpers = ["geo::to_*"] }
```

`\ingroup a b` names several groups, `\group name` one whose name may hold
spaces. `c:auto-group` places a group's C items.

The items between `@{` and `@}` are in the group the braces open:

```cpp
/** \defgroup helpers Helpers
 * @{ */
double to_px(double mm);
double to_mm(double px);
/** @} */
```

The title and text of a `\defgroup`, `\addtogroup` or `\weakgroup` are shown before
the group's items; `:no-text:` leaves them out. If several comments give one, it
is that of the first header by path; in a doc comment, one of the same header
comes before it. A group whose text places other groups needs no items. The comment that defines a group is no item's, nor is one with `\file`,
`\dir`, `\page`, `\mainpage` or `\name`, even right above a declaration
or its comment.

## Options of the auto directives

```markdown
:::{cpp:auto-class} geo::Shape
:with-summary:
:dialect-preset: doxygen
:::
```

- `:with-summary:` puts tables of the members, or of a group's items, before
  them: each name with a link and the first paragraph of its doc comment.
  With `:no-members:`, only the tables are shown.
- `:dialect-preset:` says how the doc comments shown are read, whatever the
  settings say: `plain`, `google`, `numpy`, `sphinx`, `doxygen` or `jsdoc`.
  `sphinx` is written in reStructuredText, `doxygen` and `jsdoc` in
  Markdown, and the others in the markup set.

The setting `auto_directive_defaults` gives them another default, for both
domains or, as here, for one:

```toml
[auto_directive_defaults.cpp]
with-summary = true
dialect-preset = "doxygen"
```

`:no-summary:` and `:with-members:` deviate from it on one directive.

## Generated pages

With the setting `pages`, the plugin makes the pages of the API:

```toml
paths = ["include"]

[pages]
root = "api"             # required: the directory of the pages
split = "class"          # a page per module (default), class or item
markup = "md"            # of the built-in templates, or "rst"
# templates = "templates"  # a directory of your own Jinja templates
exclude = ["geo::io"]
```

C and C++ each have a directory. A header has a page for what is in no
namespace (`api/c/geo/vec.h/index`), and a namespace has one for what every
header puts in it (`api/cpp/geo/index`); with `split = "class"` the class
`geo::Circle` is on `api/cpp/geo/Circle`.

A template places items with the auto directives, `{{ auto(item) }}`; yours
are files named for what a page is about, such as `module.md.jinja`,
`class.md.jinja` or `item.md.jinja`. A pattern in `exclude` that fits a
module leaves out the pages below it too.

A page you write at the path of a generated one takes its place, and links
to an item go to the written page that places it. Excluding a header leaves
its namespaces: exclude them by their names.

## References

`\ref name`, `\link name text \endlink` and `#name` are references to an
item; one that finds nothing is a warning. `\ref` and `\link` also find a
section (`\section name title`, `\subsection`, `\subsubsection`,
`\paragraph`) or an `\anchor name` in the comments of the headers.

In text, `name()`, `::name` and `a::b` link to the item of that name in the
scope of the comment or one around it, and stay text if there is none. In
inline code (`` `name()` ``) they always stay text.

## A header's own comment

The comment with `\file` documents the header:

```c
/** \file
 * Vectors, and how to add them.
 */
```

It is on the header's generated page. On a page of your own,
`c:auto-header` places the header with what it declares outside of
namespaces, or without that if it has `:no-members:`:

```markdown
:::{c:auto-header} geo/vec.h
:no-members:
:::
```

The name is the one it is included by, or, for an entry of `paths` with a
`module`, that module's. `c:obj` (`cpp:obj` for a C++ header) and `\ref`
link to the header by it, unless
it is also that of a member (`h` of `struct rect`, and `rect.h`).

## Specializations

A specialization of a class, struct, union or variable template that has a
doc comment is an item of its own, with its members. Its name is the one it
is written with, and the spaces in it make no difference:

```markdown
:::{cpp:auto-struct} geo::Vec<bool>
:::

{cpp:struct}`geo::Vec<T*>`, {cpp:func}`Vec<bool>::at`
```

The template lists them, linked if they are on a page. One of a template from
elsewhere (`template <> struct std::hash<Id>`) is in that namespace, `std`.
One without a doc comment is left out, and so are instantiations
(`template struct Vec<int>;`). A specialization of a function is an overload
of it.

## Types in signatures

The types and concepts a signature names are links to where they are
documented: in these headers, or in another project whose inventory
ext-ref reads. Others stay text. `Vec<bool>` leads to the specialization if
that is documented, or else to `Vec`. A macro that stands for a type is no
link to it (`#define RESULT geo::Id`).

## Images

`image_root` is the directory of the images the comments name by a relative
path, itself relative to the project or absolute:

```toml
paths = ["include"]
image_root = "docs/images"
```

`\image html flow.png "The flow" width=400px` on a line of its own is a
figure with a caption, and `\image{inline} html icon.png` an image in the
sentence. Those for other formats (`latex`, `rtf`) are left out. An absolute
path needs no `image_root`. Images from outside the docs are copied to the
output.

## Documentation from elsewhere

A comment that names an item documents that item, wherever it is in the
header:

```cpp
/** \fn double to_px(double mm)
 * Converts to pixels.
 */
```

`\var`, `\def`, `\typedef`, `\class`, `\struct`, `\union`, `\enum`,
`\namespace` and `\concept` do the same. A name the header does not declare
is a warning.

`\copydoc name` puts in the documentation of another item, `\copybrief name`
its first paragraph and `\copydetails name` the rest. They copy from a private
or hidden item too, as you name it yourself.

An item declared in several headers is documented where the first of them
in `paths` declares it, with the first comment one has. A class or struct is
documented where it is defined, if a header does.

## What is left out

What is between `\cond` and `\endcond` is private, be it declarations or
part of a comment: it is shown only with the setting `private`. The same
goes for an item with `\private`, and for the text from `\internal` to
`\endinternal`. An overload can be private on its own.

## Known limitations

- Overloads are one item, with the signature and the comment of each: a
  link goes to them all.
- A header held by several entries is named by the outermost one, and
  only directories no other directory holds are include directories: a
  nested entry sets its `language`, `doc_format` and `doc_style` and
  nothing else.
- `\ref` finds the sections and anchors of the headers' comments, not
  those of pages.
- Doxygen's markup (`\c`, `\code`, `\section`) is read by parser-myst alone: with
  another Markdown parser, or `doc_format = "rst"`, it is shown as text.
- In a directory of `paths`, only files whose extension `extensions`
  (or the defaults) maps are documented: files with no extension cannot
  be, and an entry's `language` does not add unmapped ones (list such a
  file on its own, with a `language`).
- A specialization a signature names (`Vec<bool>`) is found as it is
  written: `Vec<Id>` is not the documented `Vec<geo::Id>`, and leads to
  `Vec`, or to a `Vec<Id>` whose `Id` is another one.
- The type an enum is made of (`enum E : byte`) and the concept of an
  `auto` that is returned are no links: libclang does not tell of them.
- The concepts that constrain a template are links only with a libclang
  that tells of them: 10 does not.
- Of what a macro of the project's own declares (`NAMED(add);`), functions, methods,
  variables and typedefs are documented if there is a doc comment above it, which is
  that of each. Structs, classes, enums and templates of variables are not. Their
  signatures are printed by libclang, which leaves out some of what is written, such as
  `inline`, and the types in them are no links.
- The executable has no prebuilt release for Linux with musl: a
  static musl binary cannot load libclang (`cargo install` with a
  dynamically linked musl works).
