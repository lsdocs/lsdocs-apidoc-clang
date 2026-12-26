# lsdocs-apidoc-clang

The lsdocs plugin documenting C, C++, Objective-C and Objective-C++ APIs from their headers, with
libclang: the `apidoc-clang` builtin, with the `c`, `cpp` and `obj-c` domains.
What it documents, its options and its domains are in the lsdocs
documentation (https://lsdocs.github.io/plugins/#apidoc-clang).

## The executable

lsdocs has the plugin built in. The `lsdocs-apidoc-clang` executable is
the same plugin on its own, for a version other than the one built into
lsdocs: `cargo binstall lsdocs-apidoc-clang`, `pip install
lsdocs-apidoc-clang` or `npm install -g @lsdocs/apidoc-clang`. Then use
it in place of the built-in with

```toml
[[plugins]]
name = "clang"
command = ["lsdocs-apidoc-clang", "run-plugin"]
```

or, without installing, `command = ["uvx", "lsdocs-apidoc-clang", "run-plugin"]`.
It has no commands. `--version` prints the plugin's version and protocol
version.

At run time it needs libclang (10 or later), found as described below;
the executable does not include it. `--version` does not load it, so a
missing libclang shows when headers are documented: the plugin reports
that it cannot load libclang and how to install it. Prebuilt executables
exist for Windows (x64, ARM64), macOS (x64, ARM64) and Linux with glibc
(x64, ARM64). There is none for Linux with musl (Alpine): a statically
linked musl executable cannot load a shared library. There, build one
with a Rust that links musl dynamically (Alpine's `apk add cargo`, or
`RUSTFLAGS="-C target-feature=-crt-static"`):
`cargo install lsdocs-apidoc-clang`.

## libclang

The plugin loads libclang (version 10 or later) when it runs; it is not
linked. **Building** lsdocs needs no LLVM; **using** this plugin (and
running its tests) needs libclang installed.

### Windows

```powershell
winget install LLVM.LLVM
```

This installs `libclang.dll` in `C:\Program Files\LLVM\bin`, where it is
found. LLVM installed with Visual Studio ("C++ Clang tools for Windows")
or Scoop is found too.

### macOS

The Command Line Tools include libclang:

```sh
xcode-select --install
```

Or use Homebrew's LLVM, which is not linked where it is looked for, so
say where it is:

```sh
brew install llvm
export LIBCLANG_PATH="$(brew --prefix llvm)/lib"
```

### Linux

| Distribution | Command |
|---|---|
| Debian, Ubuntu | `sudo apt install libclang-dev` |
| Fedora, RHEL | `sudo dnf install clang-devel` |
| Arch | `sudo pacman -S clang` |
| openSUSE | `sudo zypper install clang-devel` |
| Alpine | `apk add clang-dev` |

### Elsewhere

libclang is looked for in `LIBCLANG_PATH` (a directory, or the file
itself), then through `llvm-config` on the `PATH`, then in the usual
install directories. With several versions installed, the newest is
taken; set `LIBCLANG_PATH` to choose.

## Standard headers

libclang finds its own builtin headers (`stddef.h`, `stdint.h`, ...)
beside itself. A C++ standard library (`<string>`, `<vector>`) comes
from the system: Visual Studio's on Windows, libstdc++ or libc++ on
Linux, the SDK on macOS. If a header's includes are not found, pass
what a compiler would need in the `args` option (`-I...`,
`-isysroot ...`, `--target=...`); unparsed declarations are reported as
warnings.

Source: https://github.com/lsdocs/lsdocs-apidoc-clang. License: Apache-2.0 OR MIT.
