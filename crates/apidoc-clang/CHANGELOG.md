# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.2.0](https://github.com/lsdocs/lsdocs-apidoc-clang/compare/lsdocs-apidoc-clang/v0.1.0...lsdocs-apidoc-clang/v0.2.0) - 2026-12-19

### Added

- the lsdocs-apidoc-c and lsdocs-apidoc-cpp executables ([#25](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/25))
- record where doc comment lines are ([#22](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/22))

### Fixed

- a README for the PyPI package ([#28](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/28))
- place a doc line after its comment marker ([#23](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/23))
- parser-myst builtin and lsdocs-parser-markdown's myst dialect ([#11](https://github.com/lsdocs/lsdocs-apidoc-clang/pull/11))

### Other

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
