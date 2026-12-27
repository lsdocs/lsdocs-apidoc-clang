//! Headers to API items, with libclang.
//!
//! Each header is parsed on its own (a translation unit), in its language,
//! and what it declares itself (not what it includes) is documented: a
//! module item per header, its namespaces, records, enums, functions, variables,
//! type aliases and macros, named without the header.

mod obj_c;

use std::borrow::Cow;
use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use clang::diagnostic::Severity as ClangSeverity;
use clang::source::{File, SourceLocation};
use clang::token::TokenKind;
use clang::{Accessibility, Entity, EntityKind, Index, TranslationUnit, Unsaved};
use lsdocs_apidoc::index::{end_of_arguments, split_name};
use lsdocs_apidoc::{
    DocNode, DocSpan, Item, ItemKind, Location, RecordedNode, Signature, Visibility, placeholder,
};
use lsdocs_plugin_sdk::protocol::{Diagnostic, Severity};
use serde::Deserialize;
use serde_json::Value;

use lsdocs_apidoc_plugin::{GroupDocs, Language, Run};

use crate::Lang;
use crate::macros::Macros;
use crate::marks::{Marks, Named, bare, may_name};
use crate::overloads;
use crate::stand_in;
use crate::text::{self, Of, Stop};
pub(crate) use obj_c::IN_C;

/// libclang allows one `Clang` at a time in a process.
static CLANG: Mutex<()> = Mutex::new(());

/// libclang, kept loaded until the process ends: `Clang` unloads it when
/// dropped, and LLVM's exit handlers then crash the process (seen on
/// Windows).
static LOADED: OnceLock<Arc<clang_sys::SharedLibrary>> = OnceLock::new();

/// How to install libclang, for the error when it cannot be loaded.
const INSTALL: &str = "apidoc-clang needs libclang (10 or later): `winget install LLVM.LLVM` (Windows), \
`xcode-select --install` or `brew install llvm` (macOS), `apt install libclang-dev` (Debian, Ubuntu), \
`dnf install clang-devel` (Fedora), `pacman -S clang` (Arch); set LIBCLANG_PATH to the directory \
holding it if it is elsewhere";

/// One entry of the `paths` option.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub(crate) enum Entry {
    /// A header, or a directory of headers.
    Path(String),
    /// A header or directory, with its module's name (or prefix) and its
    /// headers' language.
    Table {
        /// The path.
        path: String,
        /// The module's name, or the prefix of the directory's.
        #[serde(default)]
        module: Option<String>,
        /// The language of every header at or below the path (see
        /// [`Mode`]).
        #[serde(default)]
        language: Option<String>,
    },
}

impl Entry {
    fn path(&self) -> &str {
        match self {
            Entry::Path(path) | Entry::Table { path, .. } => path,
        }
    }

    fn module(&self) -> Option<&str> {
        match self {
            Entry::Path(_) => None,
            Entry::Table { module, .. } => module.as_deref(),
        }
    }
}

/// The language a header is parsed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Mode {
    C,
    Cpp,
    ObjC,
    ObjCpp,
}

/// What of a header a [`Walker`] documents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    All,
    /// Classes, protocols and categories of Objective-C.
    ObjC,
    /// All else.
    Rest,
}

impl Mode {
    /// The names settings have for them, for errors.
    const NAMES: &str = "`c`, `cpp`, `obj-c` or `obj-cpp`";

    /// The one a settings value names.
    fn named(name: &str) -> Option<Self> {
        match name {
            "c" => Some(Mode::C),
            "cpp" => Some(Mode::Cpp),
            "obj-c" => Some(Mode::ObjC),
            "obj-cpp" => Some(Mode::ObjCpp),
            _ => None,
        }
    }

    /// The languages its items are documented in, and which of them in each.
    fn parts(self) -> &'static [(Lang, Part)] {
        match self {
            Mode::C => &[(Lang::C, Part::All)],
            Mode::Cpp => &[(Lang::Cpp, Part::All)],
            Mode::ObjC => &[(Lang::ObjC, Part::All)],
            Mode::ObjCpp => &[(Lang::Cpp, Part::Rest), (Lang::ObjC, Part::ObjC)],
        }
    }

    /// Whether Objective-C may be in it.
    fn has_obj_c(self) -> bool {
        matches!(self, Mode::ObjC | Mode::ObjCpp)
    }
}

/// The plugin's own settings.
#[derive(Debug, Default)]
pub(crate) struct Settings {
    /// What to document, each with the language it sets, if any.
    entries: Vec<(Entry, Option<Mode>)>,
    /// Arguments for every header.
    args: Vec<String>,
    /// Arguments for C headers.
    c_args: Vec<String>,
    /// Arguments for C++ headers.
    cpp_args: Vec<String>,
    /// Arguments for Objective-C headers.
    obj_c_args: Vec<String>,
    /// Header extensions (without the dot) and their languages, over the
    /// defaults.
    extensions: BTreeMap<String, Mode>,
    /// Whether to show internal text: the framework's `private`.
    internal: bool,
}

impl Settings {
    /// The settings in `options` (the plugin's settings whole).
    pub(crate) fn read(options: &Value) -> Result<Self, String> {
        let entries: Vec<Entry> = match options.get("paths") {
            Some(paths) => serde_json::from_value(paths.clone()).map_err(|e| {
                format!(
                    "`paths` must be a list of paths or {{ path, module, language }} tables: {e}"
                )
            })?,
            None => return Err("the `paths` option is missing".into()),
        };
        let entries = entries
            .into_iter()
            .map(|entry| {
                let language = match &entry {
                    Entry::Table {
                        language: Some(name),
                        path,
                        ..
                    } => Some(Mode::named(name).ok_or_else(|| {
                        format!(
                            "`paths`: the language of `{path}` must be {}, not `{name}`",
                            Mode::NAMES
                        )
                    })?),
                    _ => None,
                };
                Ok((entry, language))
            })
            .collect::<Result<_, String>>()?;
        let strings = |key: &str| -> Result<Vec<String>, String> {
            match options.get(key) {
                Some(value) => serde_json::from_value(value.clone())
                    .map_err(|e| format!("`{key}` must be a list of strings: {e}")),
                None => Ok(Vec::new()),
            }
        };
        let mut extensions = BTreeMap::new();
        if let Some(table) = options.get("extensions") {
            let table: BTreeMap<String, String> = serde_json::from_value(table.clone())
                .map_err(|e| format!("`extensions` must map extensions to {}: {e}", Mode::NAMES))?;
            for (extension, name) in table {
                let language = Mode::named(&name).ok_or_else(|| {
                    format!(
                        "`extensions`: `{extension}` must map to {}, not `{name}`",
                        Mode::NAMES
                    )
                })?;
                extensions.insert(extension.trim_start_matches('.').to_owned(), language);
            }
        }
        Ok(Self {
            entries,
            internal: options.get("private").and_then(Value::as_bool) == Some(true),
            args: strings("args")?,
            c_args: strings("c_args")?,
            cpp_args: strings("cpp_args")?,
            obj_c_args: strings("obj_c_args")?,
            extensions,
        })
    }

    /// The language of headers ending in `.extension`, by `extensions` or
    /// the defaults.
    fn by_extension(&self, extension: &str) -> Option<Mode> {
        self.extensions.get(extension).copied().or(match extension {
            "h" => Some(Mode::C),
            "hh" | "hpp" | "hxx" | "h++" | "ipp" | "tpp" => Some(Mode::Cpp),
            _ => None,
        })
    }

    /// The language of the header at `full` (under `root`): that of the
    /// closest `paths` entry at or above it naming one, else its
    /// extension's.
    fn language(&self, root: &Path, full: &Path) -> Option<Mode> {
        self.entries
            .iter()
            .filter_map(|(entry, language)| {
                let at = root.join(entry.path());
                full.starts_with(&at)
                    .then_some(*language)
                    .flatten()
                    .map(|l| (at.components().count(), l))
            })
            .max_by_key(|(depth, _)| *depth)
            .map(|(_, l)| l)
            .or_else(|| self.by_extension(extension(full)))
    }

    /// The compiler arguments of the headers of `mode`, include directories
    /// `includes` among them.
    fn arguments(&self, mode: Mode, includes: &[PathBuf]) -> Vec<String> {
        // Blocks and `weak` need these where they are no default.
        const OBJ_C: [&str; 3] = ["-fblocks", "-fobjc-arc", "-fobjc-runtime=macosx"];
        let own: &[&str] = match mode {
            Mode::C => &["-x", "c", "-std=c17"],
            Mode::Cpp => &["-x", "c++", "-std=c++20"],
            Mode::ObjC => &["-x", "objective-c"],
            Mode::ObjCpp => &["-x", "objective-c++", "-std=c++20"],
        };
        let own = own.iter().chain(OBJ_C.iter().filter(|_| mode.has_obj_c()));
        let mut arguments: Vec<String> = own.map(|a| (*a).to_owned()).collect();
        // It would stop reading the header after so many.
        arguments.push("-ferror-limit=0".to_owned());
        arguments.extend(includes.iter().map(|d| format!("-I{}", d.display())));
        arguments.extend(self.args.iter().cloned());
        let of_language: &[&Vec<String>] = match mode {
            Mode::C => &[&self.c_args],
            Mode::Cpp => &[&self.cpp_args],
            Mode::ObjC => &[&self.obj_c_args],
            Mode::ObjCpp => &[&self.cpp_args, &self.obj_c_args],
        };
        // `-std=gnu11` is for the headers without C++.
        let is_of_c = |a: &str| {
            let standard = a.trim_start_matches('-').strip_prefix("std=");
            standard.is_some_and(|s| !s.contains("++"))
        };
        let of_language = of_language.iter().copied().flatten();
        let of_language = of_language.filter(|a| mode != Mode::ObjCpp || !is_of_c(a));
        arguments.extend(of_language.cloned());
        arguments
    }
}

/// Extensions of files that look like headers (included sources,
/// module interfaces) but have no default language: a directory walk
/// reports them, as it skips them, so `extensions` can map them.
const HEADER_LIKE: &[&str] = &["inl", "inc", "ixx", "cppm", "tcc", "txx", "icc"];

/// A file's extension, without the dot (empty if none).
fn extension(path: &Path) -> &str {
    path.file_name()
        .and_then(|n| n.to_str())
        .and_then(|n| n.rsplit_once('.'))
        .map_or("", |(_, e)| e)
}

/// What extraction found.
#[derive(Debug, Default)]
pub(crate) struct Found {
    pub items: Vec<Item>,
    /// What describes the groups.
    pub groups: Vec<GroupDocs>,
    pub files: Vec<String>,
    /// The directories walked, and what is not there yet: a change to one
    /// is a reason to extract again.
    pub looked_for: Vec<String>,
    pub diagnostics: Vec<Diagnostic>,
}

/// An entry of `paths` that exists.
struct Place<'a> {
    /// Its path on disk.
    full: PathBuf,
    /// The number of components of `full`: the outermost entry has the
    /// fewest.
    depth: usize,
    /// Whether it is a directory.
    dir: bool,
    /// The path as written.
    path: &'a str,
    /// Its `module`.
    module: Option<&'a str>,
}

impl Place<'_> {
    /// The path as written, `/`-separated, with no trailing separator.
    fn shown_path(&self) -> String {
        self.path
            .replace('\\', "/")
            .trim_end_matches('/')
            .to_owned()
    }
}

/// A header to document.
struct Header {
    /// Its path on disk.
    full: PathBuf,
    /// Its path from the project directory, `/`-separated.
    shown: String,
    /// Its module's name.
    module: String,
    /// How it is included: its path in the directory given.
    include: String,
}

impl Header {
    /// The header at `full`, named by the outermost entry holding it (a
    /// directory has its files, a file itself), as part of that entry.
    fn of(places: &[Place], full: PathBuf) -> Self {
        let owner = places
            .iter()
            .filter(|p| {
                if p.dir {
                    full.starts_with(&p.full)
                } else {
                    full == p.full
                }
            })
            .min_by_key(|p| p.depth);
        match owner {
            Some(owner) if owner.dir => {
                let rel = full
                    .strip_prefix(&owner.full)
                    .map(|r| {
                        r.components()
                            .map(|c| c.as_os_str().to_string_lossy())
                            .collect::<Vec<_>>()
                            .join("/")
                    })
                    .unwrap_or_default();
                Self {
                    shown: format!("{}/{rel}", owner.shown_path()),
                    // Named by its file, extension and all: a header
                    // `geo.hpp` and a namespace `geo` are two items.
                    module: match owner.module {
                        Some(prefix) => format!("{prefix}/{rel}"),
                        None => rel.clone(),
                    },
                    include: rel,
                    full,
                }
            }
            owner => {
                let path = owner.map_or("", |o| o.path);
                let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
                Self {
                    shown: path.replace('\\', "/"),
                    module: owner.and_then(|o| o.module).unwrap_or(file).to_owned(),
                    include: file.to_owned(),
                    full,
                }
            }
        }
    }
}

/// Documents the headers `settings` name (relative to `root`), each in
/// its language.
pub(crate) fn extract(settings: &Settings, root: &Path, run: &Run) -> Result<Found, String> {
    let _guard = CLANG.lock().unwrap_or_else(PoisonError::into_inner);
    let clang = clang::Clang::new().map_err(|e| format!("cannot load libclang: {e}. {INSTALL}"))?;
    if let Some(library) = clang_sys::get_library() {
        let _ = LOADED.set(library);
    }
    let index = Index::new(&clang, false, false);
    let mut found = Found::default();
    let mut headers: Vec<Header> = Vec::new();
    // Skipped files, by extension, to warn about.
    let mut unmapped: BTreeMap<String, Vec<(String, PathBuf)>> = BTreeMap::new();
    let mut places: Vec<Place> = Vec::new();
    for (entry, _) in &settings.entries {
        let full = root.join(entry.path());
        if full.is_dir() || full.is_file() {
            places.push(Place {
                depth: full.components().count(),
                dir: full.is_dir(),
                full,
                path: entry.path(),
                module: entry.module(),
            });
        } else {
            found.looked_for.push(entry.path().to_owned());
            found.diagnostics.push(problem(format!(
                "{}: no such file or directory",
                entry.path()
            )));
        }
    }
    // A directory inside another is no include directory of its own.
    let mut include_dirs: Vec<PathBuf> = Vec::new();
    for place in places.iter().filter(|p| p.dir) {
        let nested = places
            .iter()
            .any(|o| o.dir && o.full != place.full && place.full.starts_with(&o.full));
        if !nested && !include_dirs.contains(&place.full) {
            include_dirs.push(place.full.clone());
        }
    }
    for place in &places {
        if place.dir {
            let mut files = Vec::new();
            let mut dirs = Vec::new();
            walk(&place.full, "", &mut files, &mut dirs);
            files.sort();
            for rel in dirs {
                let shown = format!("{}/{rel}", place.shown_path());
                found
                    .looked_for
                    .push(shown.trim_end_matches('/').to_owned());
            }
            for rel in files {
                let full = place.full.join(&rel);
                // Only files whose extension maps to a language are
                // headers; header-like ones that do not are reported.
                if settings.by_extension(extension(Path::new(&rel))).is_none() {
                    let ext = extension(Path::new(&rel));
                    if HEADER_LIKE.contains(&ext) {
                        let shown = format!("{}/{rel}", place.shown_path());
                        unmapped
                            .entry(ext.to_owned())
                            .or_default()
                            .push((shown, full));
                    }
                    continue;
                }
                headers.push(Header::of(&places, full));
            }
        } else {
            headers.push(Header::of(&places, place.full.clone()));
        }
    }
    // Each header once (the outermost entry naming it names it), in its
    // language; a listed file with none skipped, by extension.
    let mut documented: HashSet<PathBuf> = HashSet::new();
    let mut found_files: HashSet<PathBuf> = HashSet::new();
    let mut seen = HashSet::new();
    let mut named = Vec::new();
    let mut openings = BTreeMap::new();
    let labels = RefCell::default();
    // Headers of Objective-C that are parsed as C or C++, by extension.
    let mut objective_c: BTreeMap<(Mode, String), Vec<String>> = BTreeMap::new();
    // The files of those of both C++ and Objective-C.
    let mut mixed: HashSet<String> = HashSet::new();
    // What headers of Objective-C include that is not there.
    let mut missing: BTreeSet<String> = BTreeSet::new();
    let mut included: BTreeSet<PathBuf> = BTreeSet::new();
    let total = headers.len();
    // The names of the headers, by where they are.
    let mut names = HashMap::new();
    for header in &headers {
        names
            .entry(real(&header.full))
            .or_insert_with(|| header.shown.clone());
    }
    let others = Others {
        root: plain(root),
        names,
        read: RefCell::default(),
    };
    let again = Again::default();
    for (done, header) in headers.into_iter().enumerate() {
        if run.cancelled() {
            return Err("cancelled".to_owned());
        }
        run.progress(
            "Parsing headers",
            Some(u8::try_from(done * 100 / total).unwrap_or(100)),
        );
        if !documented.insert(header.full.clone()) {
            continue;
        }
        let Some(mode) = settings.language(root, &header.full) else {
            unmapped
                .entry(extension(&header.full).to_owned())
                .or_default()
                .push((header.shown, header.full));
            continue;
        };
        let source = match std::fs::read_to_string(&header.full) {
            Ok(s) => s,
            Err(e) => {
                found
                    .diagnostics
                    .push(problem(format!("{}: {e}", header.shown)));
                continue;
            }
        };
        found.files.push(header.shown.clone());
        found_files.insert(header.full.clone());
        // libclang's binding cannot say that no lines are inactive, so there
        // are some.
        let conditional = source.contains("#if") || source.contains("# ");
        let unsaved =
            conditional.then(|| Unsaved::new(&header.full, format!("{source}\n#if 0\n#endif\n")));
        let mut unsaved = Vec::from_iter(unsaved);
        let mut arguments = settings.arguments(mode, &include_dirs);
        let parse = |unsaved: &[Unsaved], arguments: &[String]| {
            index
                .parser(&header.full)
                .unsaved(unsaved)
                .arguments(arguments)
                .detailed_preprocessing_record(true)
                .skip_function_bodies(true)
                .keep_going(true)
                .parse()
        };
        let mut parsed = parse(&unsaved, &arguments);
        let mut lacking = Vec::new();
        if mode.has_obj_c()
            && let Ok(tu) = &parsed
        {
            lacking = stand_in::missing(tu);
            if !lacking.is_empty() {
                let text = stand_in::text(tu, &source);
                let path = stand_in::path(root);
                arguments.extend(["-include".to_owned(), path.display().to_string()]);
                unsaved.push(Unsaved::new(path, text));
                parsed = parse(&unsaved, &arguments);
            }
        }
        let is_whole = lacking.is_empty();
        missing.extend(lacking);
        let tu = match parsed {
            Ok(tu) => tu,
            Err(e) => {
                found.diagnostics.push(problem(format!(
                    "{}: libclang cannot parse it: {e}",
                    header.shown
                )));
                continue;
            }
        };
        let errors = errors(&tu, &header);
        if !mode.has_obj_c() && errors.iter().any(|e| e.starts_objective_c(&source)) {
            let key = (mode, extension(&header.full).to_owned());
            objective_c
                .entry(key)
                .or_default()
                .push(header.shown.clone());
        } else if is_whole {
            // Those of one that is not follow from what it lacks.
            let errors = errors.into_iter().map(|e| problem(e.message));
            found.diagnostics.extend(errors);
        }
        let dirs = search_dirs(&settings.arguments(mode, &include_dirs), root);
        included.extend(includes(&tu, &dirs, root));
        let inactive = conditional
            .then(|| tu.get_file(&header.full))
            .flatten()
            .map(|file| skipped(&file))
            .unwrap_or_default();
        let marks = Marks::read(&source, &inactive);
        let selectors = mode.has_obj_c().then(|| obj_c::selectors(&tu));
        let active = crate::obj_c::active(&source, &inactive);
        let macros = Macros::of(&tu);
        let commented = macros.commented(&source);
        // Each of its languages has a header of its own, of one name.
        let mut parts = Vec::new();
        let mut comments = Vec::new();
        for &(lang, part) in mode.parts() {
            let mut walker = Walker {
                lang,
                part,
                obj_c: mode.has_obj_c(),
                shown: &header.shown,
                others: &others,
                again: &again,
                source: &source,
                internal: settings.internal,
                seen: &mut seen,
                marks: marks.clone(),
                taken: RefCell::default(),
                commented: commented.clone(),
                of_macros: RefCell::default(),
                forward: RefCell::default(),
                elsewhere: RefCell::default(),
                unplaced: OnceCell::new(),
                labels: &labels,
                openings: &mut openings,
                scopes: Vec::new(),
                selectors: selectors.clone(),
                active: &active,
                macros: &macros,
            };
            // The header is a module, not part of its members' names.
            let mut item = Item::new(ItemKind::Module, vec![header.module.clone()]);
            item.domain = Some(lang.domain().to_owned());
            item.construct = Some("header".to_owned());
            item.signature = Some(text_signature(format!("#include \"{}\"", header.include)));
            if let Some(doc) = text::file_comment(&source, settings.internal)
                .filter(|(_, (_, end))| !marks.hides(last_line(&source, *end)))
                .and_then(|(text, range)| walker.doc(&text, Some(range), Of::File))
            {
                doc.set(&mut item);
            }
            item.location = Some(Location {
                file: header.shown.clone(),
                line: Some(1),
            });
            item.members = walker.members(&tu.get_entity(), &[], false);
            if lang == Lang::ObjC {
                if part == Part::All {
                    obj_c::mark_c(&mut item.members);
                }
                obj_c::classes_first(&mut item.members);
            }
            if !is_whole {
                stand_in::forget_types(&mut item.members);
            }
            // One for all its languages.
            if parts.is_empty() {
                found.groups.extend(walker.groups());
            }
            comments.push(walker.named());
            parts.push(item);
        }
        for i in 0..marks.named.len() {
            let read: Vec<_> = comments
                .iter_mut()
                .map(|c| std::mem::take(&mut c[i]))
                .collect();
            // It is above its item, whatever that is.
            if !read.iter().any(|(is_taken, _)| *is_taken) {
                named.push(read.into_iter().filter_map(|(_, doc)| doc).collect());
            }
        }
        if let [rest, own] = parts.as_slice() {
            match (rest.members.is_empty(), own.members.is_empty()) {
                (true, false) => {
                    parts.remove(0);
                }
                (false, _) => {
                    mixed.insert(header.shown.clone());
                }
                _ => {}
            }
        }
        found.items.append(&mut parts);
    }
    for (extension, files) in unmapped {
        // A file a later entry documents (with its `language`) is not
        // skipped.
        let files: Vec<String> = files
            .into_iter()
            .filter(|(_, full)| !found_files.contains(full))
            .map(|(shown, _)| shown)
            .collect();
        if files.is_empty() {
            continue;
        }
        let what = if extension.is_empty() {
            "has no extension".to_owned()
        } else {
            format!("ends in `.{extension}`")
        };
        found.diagnostics.push(problem(format!(
            "{}: skipped: no header language for a file that {what}; map its extension to {} in `extensions`",
            files.join(", "),
            Mode::NAMES
        )));
    }
    if !missing.is_empty() {
        let missing: Vec<String> = missing.into_iter().collect();
        found.diagnostics.push(problem(format!(
            "not found: {}: what they declare stays text, and other errors are not reported; `args` or `obj_c_args` can say where they are",
            missing.join(", ")
        )));
    }
    for ((mode, extension), headers) in objective_c {
        let (read, language, name) = match mode {
            Mode::Cpp => ("C++", "Objective-C++", "obj-cpp"),
            _ => ("C", "Objective-C", "obj-c"),
        };
        let is_bare = extension.chars().all(|c| c.is_ascii_alphanumeric());
        let how = match extension.as_str() {
            "" => format!("set the `language` of the entry in `paths` to `{name}`"),
            _ => {
                let key = if is_bare {
                    extension
                } else {
                    format!("\"{extension}\"")
                };
                format!(
                    "set `extensions = {{ {key} = \"{name}\" }}`, or the `language` of the entry in `paths`"
                )
            }
        };
        found.diagnostics.push(problem(format!(
            "{}: read as {read}, but this is {language}: {how}",
            headers.join(", ")
        )));
    }
    let root = plain(root);
    let read: BTreeSet<PathBuf> = found_files.iter().map(|f| plain(f)).collect();
    for file in included.difference(&read) {
        let file = file.strip_prefix(&root).unwrap_or(file);
        found
            .looked_for
            .push(file.to_string_lossy().replace('\\', "/"));
    }
    again.settle(&mut found.items);
    merge_namespaces(&mut found.items);
    obj_c::settle(&mut found.items);
    // What was in it may be in a class of another header now.
    found.items.retain(|header| {
        let is_rest =
            header.domain.as_deref() == Some(Lang::ObjC.domain()) && header.members.is_empty();
        let file = header.location.as_ref().map(|l| &l.file);
        !(is_rest && file.is_some_and(|file| mixed.contains(file)))
    });
    for header in &mut found.items {
        let domain = header.domain.clone().unwrap_or_default();
        hide_namespaces(&mut header.members, &domain, &openings);
    }
    let places = Spots::of(&found.items);
    for comment in named {
        if let Some(problem) = place(comment, &mut found.items, &places) {
            found.diagnostics.push(problem);
        }
    }
    list_specializations(&mut found.items, "cpp", settings.internal);
    obj_c::list_categories(&mut found.items, settings.internal);
    let labels = labels.into_inner();
    refer_to_labels(&mut found.items, &labels);
    for group in &mut found.groups {
        labels_in(&mut group.docs_nodes, &labels);
    }
    obj_c::refer_exactly(&mut found.items, &mut found.groups);
    Ok(found)
}

/// An error of clang's.
struct ParseError {
    message: String,
    /// Its line, if it is in the header itself.
    line: Option<u32>,
}

impl ParseError {
    /// Whether it is at an `@interface` or `@protocol` of `source`.
    fn starts_objective_c(&self, source: &str) -> bool {
        let line = self
            .line
            .and_then(|l| source.lines().nth((l as usize).checked_sub(1)?));
        line.is_some_and(|l| l.contains("@interface") || l.contains("@protocol"))
    }
}

/// The errors clang has with `header`.
fn errors(tu: &TranslationUnit, header: &Header) -> Vec<ParseError> {
    let is_error = |s| matches!(s, ClangSeverity::Error | ClangSeverity::Fatal);
    tu.get_diagnostics()
        .iter()
        .filter(|d| is_error(d.get_severity()))
        .map(|d| {
            let location = d.get_location().get_file_location();
            let line = location.line;
            let other = location
                .file
                .map(|f| f.get_path())
                .filter(|p| *p != header.full);
            let own = other.is_none();
            let file = other.map_or_else(|| header.shown.clone(), |p| p.display().to_string());
            ParseError {
                message: format!("{file}:{line}: {}", d.get_text()),
                line: own.then_some(line),
            }
        })
        .collect()
}

/// Makes the `\ref`s and `\link`s in the comments of `items` to one of
/// `labels` references to it.
fn refer_to_labels(items: &mut [Item], labels: &BTreeSet<String>) {
    for item in items {
        labels_in(&mut item.docs_nodes, labels);
        refer_to_labels(&mut item.overloads, labels);
        refer_to_labels(&mut item.members, labels);
    }
}

/// [`refer_to_labels`] in one comment, whose references are `nodes`.
fn labels_in(nodes: &mut [RecordedNode], labels: &BTreeSet<String>) {
    for recorded in nodes {
        if let DocNode::Role {
            domain,
            role,
            target,
            ..
        } = &mut recorded.node
            // `#name` is an item's.
            && !recorded.original.starts_with('#')
            && labels.contains(target)
        {
            "std".clone_into(domain);
            "ref".clone_into(role);
        }
    }
}

/// `path` without links, in the case it has on disk; as it is if it is not
/// there.
fn real(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| plain(path))
}

/// `path` without `.` and `..`, which need not be there.
fn plain(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir
                if matches!(out.components().next_back(), Some(Component::Normal(_))) =>
            {
                out.pop();
            }
            part => out.push(part),
        }
    }
    out
}

/// The directories `arguments` name for includes, from `root`.
fn search_dirs(arguments: &[String], root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut arguments = arguments.iter();
    while let Some(argument) = arguments.next() {
        let dir = ["-iquote", "-isystem", "-I"]
            .iter()
            .find_map(|flag| argument.strip_prefix(flag));
        let dir = match dir {
            Some("") => arguments.next().map(String::as_str),
            dir => dir,
        };
        out.extend(dir.map(|dir| root.join(dir)));
    }
    out
}

/// The headers `tu` includes, directly or not, but for the system's outside
/// the project at `root`, and those that would be found in place of one or
/// are not there, `dirs` being searched.
fn includes(tu: &TranslationUnit, dirs: &[PathBuf], root: &Path) -> Vec<PathBuf> {
    let root = plain(root);
    let foreign = |file: &File| {
        file.get_offset_location(0).is_in_system_header()
            && !plain(&file.get_path()).starts_with(&root)
    };
    let mut out = Vec::new();
    let directives = tu.get_entity().get_children().into_iter();
    for directive in directives.filter(|e| e.get_kind() == EntityKind::InclusionDirective) {
        let from = directive
            .get_location()
            .and_then(|l| l.get_file_location().file);
        let file = directive.get_file();
        if from.is_some_and(|f| foreign(&f)) || file.is_some_and(|f| foreign(&f)) {
            continue;
        }
        let file = file.map(|f| plain(&f.get_path()));
        if file.as_deref().is_some_and(stand_in::is) {
            continue;
        }
        if let Some(name) = directive.get_name() {
            let from = from.and_then(|f| f.get_path().parent().map(Path::to_owned));
            let places = from.iter().chain(dirs).map(|dir| plain(&dir.join(&name)));
            out.extend(places.take_while(|place| Some(place) != file.as_ref()));
        }
        out.extend(file);
    }
    out
}

/// A comment that names the item it documents, which is not below it.
struct NamedDoc {
    lang: Lang,
    file: String,
    named: Named,
    /// The namespace or record the comment is in.
    scope: Vec<String>,
    doc: Doc,
    private: bool,
}

/// An item, by the way to it: its header and the members on the way.
struct Spot {
    way: Vec<usize>,
    /// Its path as comments write it (see [`bare`]).
    path: Vec<String>,
}

impl Spot {
    /// Whether the arguments in `written`, the end of its path as a comment
    /// writes it, are the parameters of the templates they are written for.
    fn has_parameters(&self, written: &[String], headers: &[Item]) -> bool {
        let above = self.path.len() - written.len().min(self.path.len());
        written.iter().enumerate().all(|(i, part)| {
            let Some(arguments) = part.strip_prefix(bare(part)).filter(|a| !a.is_empty()) else {
                return true;
            };
            // An item may be written outside of what its path names.
            let template = (2..=self.way.len())
                .filter_map(|end| item_at(headers, &self.way[..end]))
                .find(|item| item.path.len() == above + i + 1);
            let signature = template.and_then(|i| i.signature.as_ref()?.text.as_deref());
            let is_word = |c: char| c.is_alphanumeric() || c == '_';
            let words = |text: &'_ str| -> BTreeSet<String> {
                let words = text.split(|c| !is_word(c)).filter(|w| !w.is_empty());
                words.map(str::to_owned).collect()
            };
            let head = signature
                .and_then(|s| s.split_once('\n'))
                .map(|(head, _)| head);
            head.is_some_and(|head| words(arguments).is_subset(&words(head)))
        })
    }
}

/// The items of each language by their own names, as comments write them.
struct Spots(BTreeMap<(String, String), Vec<Spot>>);

impl Spots {
    fn of(headers: &[Item]) -> Self {
        let mut places = Self(BTreeMap::new());
        for (i, header) in headers.iter().enumerate() {
            let domain = header.domain.as_deref().unwrap_or_default();
            places.add(&header.members, domain, &mut vec![i]);
        }
        places
    }

    fn add(&mut self, items: &[Item], domain: &str, way: &mut Vec<usize>) {
        for (i, item) in items.iter().enumerate() {
            way.push(i);
            let name = item.name();
            let mut path = item.path.clone();
            path.pop();
            path.push(name.to_owned());
            self.0
                .entry((domain.to_owned(), name.to_owned()))
                .or_default()
                .push(Spot {
                    way: way.clone(),
                    path,
                });
            self.add(&item.members, domain, way);
            way.pop();
        }
    }
}

/// The item at `way` among `headers`.
fn item_at<'a>(headers: &'a [Item], way: &[usize]) -> Option<&'a Item> {
    let (last, before) = way.split_last()?;
    let items = before
        .iter()
        .try_fold(headers, |items, &i| Some(items.get(i)?.members.as_slice()))?;
    items.get(*last)
}

/// [`item_at`], to change it.
fn item_at_mut<'a>(headers: &'a mut [Item], way: &[usize]) -> Option<&'a mut Item> {
    let (last, before) = way.split_last()?;
    let items = before.iter().try_fold(headers, |items, &i| {
        Some(items.get_mut(i)?.members.as_mut_slice())
    })?;
    items.get_mut(*last)
}

/// Makes the namespaces private whose `openings` are all in hidden lines.
fn hide_namespaces(items: &mut [Item], domain: &str, openings: &Openings) {
    for item in items.iter_mut().filter(|i| i.kind == ItemKind::Namespace) {
        let opening = (domain.to_owned(), item.path.clone());
        if openings.get(&opening) == Some(&false) {
            item.visibility = Visibility::Private;
        }
        hide_namespaces(&mut item.members, domain, openings);
    }
}

/// The namespaces of each language, and whether any opening of each is
/// shown.
type Openings = BTreeMap<(String, Vec<String>), bool>;

/// Gives the item a comment names its text, or says there is none. Of a
/// header of two languages, the comment is given as read in each: the item
/// nearest to the comment is meant, or else that of the first.
fn place(mut read: Vec<NamedDoc>, headers: &mut [Item], places: &Spots) -> Option<Diagnostic> {
    if read.is_empty() {
        return None;
    }
    let mut best = 0;
    if read.len() > 1 {
        let found = read.iter().enumerate().filter_map(|(i, doc)| {
            let (near, _) = doc.find(headers, places).ok()?;
            Some((doc.is_only_own(), near, std::cmp::Reverse(i)))
        });
        best = found.max().map_or(0, |(.., i)| i.0);
    }
    read.swap_remove(best).place(headers, places)
}

impl NamedDoc {
    /// Whether it is read as Objective-C, and its command names what only
    /// that has.
    fn is_only_own(&self) -> bool {
        let command = self.named.written.split_whitespace().next();
        let command = command.unwrap_or_default().trim_start_matches(['\\', '@']);
        self.lang == Lang::ObjC && matches!(command, "property" | "protocol" | "category")
    }

    /// Where the item it names is: seen from its scope and each around it,
    /// or else the only one whose name ends so. Of several declarations, the
    /// one with its parameters, in its own file. The number is how near it
    /// is: 0 if its name only ends so.
    fn find<'p>(&self, headers: &[Item], places: &'p Spots) -> Result<(usize, &'p Spot), String> {
        let written = &self.named.path;
        // `\fn Shape::drawIn:`: its colon may be of the selector.
        let word = self.named.written.split_whitespace().nth(1);
        if self.lang == Lang::ObjC && word.is_some_and(|w| w.ends_with(':')) {
            let mut selector = written.clone();
            if let Some(last) = selector.last_mut().filter(|l| !l.ends_with(':')) {
                last.push(':');
                if let Ok(place) = self.find_at(&selector, headers, places) {
                    return Ok(place);
                }
            }
        }
        let found = self.find_at(written, headers, places);
        let bare: Vec<String> = written.iter().map(|p| bare(p).to_owned()).collect();
        if found.is_ok() || bare == *written {
            return found;
        }
        // `Vec<T>` is the template itself, if `T` is its own parameter.
        match self.find_at(&bare, headers, places) {
            Ok(place) if place.1.has_parameters(written, headers) => Ok(place),
            _ => found,
        }
    }

    /// [`NamedDoc::find`], of `path`.
    fn find_at<'p>(
        &self,
        path: &[String],
        headers: &[Item],
        places: &'p Spots,
    ) -> Result<(usize, &'p Spot), String> {
        let name = path.join("::");
        let missing = || format!("no `{name}` here to document");
        let last = path.last().cloned().unwrap_or_default();
        let candidates: Vec<(&Spot, &Item)> = places
            .0
            .get(&(self.lang.domain().to_owned(), last))
            .into_iter()
            .flatten()
            .filter_map(|place| Some((place, item_at(headers, &place.way)?)))
            .filter(|(_, item)| self.named.fits(item))
            .collect();
        let of_file = |found: &[&(&'p Spot, &Item)]| {
            let here = |item: &Item| {
                let mut declared = item.declarations().filter_map(|i| i.location.as_ref());
                declared.any(|l| l.file == self.file)
            };
            let same = |item: &Item| {
                self.named.parameters.as_ref().is_some_and(|written| {
                    if item.overloads.is_empty() {
                        written.are_of(item)
                    } else {
                        written.overload(item).is_some()
                    }
                })
            };
            // The first of the best.
            found
                .iter()
                .rev()
                .max_by_key(|(_, item)| (same(item), here(item)))
                .map(|(place, _)| *place)
        };
        for depth in (0..=self.scope.len()).rev() {
            let full = [&self.scope[..depth], path].concat();
            let found: Vec<_> = candidates.iter().filter(|(p, _)| p.path == full).collect();
            if let Some(place) = of_file(&found) {
                return Ok((depth + 1, place));
            }
        }
        let found: Vec<_> = candidates
            .iter()
            .filter(|(p, _)| p.path.ends_with(path))
            .collect();
        if found
            .windows(2)
            .any(|pair| pair[0].0.path != pair[1].0.path)
        {
            return Err(format!("several items are named `{name}`"));
        }
        of_file(&found).map(|place| (0, place)).ok_or_else(missing)
    }

    /// Gives the item among `headers` its text, or says there is none.
    fn place(self, headers: &mut [Item], places: &Spots) -> Option<Diagnostic> {
        let refused = |why: &str| {
            Some(problem(format!(
                "{}:{}: `{}`: {why}",
                self.file, self.named.line, self.named.written
            )))
        };
        let way = match self.find(headers, places) {
            Ok((_, place)) => &place.way,
            Err(why) => return refused(&why),
        };
        let mut item = item_at_mut(headers, way)?;
        // Of one overload, or, named without parameters, of them all.
        if let Some(written) = self.named.parameters.as_ref()
            && !item.overloads.is_empty()
        {
            match written.overload(item) {
                Some(at) => item = &mut item.overloads[at],
                None if written.is_empty() => {}
                None => return refused("no overload has these parameters"),
            }
        }
        if self.private {
            item.visibility = Visibility::Private;
        }
        let mut doc = self.doc;
        if item.docs.is_none() {
            if item.location.as_ref().is_none_or(|l| l.file != self.file) {
                doc.file = Some(self.file);
            }
            doc.set(item);
        } else if let Some(docs) = &mut item.docs
            && !docs.ends_with(&doc.text)
        {
            // After its own; what is added has no place in the source.
            let before = item.docs_nodes.len();
            for i in (0..doc.nodes.len()).rev() {
                doc.text = doc.text.replace(&placeholder(i), &placeholder(i + before));
            }
            docs.push_str("\n\n");
            docs.push_str(&doc.text);
            item.docs_nodes.append(&mut doc.nodes);
        }
        None
    }
}

/// Moves the namespaces of each header into the same namespace of an
/// earlier header of its language, if there is one: names carry no
/// header, so a namespace opened in several headers is one.
fn merge_namespaces(headers: &mut [Item]) {
    for i in 1..headers.len() {
        let (before, rest) = headers.split_at_mut(i);
        let header = &mut rest[0];
        for member in std::mem::take(&mut header.members) {
            let home = if member.kind == ItemKind::Namespace {
                before.iter_mut().find(|h| {
                    h.domain == header.domain
                        && h.members
                            .iter()
                            .any(|m| m.kind == ItemKind::Namespace && m.name() == member.name())
                })
            } else {
                None
            };
            match home {
                Some(home) => merge(&mut home.members, member),
                None => header.members.push(member),
            }
        }
    }
}

/// Adds an item to its scope's, a namespace into the same namespace
/// there (opened again), if there is one.
fn merge(items: &mut Vec<Item>, mut item: Item) {
    if item.kind == ItemKind::Namespace
        && let Some(existing) = items
            .iter_mut()
            .find(|i| i.kind == ItemKind::Namespace && i.name() == item.name())
    {
        if existing.docs.is_none() {
            take_docs(existing, &mut item);
        }
        if item.visibility == Visibility::Private {
            existing.visibility = Visibility::Private;
        }
        existing.deprecated = existing.deprecated.take().or(item.deprecated);
        for member in item.members {
            merge(&mut existing.members, member);
        }
        return;
    }
    push(items, item);
}

/// Collects the files below `dir` (as paths in it), dotfiles aside, and
/// files with no extension (`README`, `Makefile`); which of them are
/// headers is the caller's to say, by extension. In `dirs` are the
/// directories, `dir` too.
fn walk(dir: &Path, prefix: &str, out: &mut Vec<String>, dirs: &mut Vec<String>) {
    dirs.push(prefix.to_owned());
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let rel = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        let path = entry.path();
        if path.is_dir() {
            walk(&path, &rel, out, dirs);
        } else if name.contains('.') {
            out.push(rel);
        }
    }
}

fn problem(message: String) -> Diagnostic {
    Diagnostic {
        severity: Severity::Warning,
        message,
        code: Some("apidoc-clang".into()),
        ..Diagnostic::default()
    }
}

fn text_signature(text: String) -> Signature {
    Signature {
        text: Some(text),
        ..Signature::default()
    }
}

/// Where an item is that a declaration gave.
#[derive(Clone)]
struct Declared {
    lang: Lang,
    kind: ItemKind,
    location: Option<Location>,
    path: Vec<String>,
    signature: Option<String>,
}

impl Declared {
    fn of(item: &Item, lang: Lang) -> Self {
        let signature = item.signature.as_ref();
        Self {
            lang,
            kind: item.kind.clone(),
            location: item.location.clone(),
            path: item.path.clone(),
            signature: signature.and_then(|s| s.text.clone()),
        }
    }

    /// The members among those of `headers` that hold it, and its place in
    /// those.
    fn find<'i>(&self, headers: &'i mut [Item]) -> Option<(&'i mut Vec<Item>, usize)> {
        let file = self.location.as_ref().map(|l| &l.file);
        let mut headers = headers.iter_mut().filter(|h| {
            h.domain.as_deref() == Some(self.lang.domain())
                && h.location.as_ref().map(|l| &l.file) == file
        });
        headers.find_map(|h| self.find_in(&mut h.members))
    }

    fn find_in<'i>(&self, items: &'i mut Vec<Item>) -> Option<(&'i mut Vec<Item>, usize)> {
        let is_here = |i: &Item| i.path == self.path && self.declaration(i).is_some();
        if let Some(at) = items.iter().position(is_here) {
            return Some((items, at));
        }
        let mut within = items.iter_mut().filter(|i| !i.members.is_empty());
        within.find_map(|i| self.find_in(&mut i.members))
    }

    /// Which of `item`'s declarations it is: 0 is `item` itself, and then
    /// its overloads are. Several may be on one line.
    fn declaration(&self, item: &Item) -> Option<usize> {
        let skipped = usize::from(!item.overloads.is_empty());
        let on_line = item.declarations().enumerate().skip(skipped);
        let on_line: Vec<_> = on_line
            .filter(|(_, d)| d.location == self.location && d.kind == self.kind)
            .collect();
        let text = |d: &Item| d.signature.as_ref().and_then(|s| s.text.clone());
        let same = on_line.iter().find(|(_, d)| text(d) == self.signature);
        // Its signature may have changed since.
        let only = on_line.first().filter(|_| on_line.len() == 1);
        same.or(only).map(|(at, _)| *at)
    }

    /// Its item among `headers`, and which of that's declarations it is.
    fn find_mut<'i>(&self, headers: &'i mut [Item]) -> Option<(&'i mut Item, usize)> {
        let (items, at) = self.find(headers)?;
        let item = &mut items[at];
        let nth = self.declaration(item)?;
        Some((item, nth))
    }

    fn take(&self, headers: &mut [Item]) -> Option<(Item, usize)> {
        let (items, at) = self.find(headers)?;
        Some((items.remove(at), at))
    }
}

/// The namespace or type of the domain of `lang` at `path` in `headers`: the
/// one in `file` if there are several.
fn scope_at<'i>(
    headers: &'i mut [Item],
    lang: Lang,
    path: &[String],
    file: Option<&str>,
) -> Option<&'i mut Item> {
    fn within<'i>(items: &'i mut [Item], path: &[String]) -> Option<&'i mut Item> {
        for item in items {
            if item.path == path && !item.kind.is_callable() {
                return Some(item);
            }
            if path.starts_with(&item.path)
                && let Some(found) = within(&mut item.members, path)
            {
                return Some(found);
            }
        }
        None
    }
    let is_own = |h: &Item| h.location.as_ref().map(|l| l.file.as_str()) == file;
    let mut headers: Vec<&mut Item> = headers
        .iter_mut()
        .filter(|h| h.domain.as_deref() == Some(lang.domain()))
        .collect();
    headers.sort_by_key(|h| !is_own(h));
    let mut headers = headers.into_iter();
    headers.find_map(|h| within(&mut h.members, path))
}

/// A record that is only declared.
struct Opaque {
    declared: Declared,
    /// Whether its comment says something.
    says: bool,
}

/// What later headers say of what an earlier one declares: an item is what
/// its first declaration gives.
#[derive(Default)]
struct Again {
    /// The items without a comment of their own, by USR.
    lacking: RefCell<HashMap<String, Declared>>,
    /// The comments of later declarations of those, and whether they make
    /// the item private.
    comments: RefCell<Vec<(Declared, Option<Doc>, bool)>>,
    /// The records only declared so far, by USR.
    opaque: RefCell<HashMap<String, Opaque>>,
    /// Those, with the definition a later header has.
    defined: RefCell<Vec<(Declared, Declared)>>,
    /// The records defined outside their scopes (`struct A::B {}`).
    outside: RefCell<Vec<Declared>>,
    /// The items declared in hidden lines and, so far, in no others, by USR.
    hidden: RefCell<HashMap<String, Vec<Declared>>>,
    /// The first item declared in visible lines, by USR.
    visible: RefCell<HashMap<String, Declared>>,
    /// The hidden ones of those, which are not kept.
    shown: RefCell<Vec<Declared>>,
    /// The records that visible lines declare in their scope, item or not,
    /// by USR.
    declared: RefCell<HashSet<String>>,
    /// What is in hidden definitions that are not kept, by USR: what is
    /// written outside of those is not kept either.
    dropped: RefCell<HashSet<String>>,
}

impl Again {
    /// Takes the item or overload `declared` out of `headers`.
    fn remove(declared: &Declared, headers: &mut [Item]) {
        let Some((items, at)) = declared.find(headers) else {
            return;
        };
        let item = &mut items[at];
        let Some(nth) = declared.declaration(item).filter(|&nth| nth > 0) else {
            items.remove(at);
            return;
        };
        item.overloads.remove(nth - 1);
        if item.overloads.len() == 1
            && let Some(mut only) = item.overloads.pop()
        {
            only.construct = only.construct.or_else(|| item.construct.take());
            *item = only;
        }
    }

    /// Puts it into the items of `headers`.
    fn settle(self, headers: &mut [Item]) {
        for (declared, doc, private) in self.comments.into_inner() {
            let Some((item, nth)) = declared.find_mut(headers) else {
                continue;
            };
            let one = match nth {
                0 => &mut *item,
                nth => &mut item.overloads[nth - 1],
            };
            // What it has now is inherited.
            if let Some(doc) = doc {
                doc.set(one);
            }
            if private {
                one.visibility = Visibility::Private;
            }
            // A set of overloads is as public as the most public one.
            let is_private = |i: &Item| i.visibility == Visibility::Private;
            if private && item.overloads.iter().all(is_private) {
                item.visibility = Visibility::Private;
            }
        }
        for declared in self.shown.into_inner() {
            Self::remove(&declared, headers);
        }
        // Where the declarations were of those defined.
        let mut places = HashMap::new();
        let defined = self.defined.into_inner();
        for (opaque, definition) in &defined {
            if let Some((_, at)) = opaque.find(headers) {
                places.insert(definition.path.clone(), (opaque.location.clone(), at));
            }
        }
        for (opaque, definition) in &defined {
            Self::define(opaque, definition, headers);
        }
        // Each is put where it was if those before it are there again.
        let mut outside = self.outside.into_inner();
        outside.sort_by_key(|d| places.get(&d.path).map_or(usize::MAX, |(_, at)| *at));
        for declared in outside {
            let Some((_, scope)) = declared.path.split_last() else {
                continue;
            };
            let (location, at) = match places.remove(&declared.path) {
                Some((location, at)) => (location, Some(at)),
                None => (declared.location.clone(), None),
            };
            let file = location.as_ref().map(|l| l.file.as_str());
            let is_free = scope_at(headers, declared.lang, scope, file).is_some_and(|scope| {
                let mut members = scope.members.iter();
                !members.any(|m| m.path == declared.path && m.kind == declared.kind)
            });
            if is_free
                && let Some((item, _)) = declared.take(headers)
                && let Some(scope) = scope_at(headers, declared.lang, scope, file)
            {
                let end = scope.members.len();
                scope.members.insert(at.map_or(end, |at| at.min(end)), item);
            }
        }
    }

    /// Has the item of `definition` in place of that of `opaque`, unless
    /// only the definition is hidden.
    fn define(opaque: &Declared, definition: &Declared, headers: &mut [Item]) -> Option<()> {
        let is_private = |found: Option<(&mut Item, usize)>| {
            found.map(|(item, _)| item.visibility == Visibility::Private)
        };
        let was_hidden = is_private(opaque.find_mut(headers))?;
        let is_hidden = is_private(definition.find_mut(headers))?;
        if is_hidden && !was_hidden {
            definition.take(headers);
            return None;
        }
        let (mut known, _) = opaque.take(headers)?;
        let (item, _) = definition.find_mut(headers)?;
        if item.docs.is_none() {
            take_docs(item, &mut known);
            if was_hidden {
                item.visibility = Visibility::Private;
            }
        }
        for group in known.groups {
            if !item.groups.contains(&group) {
                item.groups.push(group);
            }
        }
        item.deprecated = item.deprecated.take().or(known.deprecated);
        Some(())
    }
}

/// A file besides the header that is read.
struct Other {
    name: String,
    text: String,
}

/// The files that hold comments besides the header that is read.
struct Others {
    root: PathBuf,
    /// The names of the headers that are documented, by where they really
    /// are: an include may name one in another case, or through a link.
    names: HashMap<PathBuf, String>,
    /// Those read, by the path libclang gives.
    read: RefCell<HashMap<PathBuf, Rc<Other>>>,
}

impl Others {
    /// The name of `file`: a header's own, or else its path, from the
    /// project directory if it is in there.
    fn name(&self, file: &Path) -> String {
        if let Some(name) = self.names.get(&real(file)) {
            return name.clone();
        }
        let file = plain(file);
        let file = file.strip_prefix(&self.root).unwrap_or(&file);
        let name = file.to_string_lossy();
        match cfg!(windows) {
            true => name.replace('\\', "/"),
            false => name.into_owned(),
        }
    }

    /// `file`, read once.
    fn read(&self, file: &File) -> Rc<Other> {
        let path = file.get_path();
        let mut read = self.read.borrow_mut();
        let known = read.entry(path.clone()).or_insert_with(|| {
            let text = text::contents(file).unwrap_or_default();
            Rc::new(Other {
                name: self.name(&path),
                text,
            })
        });
        known.clone()
    }
}

struct Walker<'a> {
    lang: Lang,
    /// Which of the header's items are its.
    part: Part,
    /// Whether Objective-C may be in the header.
    obj_c: bool,
    shown: &'a str,
    others: &'a Others,
    again: &'a Again,
    source: &'a str,
    /// The source without what the preprocessor takes from it, all else in
    /// its place.
    active: &'a str,
    macros: &'a Macros,
    /// Whether to show internal text.
    internal: bool,
    /// Entities documented already (by USR), in any header:
    /// redeclarations are not.
    seen: &'a mut HashSet<String>,
    /// What its comments say of other lines.
    marks: Marks,
    /// The comments read as a declaration's: where, and its name.
    taken: RefCell<Vec<((usize, usize), String)>>,
    /// The uses of macros with a doc comment above, and where that is.
    commented: HashMap<usize, (usize, usize)>,
    /// The comments of what macros declare: where they start, and the use of
    /// the macro.
    of_macros: RefCell<HashMap<usize, usize>>,
    /// Where the comments of visible declarations of records are that are
    /// defined further below, by USR.
    forward: RefCell<HashMap<String, (usize, usize)>>,
    /// The marks of the files it includes, as far as asked for.
    elsewhere: RefCell<HashMap<PathBuf, Marks>>,
    /// The comments of the functions [`unplaced`] finds, by their USR.
    unplaced: OnceCell<HashMap<String, Option<(usize, usize)>>>,
    /// The sections and anchors in the comments of any header.
    labels: &'a RefCell<BTreeSet<String>>,
    openings: &'a mut Openings,
    /// The lines of its namespaces and records, and their paths.
    scopes: Vec<((u32, u32), Vec<String>)>,
    /// The selectors its comments may name, if it is Objective-C.
    selectors: Option<BTreeSet<String>>,
}

impl Walker<'_> {
    /// Notes that `entity` is the scope `path`.
    fn scoped(&mut self, entity: &Entity, path: &[String]) {
        if let Some(range) = entity.get_range() {
            let from = range.get_start().get_file_location().line;
            let to = range.get_end().get_file_location().line;
            self.scopes.push(((from, to), path.to_vec()));
        }
    }

    /// The path of the innermost scope around `line`.
    fn scope(&self, line: u32) -> Vec<String> {
        self.scopes
            .iter()
            .filter(|((from, to), _)| *from <= line && line <= *to)
            .max_by_key(|(_, path)| path.len())
            .map(|(_, path)| path.clone())
            .unwrap_or_default()
    }

    /// The comments that name what they document, in order, but `None` for
    /// one that is above it, and whether it is.
    fn named(&self) -> Vec<(bool, Option<NamedDoc>)> {
        let taken = self.taken.borrow();
        let mut out = Vec::new();
        for named in &self.marks.named {
            let name = named.path.last().map(String::as_str);
            let (from, to) = named.range;
            let is_taken = taken.iter().any(|((a, b), of)| {
                *a <= from && to <= *b && name.is_some_and(|n| may_name(n, of))
            });
            let raw = self.source.get(from..to);
            let (false, Some(raw)) = (is_taken, raw) else {
                out.push((is_taken, None));
                continue;
            };
            let text = text::strip_own(raw, name, self.internal);
            let private = text::is_private(raw, name);
            let doc = self.doc(&text, Some(named.range), Of::Item(name));
            let read = (doc.is_some() || private).then(|| NamedDoc {
                lang: self.lang,
                file: self.shown.to_owned(),
                scope: self.scope(named.line),
                named: named.clone(),
                doc: doc.unwrap_or_default(),
                private,
            });
            out.push((false, read));
        }
        out
    }

    /// What the comments say that define a group.
    fn groups(&self) -> Vec<GroupDocs> {
        let mut out = Vec::new();
        for defined in &self.marks.defined {
            let (from, to) = defined.range;
            let raw = self.source.get(from..to).unwrap_or_default();
            let Some(comment) = text::group_comment(raw, defined.nth, self.internal) else {
                continue;
            };
            let of = Of::Group(defined.nth);
            let doc = self.doc(&comment.text, Some(defined.range), of);
            if doc.is_none() && comment.title.is_empty() {
                continue;
            }
            let Doc {
                text, nodes, map, ..
            } = doc.unwrap_or_default();
            out.push(GroupDocs {
                name: defined.name.clone(),
                title: Some(comment.title).filter(|t| !t.is_empty()),
                docs: Some(text).filter(|t| !t.is_empty()),
                docs_nodes: nodes,
                docs_map: map,
                scope: self.scope(defined.line),
                location: Some(Location {
                    file: self.shown.to_owned(),
                    line: Some(defined.line),
                }),
                ..GroupDocs::default()
            });
        }
        out
    }

    /// A stripped comment's text with its Doxygen references as nodes,
    /// and where its runs are in the source, from the comment at
    /// `range` of the file if it is there, that of `of`.
    fn doc(&self, stripped: &str, range: Option<(usize, usize)>, of: Of<'_>) -> Option<Doc> {
        self.doc_in(self.source, stripped, range, of)
    }

    /// [`Walker::doc`], of a comment in `source`.
    fn doc_in(
        &self,
        source: &str,
        stripped: &str,
        range: Option<(usize, usize)>,
        of: Of<'_>,
    ) -> Option<Doc> {
        let read = match self.obj_c {
            true => text::header_doc(stripped),
            false => Cow::Borrowed(stripped),
        };
        let converted = text::convert(&read, self.lang.domain(), self.selectors.as_ref());
        if converted.docs.trim().is_empty() {
            return None;
        }
        self.labels
            .borrow_mut()
            .extend(converted.labels.iter().cloned());
        let map = range
            .map(|range| text::map(source, range, of, stripped, self.internal, &converted))
            .unwrap_or_default();
        Some(Doc {
            text: converted.docs,
            nodes: converted.nodes,
            file: None,
            map,
        })
    }

    /// `entity`'s doc comment.
    fn comment(&self, entity: &Entity) -> Option<Doc> {
        let (raw, range) = self.raw_comment(entity)?;
        let name = own_name(entity);
        let name = name.as_deref();
        self.took(range, name);
        let stripped = text::strip_own(&raw, name, self.internal);
        if range.is_none()
            && let Some((file, range)) = self.comment_elsewhere(entity, &raw)
        {
            let mut doc = self.doc_in(&file.text, &stripped, Some(range), Of::Item(name))?;
            doc.file = Some(file.name.clone());
            return Some(doc);
        }
        self.doc(&stripped, range, Of::Item(name))
    }

    /// Where the comment `raw` of `entity` is in another file: that and the
    /// range in its text.
    fn comment_elsewhere(&self, entity: &Entity, raw: &str) -> Option<(Rc<Other>, (usize, usize))> {
        let start = entity.get_comment_range()?.get_start().get_file_location();
        let file = start.file?;
        if file.get_offset_location(start.offset).is_in_main_file() {
            return None;
        }
        let file = self.others.read(&file);
        let range = comment_range(entity, raw, &file.text)?;
        Some((file, range))
    }

    /// Whether `entity` is written in lines to leave out.
    fn is_hidden(&self, entity: &Entity) -> bool {
        let at = entity.get_location().map(|l| l.get_expansion_location());
        at.is_some_and(|at| self.hides(&at))
    }

    /// Whether `at`, in this header or in one it includes, is in lines to
    /// leave out.
    fn hides(&self, at: &clang::source::Location<'_>) -> bool {
        let Some(file) = at.file else {
            return false;
        };
        if file.get_offset_location(at.offset).is_in_main_file() {
            return self.marks.hides(at.line);
        }
        let mut elsewhere = self.elsewhere.borrow_mut();
        let marks = elsewhere.entry(file.get_path()).or_insert_with(|| {
            let text = &self.others.read(&file).text;
            match text.contains("cond") {
                true => Marks::read(text, &inactive(&file, text)),
                false => Marks::default(),
            }
        });
        marks.hides(at.line)
    }

    /// Whether `entity` is something that is not to be shown, or in such.
    fn is_kept_back(&self, entity: &Entity) -> bool {
        let mut around = Some(*entity);
        while let Some(one) = around {
            if self.is_hidden(&one) || self.is_private(&one) {
                return true;
            }
            around = one.get_semantic_parent();
            // The outermost is the file.
            around = around.filter(|a| *a != entity.get_translation_unit().get_entity());
        }
        false
    }

    /// The comment of `entity` as written, and where it is in this file, if
    /// it is. libclang may give that of another declaration of the same,
    /// even if it has its own: not if that is hidden.
    fn raw_comment(&self, entity: &Entity) -> Option<(String, Option<(usize, usize)>)> {
        let (raw, range) = self.any_comment(entity)?;
        let is_hidden = match range {
            Some((_, end)) => self.marks.hides(last_line(self.source, end)),
            None => entity
                .get_comment_range()
                .is_some_and(|r| self.hides(&r.get_end().get_file_location())),
        };
        let is_refused = is_hidden && !self.is_hidden(entity);
        if (is_refused || range.is_none())
            && in_header(entity)
            && let Some(own) = self.own_comment(entity).or_else(|| {
                let forward = self.forward.borrow();
                let of_other = forward.get(&entity.get_usr()?.0).copied();
                of_other.filter(|_| is_refused)
            })
        {
            let raw = self.source.get(own.0..own.1)?;
            return Some((raw.to_owned(), Some(own)));
        }
        (!is_refused).then_some((raw, range))
    }

    /// [`Walker::comment_above`], if that says something of `entity`.
    fn own_comment(&self, entity: &Entity) -> Option<(usize, usize)> {
        let own = self.comment_above(entity)?;
        let raw = self.source.get(own.0..own.1)?;
        let name = own_name(entity);
        let name = name.as_deref();
        let says = text::is_private(raw, name)
            || !text::strip_own(raw, name, self.internal).trim().is_empty();
        says.then_some(own)
    }

    /// Where the comment right above `declared`, in this file, is.
    fn comment_above(&self, declared: &Entity) -> Option<(usize, usize)> {
        let start = text::written(declared)?.get_start().get_file_location();
        let start = text::before_attributes(self.source, start.offset as usize);
        text::comment_before(self.source, start)
    }

    /// [`Walker::raw_comment`], hidden or not.
    fn any_comment(&self, entity: &Entity) -> Option<(String, Option<(usize, usize)>)> {
        let written = |range: (usize, usize)| {
            let raw = self.source.get(range.0..range.1)?;
            Some((raw.to_owned(), Some(range)))
        };
        if let Some(range) = self.above_macro(entity) {
            return written(range);
        }
        if let Some(raw) = entity.get_comment() {
            let range = self.comment_range(entity, &raw);
            // libclang takes what is above a macro for the comment of the
            // next declaration, if there is no `;` in between.
            let of_macro = range.and_then(|r| self.of_macros.borrow().get(&r.0).copied());
            let start = || Some(text::written(entity)?.get_start().get_expansion_location());
            if of_macro.is_some_and(|at| start().is_some_and(|s| s.offset as usize != at)) {
                return None;
            }
            return Some((raw, range));
        }
        // libclang finds the comment by where the declaration starts, which
        // it does not know of a function with an `auto` parameter.
        if entity.get_range().is_some() {
            return None;
        }
        let above = |declared: &Entity| self.comment_above(declared);
        let own = Some(entity).filter(|e| in_header(e)).and_then(above);
        // Nor does it know which others declare the same.
        let range = own.or_else(|| {
            let others = self.unplaced.get_or_init(|| {
                let mut found = HashMap::new();
                for other in unplaced(&entity.get_translation_unit().get_entity()) {
                    if let Some(usr) = other.get_usr() {
                        let range = above(&other);
                        // Those that differ in a concept have one USR.
                        found
                            .entry(usr.0)
                            .and_modify(|range| *range = None)
                            .or_insert(range);
                    }
                }
                found
            });
            others.get(&entity.get_usr()?.0).copied().flatten()
        })?;
        written(range)
    }

    /// Where the comment above the use of a macro is that declares all of
    /// `entity`, a function, variable, typedef, method or property. Without
    /// one, what a macro declares is not documented.
    fn above_macro(&self, entity: &Entity) -> Option<(usize, usize)> {
        // Asked of all that the header includes: the rest takes long.
        if self.commented.is_empty() {
            return None;
        }
        let is_one = matches!(
            entity.get_kind(),
            EntityKind::FunctionDecl
                | EntityKind::FunctionTemplate
                | EntityKind::Method
                | EntityKind::Constructor
                | EntityKind::Destructor
                | EntityKind::ConversionFunction
                | EntityKind::VarDecl
                | EntityKind::FieldDecl
                | EntityKind::TypedefDecl
                | EntityKind::TypeAliasDecl
                | EntityKind::TypeAliasTemplateDecl
                | EntityKind::ObjCInstanceMethodDecl
                | EntityKind::ObjCClassMethodDecl
                | EntityKind::ObjCPropertyDecl
        );
        if !is_one || in_header(entity) {
            return None;
        }
        let name = entity.get_location()?;
        if name.is_in_system_header() {
            return None;
        }
        let used = name.get_expansion_location();
        let in_main = used
            .file
            .is_some_and(|f| f.get_offset_location(used.offset).is_in_main_file());
        if !in_main || !text::in_macro(&name) {
            return None;
        }
        // Another macro may start it.
        let start = entity
            .get_range()
            .map(|r| r.get_start().get_expansion_location())
            .filter(|start| start.file == used.file)
            .map_or(used.offset, |start| start.offset.min(used.offset));
        let range = *self.commented.get(&(start as usize))?;
        // That of a struct or enum of the same name, or none, has members.
        let declared = entity
            .get_typedef_underlying_type()
            .and_then(|t| t.get_declaration());
        if declared.is_some_and(|d| {
            let is_other = |name: &String| Some(name) != entity.get_name().as_ref();
            let is_named = d
                .get_name()
                .is_some_and(|n| !n.contains('(') && is_other(&n));
            !is_named && d.get_definition().is_some()
        }) {
            return None;
        }
        self.of_macros.borrow_mut().insert(range.0, start as usize);
        Some(range)
    }

    /// Whether a macro declares `entity`, and the comment above documents it.
    fn is_from_macro(&self, entity: &Entity) -> bool {
        self.above_macro(entity).is_some()
            && (self.comment(entity).is_some() || self.is_private(entity))
    }

    /// The signature of `entity`: as it is written, or as libclang prints
    /// what a macro declares.
    fn signature(&self, entity: &Entity, stop: Stop) -> Option<Signature> {
        match self.above_macro(entity) {
            Some(_) => Some(text::printed(entity)),
            None => text::declaration(entity, stop, self.macros),
        }
    }

    /// Whether `entity`'s comment makes it private.
    fn is_private(&self, entity: &Entity) -> bool {
        self.raw_comment(entity)
            .is_some_and(|(raw, _)| text::is_private(&raw, own_name(entity).as_deref()))
    }

    /// Notes that the comment at `range` is that of the declaration `name`.
    fn took(&self, range: Option<(usize, usize)>, name: Option<&str>) {
        if let (Some(range), Some(name)) = (range, name) {
            self.taken.borrow_mut().push((range, name.to_owned()));
        }
    }

    /// Sets `item`'s docs to `entity`'s comment, with where they are (when
    /// the comment is in this file, as libclang's range says).
    fn set_docs(&self, item: &mut Item, entity: &Entity) {
        match self.comment(entity) {
            Some(doc) => doc.set(item),
            None => {
                item.docs = None;
                item.docs_file = None;
                item.docs_nodes = Vec::new();
                item.docs_map = Vec::new();
            }
        }
    }

    /// Where the comment `raw` of `entity` is in this file: libclang's
    /// range, if this file holds it.
    fn comment_range(&self, entity: &Entity, raw: &str) -> Option<(usize, usize)> {
        let start = entity.get_comment_range()?.get_start().get_file_location();
        // Another file may have the same at the same place.
        let is_here = start
            .file
            .is_some_and(|f| f.get_offset_location(start.offset).is_in_main_file());
        is_here
            .then(|| comment_range(entity, raw, self.source))
            .flatten()
    }

    fn location(&self, entity: &Entity) -> Option<Location> {
        let location = entity.get_location()?.get_file_location();
        Some(Location {
            file: self.shown.to_owned(),
            line: Some(location.line),
        })
    }

    /// The documented entities inside `parent` (in the header itself);
    /// `in_record` when `parent` is a class, struct or union.
    fn members(&mut self, parent: &Entity, path: &[String], in_record: bool) -> Vec<Item> {
        let mut out: Vec<Item> = Vec::new();
        let children = parent.get_children();
        let options = self.options(&children);
        for child in children {
            let kind = match child.get_kind() {
                // Older versions of libclang name no kind for `extern "C"`.
                EntityKind::UnexposedDecl if child.get_name().is_none() => EntityKind::LinkageSpec,
                kind => kind,
            };
            // A macro (`__BEGIN_DECLS`) or another file may open a linkage
            // block that holds declarations of this one.
            if kind != EntityKind::LinkageSpec && !self.in_header(&child) {
                continue;
            }
            let is_obj_c = matches!(
                kind,
                EntityKind::ObjCInterfaceDecl
                    | EntityKind::ObjCProtocolDecl
                    | EntityKind::ObjCCategoryDecl
            );
            let is_own = match self.part {
                Part::All => true,
                Part::ObjC => is_obj_c,
                Part::Rest => !is_obj_c,
            };
            if kind != EntityKind::LinkageSpec && !is_own {
                continue;
            }
            match kind {
                EntityKind::LinkageSpec => {
                    // `extern "C"` in C++: its items have C linkage, in
                    // its namespaces too; an inner `extern "C++"`'s items
                    // have C++ linkage (marked first, so they stay so).
                    let mut items = self.members(&child, path, in_record);
                    // Most blocks are of included files, and hold nothing here.
                    if self.lang == Lang::Cpp
                        && !items.is_empty()
                        && let Some(linkage) = linkage(&child)
                    {
                        mark_linkage(&mut items, linkage);
                    }
                    for item in items {
                        merge(&mut out, item);
                    }
                }
                EntityKind::Namespace => {
                    let Some(name) = child.get_name() else {
                        continue; // Anonymous: internal linkage.
                    };
                    let mut full = path.to_vec();
                    full.push(name);
                    self.scoped(&child, &full);
                    let members = self.members(&child, &full, false);
                    let mut item = namespace(full);
                    item.location = self.location(&child);
                    // An opening in hidden lines says nothing of the others.
                    let line = item.location.as_ref().and_then(|l| l.line);
                    let shown = !line.is_some_and(|l| self.marks.hides(l));
                    let opening = (self.lang.domain().to_owned(), item.path.clone());
                    *self.openings.entry(opening).or_default() |= shown;
                    if shown {
                        self.set_docs(&mut item, &child);
                    }
                    item.deprecated = self.deprecated(&child);
                    if shown && self.is_private(&child) {
                        item.visibility = Visibility::Private;
                    }
                    item.members = members;
                    // A namespace reopened in the header is one item.
                    merge(&mut out, item);
                }
                EntityKind::ClassDecl
                | EntityKind::StructDecl
                | EntityKind::UnionDecl
                | EntityKind::ClassTemplate
                | EntityKind::ClassTemplatePartialSpecialization => {
                    if child.is_anonymous_record_decl() {
                        // C11's anonymous members: their fields are the
                        // parent's.
                        let inner = self.members(&child, path, true);
                        for item in inner {
                            push(&mut out, item);
                        }
                        continue;
                    }
                    if let Some(item) = self.record(&child, path, None) {
                        merge(&mut out, self.in_namespaces(&child, item, path.len()));
                    }
                }
                EntityKind::EnumDecl => {
                    let used = child.get_location().map(|l| l.get_expansion_location());
                    let named = used.and_then(|l| options.get(&l.offset));
                    if let Some(named) = named.filter(|_| anonymous_enum(&child)) {
                        let name = named.get_name();
                        if let Some(mut item) = self.enumeration(&child, path, name.as_deref()) {
                            if item.docs.is_none() {
                                self.set_docs(&mut item, named);
                            }
                            push(&mut out, item);
                        }
                        continue;
                    }
                    if anonymous_enum(&child) {
                        // `enum { A, B };`: its enumerators are constants
                        // of the scope.
                        for item in self.enumerators(&child, path, ItemKind::Constant) {
                            push(&mut out, item);
                        }
                        continue;
                    }
                    if let Some(item) = self.enumeration(&child, path, None) {
                        push(&mut out, item);
                    }
                }
                EntityKind::FunctionDecl
                | EntityKind::FunctionTemplate
                | EntityKind::Method
                | EntityKind::Constructor
                | EntityKind::Destructor
                | EntityKind::ConversionFunction => {
                    if let Some(item) = self.function(&child, path, in_record) {
                        push(&mut out, item);
                    }
                }
                EntityKind::FieldDecl | EntityKind::VarDecl => {
                    if let Some(item) = self.variable(&child, path, in_record) {
                        push(&mut out, item);
                    }
                }
                EntityKind::TypedefDecl
                | EntityKind::TypeAliasDecl
                | EntityKind::TypeAliasTemplateDecl => {
                    // It is that of an enum.
                    if options.values().any(|named| *named == child) {
                        continue;
                    }
                    if let Some(item) = self.alias(&child, path) {
                        push(&mut out, item);
                    }
                }
                EntityKind::ObjCInterfaceDecl
                | EntityKind::ObjCProtocolDecl
                | EntityKind::ObjCCategoryDecl => {
                    out.extend(self.obj_c(&child, path));
                }
                EntityKind::MacroDefinition => {
                    if let Some(item) = self.macro_item(&child, path) {
                        push(&mut out, item);
                    }
                }
                // Those of variable templates too.
                _ if may_be_concept(&child) => {
                    if declares_concept(&child) {
                        if let Some(item) = self.concept(&child, path) {
                            push(&mut out, item);
                        }
                    } else if child.get_name().is_some_and(|n| !n.is_empty())
                        && text::has_template_head(&child)
                        && let Some(item) = self.variable(&child, path, in_record)
                    {
                        merge(&mut out, self.in_namespaces(&child, item, path.len()));
                    }
                }
                _ => {}
            }
        }
        out
    }

    /// [`in_header`], and whether it is an enum that a macro declares in an
    /// Objective-C header (`NS_ENUM`), or what a macro declares has a comment.
    fn in_header(&self, entity: &Entity) -> bool {
        in_header(entity)
            || self.is_from_macro(entity)
            || self.obj_c
                && entity.get_kind() == EntityKind::EnumDecl
                && entity.get_location().is_some_and(|name| {
                    let used = name.get_expansion_location();
                    used.file
                        .is_some_and(|f| f.get_offset_location(used.offset).is_in_main_file())
                })
    }

    /// Whether `entity` is a visible declaration of what was only declared
    /// in hidden lines, so that it is the one to document. What is defined
    /// outside of its scope is as hidden as in it.
    fn shows(&self, entity: &Entity) -> bool {
        let Some(usr) = entity.get_usr() else {
            return false;
        };
        let known = self.again.hidden.borrow();
        known.get(&usr.0).is_some_and(|all| {
            !self.is_hidden(entity)
                && !is_outside(entity)
                && all.iter().any(|declared| self.is_same(entity, declared))
        })
    }

    /// Whether `entity` is a hidden member of a visible record of which an
    /// earlier definition, with that member, is hidden: it is not kept.
    fn stays_hidden(&self, entity: &Entity) -> bool {
        let Some(usr) = entity.get_usr() else {
            return false;
        };
        let record = entity.get_semantic_parent().filter(|parent| {
            matches!(
                parent.get_kind(),
                EntityKind::StructDecl
                    | EntityKind::UnionDecl
                    | EntityKind::ClassDecl
                    | EntityKind::ClassTemplate
                    | EntityKind::ClassTemplatePartialSpecialization
            )
        });
        self.again.hidden.borrow().contains_key(&usr.0)
            && self.is_hidden(entity)
            && !is_outside(entity)
            && record
                .and_then(|record| record.get_usr())
                .is_some_and(|usr| self.again.visible.borrow().contains_key(&usr.0))
    }

    /// Keeps `item`, of `entity`, as hidden or visible: of those declared as
    /// both, only the first visible one stays.
    fn note(&self, entity: &Entity, item: &Item) {
        let Some(usr) = entity.get_usr().filter(|_| !is_outside(entity)) else {
            return;
        };
        let declared = Declared::of(item, self.lang);
        let mut visible = self.again.visible.borrow_mut();
        let mut hidden = self.again.hidden.borrow_mut();
        let mut shown = self.again.shown.borrow_mut();
        if self.is_hidden(entity) {
            let known = visible.get(&usr.0);
            match known.is_some_and(|known| self.is_same(entity, known)) {
                true => shown.push(declared),
                false => hidden.entry(usr.0).or_default().push(declared),
            }
            return;
        }
        if let Some(all) = hidden.get_mut(&usr.0) {
            let (same, others) = std::mem::take(all)
                .into_iter()
                .partition(|known| self.is_same(entity, known));
            shown.extend::<Vec<_>>(same);
            *all = others;
        }
        visible.entry(usr.0).or_insert(declared);
    }

    /// Puts `item`, noted for `entity`, at `location`.
    fn relocate(&self, entity: &Entity, item: &mut Item, location: Option<Location>) {
        let old = std::mem::replace(&mut item.location, location);
        let Some(usr) = entity.get_usr() else {
            return;
        };
        let mut hidden = self.again.hidden.borrow_mut();
        let mut lacking = self.again.lacking.borrow_mut();
        if item.docs.is_some() {
            lacking.remove(&usr.0);
        }
        let mut shown = self.again.shown.borrow_mut();
        let known = hidden.get_mut(&usr.0).into_iter().flatten();
        let known = known.chain(shown.last_mut()).chain(lacking.get_mut(&usr.0));
        for declared in known.filter(|d| d.location == old && d.path == item.path) {
            *declared = Declared::of(item, self.lang);
        }
    }

    /// Whether another declaration than `entity` defines it. A hidden
    /// definition is none to a visible declaration.
    fn is_defined_elsewhere(&self, entity: &Entity) -> bool {
        let definition = entity.get_definition();
        definition.is_some_and(|d| !self.is_hidden(&d) || self.is_hidden(entity))
    }

    /// Whether `entity` has a comment in this header, and neither is hidden.
    /// It may be that of another declaration of the same: libclang gives
    /// the first there is, one of an included file too.
    fn says_here(&self, entity: &Entity) -> bool {
        !self.is_hidden(entity) && matches!(self.raw_comment(entity), Some((_, Some(_))))
    }

    /// Whether `entity` declares what `declared` does, of the same USR.
    /// Function templates that differ in a concept or an expression can have
    /// one, and so can functions with an `auto` parameter: with such, those
    /// are the same if they are written so.
    fn is_same(&self, entity: &Entity, declared: &Declared) -> bool {
        let is_function = matches!(
            entity.get_kind(),
            EntityKind::FunctionDecl | EntityKind::Method | EntityKind::Constructor
        );
        let is_sure = match entity.get_kind() {
            EntityKind::FunctionTemplate => false,
            _ if is_function => entity.get_range().is_some(),
            _ => true,
        };
        if is_sure {
            return true;
        }
        let signature = self.signature(entity, Stop::Function);
        let text = signature.and_then(|s| s.text).unwrap_or_default();
        let known = declared.signature.as_deref().unwrap_or_default();
        let has_none = |text: &str| !text::may_share_usr(text);
        without_spaces(&text) == without_spaces(known) || has_none(&text) && has_none(known)
    }

    /// Whether the entity was documented already (a redeclaration). If that
    /// has no comment, it gets the first one of these.
    fn seen(&mut self, entity: &Entity) -> bool {
        let Some(usr) = entity.get_usr() else {
            return false;
        };
        if is_outside(entity) && self.again.dropped.borrow().contains(&usr.0) {
            self.again_says(entity);
            return true;
        }
        if self.seen.insert(usr.0.clone()) || self.shows(entity) || self.stays_hidden(entity) {
            return false;
        }
        self.again_says(entity);
        true
    }

    /// Gives the first declaration of `entity` its comment, if that has none.
    fn again_says(&self, entity: &Entity) {
        let Some(usr) = entity.get_usr() else {
            return;
        };
        let known = self.again.lacking.borrow().get(&usr.0).cloned();
        if let Some(declared) = known
            && self.says_here(entity)
            && self.is_same(entity, &declared)
        {
            // It may be that of another item, or of none.
            let mut doc = self.comment(entity);
            let private = self.is_private(entity);
            if doc.is_none() && !private {
                return;
            }
            self.again.lacking.borrow_mut().remove(&usr.0);
            let own = declared.location.as_ref().map(|l| l.file.as_str());
            if let Some(doc) = &mut doc
                && own != Some(self.shown)
            {
                doc.file = Some(self.shown.to_owned());
            }
            self.again
                .comments
                .borrow_mut()
                .push((declared, doc, private));
        }
    }

    /// The common parts of an item.
    fn item(
        &self,
        entity: &Entity,
        kind: ItemKind,
        full: Vec<String>,
        sig: Option<Signature>,
    ) -> Item {
        let mut item = Item::new(kind, full);
        item.signature = sig;
        let name = item.name().to_owned();
        if self.obj_c
            && item.kind != ItemKind::Macro
            && let Some(signature) = &mut item.signature
            && signature
                .text
                .as_ref()
                .is_some_and(|t| !t.starts_with(['@', '-', '+']))
        {
            let is_type = matches!(
                item.kind,
                ItemKind::Class | ItemKind::Struct | ItemKind::Union | ItemKind::Enum
            );
            crate::obj_c::without_macros(signature, &name, is_type);
        }
        self.set_docs(&mut item, entity);
        item.location = self.location(entity);
        item.deprecated = self.deprecated(entity);
        item.visibility = match entity.get_accessibility() {
            Some(Accessibility::Private) => Visibility::Private,
            Some(Accessibility::Protected) => Visibility::Protected,
            _ => Visibility::Public,
        };
        // A specialization is as hidden as its template.
        if !item.kind.is_callable() && item.name().contains('<') {
            match self.template_visibility(entity) {
                Visibility::Public => {}
                hidden if item.visibility == Visibility::Public => item.visibility = hidden,
                Visibility::Private => item.visibility = Visibility::Private,
                _ => {}
            }
        }
        let line = item.location.as_ref().and_then(|l| l.line);
        if self.is_private(entity) || line.is_some_and(|l| self.marks.hides(l)) {
            item.visibility = Visibility::Private;
        }
        item.groups = line.map(|l| self.marks.groups(l)).unwrap_or_default();
        self.note(entity, &item);
        if item.docs.is_none()
            && !self.is_private(entity)
            && let Some(usr) = entity.get_usr()
        {
            let mut lacking = self.again.lacking.borrow_mut();
            lacking.insert(usr.0, Declared::of(&item, self.lang));
        }
        item
    }

    /// A class, struct or union (named `name`, for a typedef of an
    /// anonymous one).
    fn record(&mut self, entity: &Entity, path: &[String], name: Option<&str>) -> Option<Item> {
        let specialization = entity.get_template().is_some()
            || entity.get_kind() == EntityKind::ClassTemplatePartialSpecialization;
        let usr = entity.get_usr().map(|usr| usr.0);
        if let Some(usr) = &usr
            && !is_outside(entity)
            && !self.is_hidden(entity)
        {
            self.again.declared.borrow_mut().insert(usr.clone());
        }
        let is_opaque = |usr: &String| self.again.opaque.borrow().contains_key(usr);
        let is_known = usr.as_ref().is_some_and(is_opaque) && text::has_template_head(entity);
        if specialization && !self.says(entity) && !is_known {
            return None;
        }
        if !entity.is_definition() {
            // It may say more of what is documented.
            let is_seen = usr.as_ref().is_some_and(|usr| self.seen.contains(usr));
            let is_defined = self.is_defined_elsewhere(entity);
            if is_defined
                && let Some(usr) = &usr
                && !self.is_hidden(entity)
                && let Some(own) = self.own_comment(entity)
            {
                let mut forward = self.forward.borrow_mut();
                forward.entry(usr.clone()).or_insert(own);
            }
            if is_seen && (is_defined || !self.shows(entity)) {
                self.again_says(entity);
                return None;
            }
            // A declaration: documented if it is all there is (an opaque
            // type) and it says something.
            let says = self.comment(entity).is_some()
                || self.is_private(entity)
                || own_name(entity).is_some_and(|n| self.marks.names(&n));
            if is_defined || !says {
                return None;
            }
        }
        // Anonymous ones are documented by the typedef naming them.
        if name.is_none() && unnamed(entity) {
            return None;
        }
        let mut full = match specialization {
            true => path_of(entity),
            false => path.to_vec(),
        };
        if !specialization {
            full.push(name.map(str::to_owned).or_else(|| entity.get_name())?);
        }
        // `struct A::B {}` is not where it is written. C has no such.
        let mut is_outside = false;
        if !specialization
            && entity.get_language() != Some(clang::Language::C)
            && entity.get_semantic_parent() != entity.get_lexical_parent()
        {
            let own = path_of(entity);
            is_outside = own.len() > full.len();
            if is_outside {
                full = own;
            }
        }
        let mut opaque = None;
        if self.seen(entity) {
            // An earlier header only declares it.
            let mut all = self.again.opaque.borrow_mut();
            let usr = usr.as_ref()?;
            // A visible one is not defined by what is hidden.
            if self.is_hidden(entity) && self.again.visible.borrow().contains_key(usr) {
                usrs_within(entity, &mut self.again.dropped.borrow_mut());
                return None;
            }
            // In C, that may be written inside of another.
            let declared = &all.get(usr)?.declared;
            if declared.lang != self.lang || declared.path != full {
                return None;
            }
            opaque = all.remove(usr);
        } else if let Some(usr) = &usr {
            // Of a hidden declaration.
            self.again.opaque.borrow_mut().remove(usr);
        }
        let kind = match entity.get_kind() {
            EntityKind::ClassTemplate | EntityKind::ClassTemplatePartialSpecialization => {
                entity.get_template_kind().unwrap_or(EntityKind::ClassDecl)
            }
            other => other,
        };
        let kind = match kind {
            EntityKind::StructDecl => ItemKind::Struct,
            EntityKind::UnionDecl => ItemKind::Union,
            _ => ItemKind::Class,
        };
        let sig = text::declaration(entity, Stop::Body, self.macros);
        let mut item = self.item(entity, kind, full.clone(), sig);
        // It is as hidden as in its scope.
        if is_outside
            && self.is_hidden(&entity.get_canonical_entity())
            && !usr
                .as_ref()
                .is_some_and(|usr| self.again.declared.borrow().contains(usr))
        {
            item.visibility = Visibility::Private;
        }
        item.bases = entity
            .get_children()
            .iter()
            .filter(|c| c.get_kind() == EntityKind::BaseSpecifier)
            .filter_map(base_name)
            .collect();
        if entity.is_definition() {
            self.scoped(entity, &full);
            item.members = self.members(entity, &full, true);
            ungroup(&mut item.members, &item.groups);
            let declared = Declared::of(&item, self.lang);
            if let Some(opaque) = opaque {
                if opaque.says
                    && let Some(usr) = &usr
                {
                    self.again.lacking.borrow_mut().remove(usr);
                }
                let both = (opaque.declared, declared.clone());
                self.again.defined.borrow_mut().push(both);
            }
            if is_outside {
                self.again.outside.borrow_mut().push(declared);
            }
        } else if let Some(usr) = usr {
            let opaque = Opaque {
                declared: Declared::of(&item, self.lang),
                says: item.docs.is_some() || self.is_private(entity),
            };
            self.again.opaque.borrow_mut().insert(usr, opaque);
        }
        Some(item)
    }

    /// Whether the specialization `entity` is to be documented: it has a
    /// comment, and is no instantiation.
    fn says(&self, entity: &Entity) -> bool {
        text::has_template_head(entity)
            && (self.raw_comment(entity).is_some()
                || own_name(entity).is_some_and(|n| self.marks.names(&n)))
    }

    /// How visible the template of the specialization `entity` is.
    fn template_visibility(&self, entity: &Entity) -> Visibility {
        let mut visibility = Visibility::Public;
        let mut around = entity.get_template().or(Some(*entity));
        while let Some(outer) = around {
            if matches!(
                outer.get_kind(),
                EntityKind::Namespace | EntityKind::TranslationUnit
            ) {
                break;
            }
            match outer.get_accessibility() {
                Some(Accessibility::Private) => return Visibility::Private,
                Some(Accessibility::Protected) => visibility = Visibility::Protected,
                _ => {}
            }
            if self.is_private(&outer) {
                return Visibility::Private;
            }
            around = outer.get_semantic_parent();
        }
        visibility
    }

    /// `item` of the specialization `entity`, which is written in a scope of
    /// `depth` names, in the namespaces it names besides (`std::hash<Id>`).
    fn in_namespaces(&self, entity: &Entity, mut item: Item, depth: usize) -> Item {
        let mut around = entity.get_semantic_parent();
        let mut namespaces = 0;
        while let Some(parent) = around {
            namespaces += usize::from(
                parent.get_kind() == EntityKind::Namespace && parent.get_name().is_some(),
            );
            around = parent.get_semantic_parent();
        }
        let path = item.path.clone();
        for end in (depth + 1..=namespaces.min(path.len().saturating_sub(1))).rev() {
            let mut outer = namespace(path[..end].to_vec());
            outer.location = self.location(entity);
            outer.members.push(item);
            item = outer;
        }
        item
    }

    fn enumeration(
        &mut self,
        entity: &Entity,
        path: &[String],
        name: Option<&str>,
    ) -> Option<Item> {
        if !entity.is_definition() || name.is_none() && unnamed(entity) {
            return None;
        }
        let name = name.map(str::to_owned).or_else(|| entity.get_name())?;
        let mut full = path.to_vec();
        full.push(name);
        let mut sig = text::declaration(entity, Stop::Body, self.macros);
        if self.obj_c {
            self.typedef_first(entity, &mut sig);
        }
        let mut item = self.item(entity, ItemKind::Enum, full.clone(), sig);
        if self.lang == Lang::Cpp {
            item.construct = scoped_enum(entity).map(str::to_owned);
        }
        // An unscoped enum's enumerators are also names of its scope;
        // documented under the enum.
        item.members = self.enumerators(entity, &full, ItemKind::Variant);
        ungroup(&mut item.members, &item.groups);
        Some(item)
    }

    fn enumerators(&mut self, entity: &Entity, path: &[String], kind: ItemKind) -> Vec<Item> {
        entity
            .get_children()
            .iter()
            .filter(|c| c.get_kind() == EntityKind::EnumConstantDecl)
            .filter_map(|c| {
                let name = c.get_name()?;
                let mut full = path.to_vec();
                full.push(name);
                let sig = text::declaration(c, Stop::Whole, self.macros);
                let mut item = self.item(c, kind.clone(), full, sig);
                // An anonymous enum's enumerator is a constant of its scope,
                // still an enumerator to directives and roles.
                if kind == ItemKind::Constant {
                    item.construct = Some("enumerator".to_owned());
                }
                item.value = c.get_enum_constant_value().map(|(v, _)| v.to_string());
                Some(item)
            })
            .collect()
    }

    fn function(&mut self, entity: &Entity, path: &[String], in_record: bool) -> Option<Item> {
        let name = own_name(entity)?;
        if self.seen(entity) {
            return None;
        }
        let kind = match entity.get_kind() {
            EntityKind::Constructor => ItemKind::Constructor,
            EntityKind::FunctionDecl => ItemKind::Function,
            EntityKind::FunctionTemplate if !in_record => ItemKind::Function,
            EntityKind::Method | EntityKind::FunctionTemplate if entity.is_static_method() => {
                ItemKind::Function
            }
            _ => ItemKind::Method,
        };
        let mut full = path.to_vec();
        full.push(name);
        let sig = self.signature(entity, Stop::Function);
        // Methods, constructors, destructors and conversion functions are
        // functions to directives and roles.
        let construct =
            matches!(kind, ItemKind::Method | ItemKind::Constructor).then(|| "function".to_owned());
        let mut item = self.item(entity, kind, full, sig);
        item.construct = construct;
        if let Some(signature) = &mut item.signature {
            signature.params = overloads::parameters(entity);
        }
        // An override says what it overrides, unless it says more.
        if item.docs.is_none() {
            let overridden = entity.get_overridden_methods();
            self.inherit(&mut item, overridden.into_iter().flatten());
        }
        Some(item)
    }

    /// Gives `item` the first doc comment one of `bases` has.
    fn inherit<'tu>(&self, item: &mut Item, mut bases: impl Iterator<Item = Entity<'tu>>) {
        let found = bases.find_map(|m| {
            let doc = self.comment(&m)?;
            (!self.is_kept_back(&m)).then_some((doc, m))
        });
        let Some((mut doc, base)) = found else {
            return;
        };
        let path = path_of(&base);
        for recorded in &mut doc.nodes {
            if let DocNode::Mention { scope, .. } = &mut recorded.node {
                *scope = Some(path.clone());
            }
        }
        doc.set(item);
    }

    fn variable(&mut self, entity: &Entity, path: &[String], in_record: bool) -> Option<Item> {
        let mut full = path.to_vec();
        let name = own_name(entity)?;
        if name.contains('<') {
            if !self.says(entity) {
                return None;
            }
            full = path_of(entity);
        } else {
            full.push(name);
        }
        if self.seen(entity) {
            return None;
        }
        let ty = entity.get_type();
        let constant = ty.is_some_and(|t| t.is_const_qualified())
            || entity
                .get_range()
                .is_some_and(|r| r.tokenize().iter().any(|t| t.get_spelling() == "constexpr"));
        let kind = match entity.get_kind() {
            EntityKind::FieldDecl => ItemKind::Field,
            _ if constant => ItemKind::Constant,
            _ if in_record => ItemKind::Field,
            _ => ItemKind::Variable,
        };
        let sig = self.signature(entity, Stop::Whole).map(text::cut_signature);
        // A constant is a variable to directives and roles.
        let construct = (kind == ItemKind::Constant).then(|| "variable".to_owned());
        let mut item = self.item(entity, kind, full, sig);
        item.construct = construct;
        item.ty = ty.map(|t| t.get_display_name());
        Some(item)
    }

    /// A concept, if `entity` is one.
    fn concept(&mut self, entity: &Entity, path: &[String]) -> Option<Item> {
        if !declares_concept(entity) {
            return None;
        }
        let mut full = path.to_vec();
        full.push(entity.get_name()?);
        if self.seen(entity) {
            return None;
        }
        let sig = text::declaration(entity, Stop::Whole, self.macros);
        let mut item = self.item(entity, ItemKind::Other("concept".into()), full, sig);
        item.construct = Some("concept".to_owned());
        Some(item)
    }

    /// A typedef or alias; a typedef of an anonymous record or enum is
    /// that record or enum, named after the typedef.
    fn alias(&mut self, entity: &Entity, path: &[String]) -> Option<Item> {
        let name = entity.get_name()?;
        let declared = entity
            .get_typedef_underlying_type()
            .and_then(|t| t.get_declaration());
        // What an anonymous one is known by is its own.
        let shows = declared.is_some_and(|d| unnamed(&d) && self.shows(&d));
        if self.seen(entity) && !shows {
            return None;
        }
        if let Some(declared) = declared
            && self.in_header(&declared)
            && matches!(
                declared.get_kind(),
                EntityKind::StructDecl | EntityKind::UnionDecl | EntityKind::EnumDecl
            )
        {
            // `typedef struct Point Point;`: the struct is documented.
            let anonymous = unnamed(&declared);
            // `typedef struct point point;`: the struct is documented (if
            // it is defined; else the typedef is all there is).
            if !anonymous
                && declared.get_name().as_deref() == Some(name.as_str())
                && declared.get_definition().is_some()
            {
                return None;
            }
            if anonymous {
                let mut item = if declared.get_kind() == EntityKind::EnumDecl {
                    self.enumeration(&declared, path, Some(&name))?
                } else {
                    self.record(&declared, path, Some(&name))?
                };
                item.signature = text::declaration(entity, Stop::Whole, self.macros);
                if item.docs.is_none() {
                    self.set_docs(&mut item, entity);
                }
                item.deprecated = item.deprecated.or_else(|| self.deprecated(entity));
                self.relocate(&declared, &mut item, self.location(entity));
                return Some(item);
            }
        }
        let mut full = path.to_vec();
        full.push(name);
        let sig = self.signature(entity, Stop::Whole);
        let mut item = self.item(entity, ItemKind::TypeAlias, full, sig);
        item.ty = entity
            .get_typedef_underlying_type()
            .map(|t| t.get_display_name());
        Some(item)
    }

    fn macro_item(&mut self, entity: &Entity, path: &[String]) -> Option<Item> {
        if entity.is_builtin_macro() {
            return None;
        }
        let name = entity.get_name()?;
        let sig = text::macro_definition(entity)?;
        // Include guards: `#define NAME_H` with nothing after it.
        if !entity.is_function_like_macro()
            && sig.split_whitespace().count() == 2
            && ["_H", "_H_", "_HPP", "_HPP_", "_INCLUDED", "_HXX"]
                .iter()
                .any(|s| name.ends_with(s))
        {
            return None;
        }
        let line = entity.get_location()?.get_file_location().line;
        let mut full = path.to_vec();
        full.push(name);
        let mut item = self.item(entity, ItemKind::Macro, full, Some(text_signature(sig)));
        if item.docs.is_none()
            && let Some((raw, first)) = text::comment_above(self.source, line)
        {
            // The comment ends where the macro's line starts.
            let range = (
                line_start(self.source, first),
                line_start(self.source, line),
            );
            let name = entity.get_name();
            let name = name.as_deref();
            self.took(Some(range), name);
            let text = text::strip_own(&raw, name, self.internal);
            if let Some(doc) = self.doc(&text, Some(range), Of::Item(name)) {
                doc.set(&mut item);
            }
            if text::is_private(&raw, name) {
                item.visibility = Visibility::Private;
            }
        }
        Some(item)
    }
}

/// Takes `items` out of `groups`, which the item they are in is in.
fn ungroup(items: &mut [Item], groups: &[String]) {
    for item in items {
        item.groups.retain(|g| !groups.contains(g));
        ungroup(&mut item.overloads, groups);
        ungroup(&mut item.members, groups);
    }
}

/// Whether `entity` is written in the header itself: its name is, though a
/// macro may start it (`API int f(void)`), or its start.
pub(crate) fn in_header(entity: &Entity) -> bool {
    entity
        .get_location()
        .is_some_and(|name| name.is_in_main_file())
        || entity.is_in_main_file()
}

/// Puts the USRs of what `record` declares, at any depth, in `out`.
fn usrs_within(record: &Entity, out: &mut HashSet<String>) {
    for child in record.get_children() {
        if child.is_declaration() {
            out.extend(child.get_usr().map(|usr| usr.0));
            usrs_within(&child, out);
        }
    }
}

/// Whether `entity` is written outside of the scope it is in (`void A::f()
/// {}`). In C, what is in a record is of the file.
fn is_outside(entity: &Entity) -> bool {
    let scope = entity.get_semantic_parent();
    scope != entity.get_lexical_parent()
        // The binding does not know the kind that later versions have for it.
        && scope.is_some_and(|s| s != entity.get_translation_unit().get_entity())
}

/// The functions of which libclang does not know where they are written, those
/// with an `auto` parameter, that the header defines outside of their class.
fn unplaced<'tu>(scope: &Entity<'tu>) -> Vec<Entity<'tu>> {
    let mut out = Vec::new();
    for child in scope.get_children() {
        match child.get_kind() {
            EntityKind::Namespace | EntityKind::LinkageSpec | EntityKind::UnexposedDecl => {
                out.extend(unplaced(&child));
            }
            EntityKind::FunctionTemplate
                if in_header(&child)
                    && child.get_range().is_none()
                    && child.get_semantic_parent() != child.get_lexical_parent() =>
            {
                out.push(child);
            }
            _ => {}
        }
    }
    out
}

/// The names of what `entity` is in, and its own.
pub(crate) fn path_of(entity: &Entity) -> Vec<String> {
    let mut path = Vec::from_iter(own_name(entity));
    // To C, a type defined in a struct is in the file; here it is in both.
    let in_c = entity.get_language() == Some(clang::Language::C)
        && entity.is_definition()
        && matches!(
            entity.get_kind(),
            EntityKind::StructDecl | EntityKind::UnionDecl | EntityKind::EnumDecl
        )
        && entity
            .get_semantic_parent()
            .is_some_and(|p| p.get_semantic_parent().is_none());
    let mut around = match in_c {
        true => entity.get_lexical_parent(),
        false => entity.get_semantic_parent(),
    };
    while let Some(parent) = around {
        around = match in_c {
            true => parent.get_lexical_parent(),
            false => parent.get_semantic_parent(),
        };
        // The outermost is the file.
        if around.is_some() {
            let name = own_name(&parent);
            // A category's methods are its class's.
            path.extend(name.map(|name| match crate::obj_c::category(&name) {
                Some((class, _)) if parent.get_kind() == EntityKind::ObjCCategoryDecl => {
                    class.to_owned()
                }
                _ => name,
            }));
        }
    }
    path.reverse();
    path
}

/// The name of `entity`, with the arguments of a specialization of a class
/// or variable template: `Vec<bool>`. A constructor or destructor has them
/// not, as it is written.
fn own_name(entity: &Entity) -> Option<String> {
    if entity.get_kind() == EntityKind::ObjCCategoryDecl {
        return obj_c::category_name(entity);
    }
    let name = entity.get_name()?;
    let kind = match entity.get_kind() {
        EntityKind::FunctionTemplate => entity.get_template_kind()?,
        kind => kind,
    };
    if matches!(kind, EntityKind::Constructor | EntityKind::Destructor) {
        return Some(bare(&name).to_owned());
    }
    let may_have = match entity.get_kind() {
        EntityKind::ClassTemplatePartialSpecialization => true,
        EntityKind::UnexposedDecl | EntityKind::NotImplemented | EntityKind::VarDecl => {
            text::has_template_head(entity)
        }
        EntityKind::ClassDecl | EntityKind::StructDecl | EntityKind::UnionDecl => {
            entity.get_template().is_some()
        }
        _ => false,
    };
    let Some(arguments) = may_have.then(|| text::arguments(entity)).flatten() else {
        return Some(name);
    };
    match end_of_arguments(&arguments) {
        Some(_) => split_name(&format!("{name}{arguments}")).pop(),
        // libclang knows better which bracket is which, except for variables.
        None => entity
            .get_display_name()
            .filter(|n| n.contains('<'))
            .or_else(|| {
                let end = arguments.rfind('>')? + 1;
                Some(format!("{name}{}", &arguments[..end]))
            }),
    }
}

/// The namespace at `path`.
fn namespace(path: Vec<String>) -> Item {
    let mut item = Item::new(ItemKind::Namespace, path);
    let name = item.name().to_owned();
    item.signature = Some(text_signature(format!("namespace {name}")));
    if matches!(name.as_str(), "detail" | "details" | "internal" | "impl") {
        item.visibility = Visibility::Private;
    }
    item
}

/// Lists the specializations of each template among `items` below its doc
/// comment, hidden ones only if `private`.
fn list_specializations(items: &mut [Item], domain: &str, private: bool) {
    let mut lists = Lists::new();
    for item in items.iter().flat_map(Item::walk) {
        let template = bare(item.name());
        if item.kind.is_callable()
            || template == item.name()
            || item.visibility == Visibility::Private && !private
        {
            continue;
        }
        let mut path = item.path.clone();
        path.pop();
        path.push(template.to_owned());
        lists.entry(path).or_default().push(item.name().to_owned());
    }
    add_lists(items, "Specializations", &mut lists, &|name| {
        DocNode::Mention {
            domain: domain.to_owned(),
            target: name,
            scope: None,
        }
    });
}

/// Names of items to list, by the path of the item that lists them.
type Lists = BTreeMap<Vec<String>, Vec<String>>;

/// Gives each of `items` that has one of `lists` the section `title` with
/// it, each name as the node `of` makes. Each list goes to one item.
fn add_lists(items: &mut [Item], title: &str, lists: &mut Lists, of: &dyn Fn(String) -> DocNode) {
    for item in items {
        if lists.is_empty() {
            return;
        }
        add_lists(&mut item.members, title, lists, of);
        let Some(names) = lists.remove(&item.path) else {
            continue;
        };
        let mut lines = Vec::new();
        for name in names {
            lines.push(format!("- {}", placeholder(item.docs_nodes.len())));
            item.docs_nodes.push(RecordedNode {
                original: name.clone(),
                node: of(name),
            });
        }
        item.sections.push((title.to_owned(), lines.join("\n")));
    }
}

/// A doc comment as an item holds it.
#[derive(Default)]
struct Doc {
    text: String,
    nodes: Vec<RecordedNode>,
    /// The file it is from, if that is not the one of what it documents.
    file: Option<String>,
    map: Vec<DocSpan>,
}

impl Doc {
    /// Makes it `item`'s docs.
    fn set(self, item: &mut Item) {
        item.docs = Some(self.text);
        item.docs_nodes = self.nodes;
        item.docs_file = self.file;
        item.docs_map = self.map;
    }
}

/// Where the comment `raw` of `entity` is in `source`, the text of its file.
fn comment_range(entity: &Entity, raw: &str, source: &str) -> Option<(usize, usize)> {
    let range = entity.get_comment_range()?;
    let from = range.get_start().get_file_location().offset as usize;
    let to = range.get_end().get_file_location().offset as usize;
    let text = source.get(from..to)?;
    (text.replace("\r\n", "\n") == raw.replace("\r\n", "\n")).then_some((from, to))
}

/// Moves `from`'s docs to `into`, with where they are, if it has any.
fn take_docs(into: &mut Item, from: &mut Item) {
    if from.docs.is_none() {
        return;
    }
    let own = into.location.as_ref().map(|l| l.file.as_str());
    let file = from.file_of_docs().filter(|file| own != Some(*file));
    into.docs_file = file.map(str::to_owned);
    into.docs = from.docs.take();
    into.docs_nodes = std::mem::take(&mut from.docs_nodes);
    into.docs_map = std::mem::take(&mut from.docs_map);
}

/// The runs of `file` that the preprocessor leaves out. There must be some.
fn skipped(file: &File) -> Vec<(usize, usize)> {
    let ranges = file.get_skipped_ranges();
    let offset = |at: SourceLocation<'_>| at.get_file_location().offset as usize;
    let runs = ranges
        .iter()
        .map(|range| (offset(range.get_start()), offset(range.get_end())));
    runs.collect()
}

/// The runs of `file`, one that the header includes, that the preprocessor
/// leaves out; `text` is its text. libclang's binding must only be asked if
/// there are some: if one of several branches is taken, there are.
fn inactive(file: &File, text: &str) -> Vec<(usize, usize)> {
    let mut in_comment = false;
    let has_some = text.lines().any(|line| {
        let is_directive = !in_comment && line.trim_start().starts_with('#');
        let mut rest = line;
        loop {
            let found = match in_comment {
                true => rest.find("*/"),
                false => rest.find("/*").filter(|&at| !rest[..at].contains("//")),
            };
            let Some(at) = found else {
                break;
            };
            in_comment = !in_comment;
            rest = &rest[at + 2..];
        }
        let words = line.trim_start().trim_start_matches('#').trim_start();
        let mut words = words.split(|c: char| !c.is_alphanumeric());
        is_directive
            && match words.next() {
                Some("else" | "elif" | "elifdef" | "elifndef") => true,
                Some("if") => words.next() == Some("0") && words.all(str::is_empty),
                _ => false,
            }
    });
    match has_some {
        true => skipped(file),
        false => Vec::new(),
    }
}

/// The line on which what ends at `end` of `source` does.
fn last_line(source: &str, end: usize) -> u32 {
    let above = source.get(..end).unwrap_or_default().trim_end();
    u32::try_from(above.matches('\n').count() + 1).unwrap_or(u32::MAX)
}

/// `text` without white space.
fn without_spaces(text: &str) -> String {
    text.split_whitespace().collect()
}

/// Whether a record or enum has no name of its own: anonymous, or named
/// only by a typedef (`typedef struct { ... } point;`, which clang names
/// `point`).
fn unnamed(entity: &Entity) -> bool {
    if entity.is_anonymous() || entity.get_name().is_none() {
        return true;
    }
    typedef_named(entity)
}

/// Whether an enum has no name at all (`enum { A, B };`), not even a
/// typedef's: clang names it `enum (unnamed at ...)`.
fn anonymous_enum(entity: &Entity) -> bool {
    entity
        .get_name()
        .is_none_or(|n| n.contains("(unnamed") || n.contains("(anonymous"))
}

/// A scoped enum's construct: `enum-class` or `enum-struct`, as written.
fn scoped_enum(entity: &Entity) -> Option<&'static str> {
    let tokens = entity.get_range()?.tokenize();
    let mut words = tokens.iter().map(|t| t.get_spelling());
    if words.next().as_deref() != Some("enum") {
        return None;
    }
    match words.next().as_deref() {
        Some("class") => Some("enum-class"),
        Some("struct") => Some("enum-struct"),
        _ => None,
    }
}

/// Whether `entity` is of a kind the crate does not name: libclang names
/// none for a variable template, nor older versions for a concept.
pub(crate) fn may_be_concept(entity: &Entity) -> bool {
    matches!(
        entity.get_kind(),
        EntityKind::NotImplemented | EntityKind::UnexposedDecl
    )
}

/// Whether `entity` declares a concept: `concept` is a keyword only that
/// has, outside of braces (an `export` block may hold one).
pub(crate) fn declares_concept(entity: &Entity) -> bool {
    let Some(range) = text::written(entity) else {
        return false;
    };
    let mut braces = 0;
    range.tokenize().iter().any(|token| {
        let word = token.get_spelling();
        match word.as_str() {
            "{" => braces += 1,
            "}" => braces -= 1,
            _ => {}
        }
        braces == 0 && word == "concept"
    })
}

/// The base class `entity` specifies, as written. Older versions of libclang
/// name it in full, with its kind: `class geo::Shape` for `Shape`.
fn base_name(entity: &Entity) -> Option<String> {
    let name = entity.get_display_name()?;
    let Some(full) = ["class ", "struct "]
        .iter()
        .find_map(|k| name.strip_prefix(k))
    else {
        return Some(name);
    };
    let range = entity.get_range()?;
    let (start, end) = (range.get_start(), range.get_end());
    if text::in_macro(&start) || text::in_macro(&end) {
        return Some(full.to_owned());
    }
    let mut written = String::new();
    let mut last_end = 0;
    for token in range.tokenize() {
        let word = token.get_spelling();
        if token.get_kind() == TokenKind::Comment
            || ["public", "protected", "private", "virtual"].contains(&word.as_str())
        {
            continue;
        }
        let at = token.get_range();
        if !written.is_empty() && at.get_start().get_file_location().offset > last_end {
            written.push(' ');
        }
        written.push_str(&word);
        last_end = at.get_end().get_file_location().offset;
    }
    Some(if written.is_empty() {
        full.to_owned()
    } else {
        written
    })
}

/// The linkage a linkage specification names: `C` (`extern "C"`) or
/// `C++` (`extern "C++"`). One that a macro or another file opens is taken
/// for `C`, unless the macro names the other.
fn linkage(entity: &Entity) -> Option<&'static str> {
    let range = entity.get_range()?;
    let (start, end) = (range.get_start(), range.get_end());
    let used = start.get_expansion_location();
    if text::in_macro(&start) {
        let expansion = used.file?.get_offset_location(used.offset).get_entity();
        let definition = expansion.and_then(|e| e.get_reference()?.get_range());
        let is_cpp =
            definition.is_some_and(|d| d.tokenize().iter().any(|t| t.get_spelling() == "\"C++\""));
        return Some(if is_cpp { "C++" } else { "C" });
    }
    if used.file != end.get_expansion_location().file {
        return Some("C");
    }
    match range.tokenize().get(1)?.get_spelling().as_str() {
        "\"C\"" => Some("C"),
        "\"C++\"" => Some("C++"),
        _ => None,
    }
}

/// Marks `items` (not namespaces, but the items in them, at any depth)
/// as having `linkage`, unless an inner block marked them already.
/// Members of records are not marked.
fn mark_linkage(items: &mut [Item], linkage: &str) {
    for item in items {
        if item.kind == ItemKind::Namespace {
            mark_linkage(&mut item.members, linkage);
        } else {
            item.extra
                .entry("linkage".to_owned())
                .or_insert_with(|| linkage.to_owned());
        }
    }
}

/// Whether a record or enum is written without a name (`struct {`).
fn typedef_named(entity: &Entity) -> bool {
    let Some(range) = entity.get_range() else {
        return false;
    };
    let tokens = range.tokenize();
    let mut words = tokens.iter().map(|t| t.get_spelling());
    matches!(
        words.next().as_deref(),
        Some("struct" | "union" | "enum" | "class")
    ) && words.next().as_deref() == Some("{")
}

/// Adds an item to its scope's; overloads (callables of one name) are one
/// item.
fn push(items: &mut Vec<Item>, item: Item) {
    let same = |i: &&mut Item| i.kind.is_callable() && i.name() == item.name();
    match items.iter_mut().find(same) {
        Some(existing) if item.kind.is_callable() => existing.add_overload(item),
        _ => items.push(item),
    }
}

/// The byte offset where line `line` (from 1) of `source` starts.
fn line_start(source: &str, line: u32) -> usize {
    if line <= 1 {
        return 0;
    }
    source
        .match_indices('\n')
        .nth(line as usize - 2)
        .map_or(source.len(), |(at, _)| at + 1)
}
