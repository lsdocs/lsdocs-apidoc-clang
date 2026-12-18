# lsdocs-apidoc-clang

Part of [lsdocs](https://github.com/lsdocs), a documentation processor
built on an LSP-style protocol, whose parsers, transformers and renderers
are plugins.

`crates/apidoc-clang` (`lsdocs-apidoc-clang`, builtins `apidoc-c` and
`apidoc-cpp`): documents C and C++ headers with libclang, in the `c` and
`cpp` domains, Doxygen comments as Markdown. libclang (10 or later) is
loaded at run time; installing it on each platform is described in
`crates/apidoc-clang/README.md`. The crate's executables,
`lsdocs-apidoc-c` and `lsdocs-apidoc-cpp`, are the plugins on their own
(`src/bin`; their PyPI packages are `packaging/lsdocs-apidoc-c` and
`packaging/lsdocs-apidoc-cpp`). `examples/clang-sample` is the header
library its tests (and its API pages) document.

The plugin's settings and output are described in the lsdocs
documentation (https://lsdocs.github.io, "apidoc-c and apidoc-cpp").

## Known limitations

- Problems lsdocs finds in doc comments point into the header only for
  comments whose lines the extractor passes on unchanged: comments with
  Doxygen commands it rewrote, a file's `@file` comment and a comment
  inherited from an overridden method are reported without a place.
- C++20 concepts are not documented (the `clang` crate knows libclang
  10's cursor kinds; newer ones are `NotImplemented`).
- Overloads are one item: every signature, but the first documented
  overload's comment only.
- Template specializations are left out.
- Types in signatures are text, not links.
- The executables have no prebuilt release for Linux with musl: a
  static musl binary cannot load libclang (`cargo install` with a
  dynamically linked musl works).

## TODO

- [ ] C++20 concepts, specializations, per-overload comments, linked
      types.
- [ ] Objective-C (and Objective-C++): libclang parses them too; an
      `apidoc-objc` with an `objc` domain (classes, protocols,
      categories, methods by selector) would fit the same crate.
