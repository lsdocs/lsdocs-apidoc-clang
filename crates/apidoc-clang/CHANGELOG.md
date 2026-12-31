# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.2.0](https://github.com/lsdocs/lsdocs-apidoc-clang/compare/lsdocs-apidoc-clang/v0.1.0...lsdocs-apidoc-clang/v0.2.0) - 2026-12-31

### Added

- mark the parts of an API item ([#100](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/100))
- document what a macro declares, and find more comments ([#89](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/89))
- mark what attributes deprecate in C and C++ ([#86](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/86))
- show the title and text of a \defgroup in auto-group ([#79](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/79))
- Objective-C++ headers ([#65](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/65))
- Objective-C categories, class extensions and inherited comments ([#64](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/64))
- Objective-C headers ([#63](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/63))
- types in signatures are links ([#61](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/61))
- document specializations and variable templates ([#60](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/60))
- warnings about doc comments name the header ([#58](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/58))
- images in doc comments ([#57](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/57))
- show a header's own comment ([#56](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/56))
- document C++20 concepts ([#55](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/55))
- read automatic links, and references to sections and anchors ([#54](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/54))
- show the comment of every overload ([#51](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/51))
- generate API pages and notice new files ([#48](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/48))
- read comments that are for other lines ([#46](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/46))
- [**breaking**] leave Doxygen's markup to the parser ([#40](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/40))
- groups ([#36](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/36))
- [**breaking**] syntax keys on paths; Doxygen constructs become nodes ([#34](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/34))
- [**breaking**] one apidoc-clang plugin for C and C++ ([#29](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/29))
- the lsdocs-apidoc-c and lsdocs-apidoc-cpp executables ([#25](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/25))
- record where doc comment lines are ([#22](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/22))

### Fixed

- a visible declaration comes before a hidden one ([#99](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/99))
- hidden comments are not shown elsewhere ([#96](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/96))
- what later headers say of an item is not lost ([#94](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/94))
- a comment from another file says where it is ([#91](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/91))
- roles of methods find a property by its getter ([#87](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/87))
- constructors of templates, requires-expressions, and roles across languages ([#82](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/82))
- names of methods in settings, and their signs ([#78](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/78))
- whole signatures of functions that return a decltype or have a condition ([#66](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/66))
- work with old versions of libclang, and test them ([#59](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/59))
- notice changes of included headers ([#49](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/49))
- read titled references and links over lines ([#45](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/45))
- hide internal text, not its item ([#44](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/44))
- keep comments of groups and files out of items ([#42](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/42))
- keep indentation in comments without leading stars ([#41](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/41))
- count the group tags of every overload ([#38](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/38))
- a README for the PyPI package ([#28](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/28))
- place a doc line after its comment marker ([#23](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/23))
- parser-myst builtin and lsdocs-parser-markdown's myst dialect ([#11](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/11))

### Other

- bump lsdocs-apidoc and document the directive options ([#47](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/47))
- lay out the sample's API pages by group ([#37](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/37))
- apidoc's hooks in the generate stage, with priorities ([#21](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/21))
- apidoc's stages ([#20](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/20))
- [**breaking**] collections and typed syntax items ([#19](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/19))
- build on the hook API ([#17](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/17))
- *(apidoc-clang)* protocol 1.0-rc.1, project root in tests ([#13](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/13))

## [0.1.0](https://github.com/lsdocs/lsdocs-apidoc-clang/releases/tag/lsdocs-apidoc-clang/v0.1.0) - 2026-11-23

### Added

- release automation ([#3](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/3))
- *(apidoc-plugin)* reject unknown settings
- *(host)* plugin settings in .config/ (Phase 13)
- *(apidoc-clang)* C and C++ API documentation with libclang (Phase 12c)

### Fixed

- settings of the wrong kind are errors; stale options wording

### Other

- plugin settings in .config/
