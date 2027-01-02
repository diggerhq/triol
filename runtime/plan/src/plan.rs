use crate::fixups::{self, FixupError, RawKind};
use crate::macho::{self, DepKind, Image, Kind, S_MOD_INIT_FUNC_POINTERS, VM_PROT_EXECUTE};
use crate::tlv::{self, PlannedTlv};
use crate::trie::{self, Export, TrieError};
use crate::{ErrorKind, Malformed, PlanError, Unsupported};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

pub const PAGE: u64 = 0x4000;
// Full host closure measured 730,063 raw fixups plus 395 weak overlays.
pub const HOST_FIXUPS: usize = 786_432;
pub const MAX_IMAGES: usize = 80;
pub const LARGE_MAX_IMAGES: usize = 160;
/// Exclusive upper bound of user virtual addresses in this profile.
pub const USER_VA_END: u64 = 1 << 47;

/// The guest image store: exact install path -> immutable bytes. No search paths.
pub trait Store {
    fn get(&self, path: &str) -> Option<&[u8]>;

    /// CPU staging budget. C03 requires verified aliases before mapping.
    fn cpu_frames(&self) -> bool {
        false
    }

    /// Opt in to wider aliases planning only. The loader independently
    /// requires signature enforcement before accepting a wider plan.
    fn large_store(&self) -> bool {
        false
    }
}

impl Store for [(&str, &[u8])] {
    fn get(&self, path: &str) -> Option<&[u8]> {
        self.iter().find(|(p, _)| *p == path).map(|(_, b)| *b)
    }
}

pub struct Request<'r> {
    /// Store path of the main executable.
    pub main: &'r str,
    /// Slide per store path; images not listed get slide 0.
    pub slides: &'r [(&'r str, u64)],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedSegment {
    pub name: String,
    pub va: u64,
    pub vmsize: u64,
    pub fileoff: u64,
    pub filesize: u64,
    pub initprot: u32,
    pub maxprot: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedDep {
    /// 1-based two-level-namespace ordinal.
    pub ordinal: u32,
    pub path: String,
    pub kind: &'static str,
    /// Index into `LinkPlan::images`; None only for an absent weak dylib.
    pub image: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedImage {
    pub path: String,
    pub kind: &'static str,
    pub slide: u64,
    /// Slid Mach header address.
    pub base: u64,
    pub deps: Vec<PlannedDep>,
    pub segments: Vec<PlannedSegment>,
    /// Accepted but unused load commands (e.g. code signature, symbol table).
    pub ignored: Vec<u32>,
    /// Thread-local variables (A12-1); None when the image has none.
    pub tlv: Option<PlannedTlv>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Rebase {
        value: u64,
    },
    Bind {
        symbol: String,
        ordinal: i64,
        from: Option<usize>,
        weak_import: bool,
        resolved: bool,
        lazy: bool,
        /// Resolved by a flat-namespace search (image has no MH_TWOLEVEL): every loaded
        /// image in load order, first definition wins. `from` is the image that won.
        flat: bool,
        value: u64,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixupAction {
    pub image: usize,
    /// Slid address of the 8-byte location to store `value` into.
    pub addr: u64,
    pub action: Action,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkPlan {
    /// images[0] is the main executable; the rest in breadth-first load order.
    pub images: Vec<PlannedImage>,
    pub dylinker: Option<String>,
    pub entry_pc: u64,
    pub stack_size: u64,
    /// (image, slid initializer pc), dependencies before dependents.
    pub init_order: Vec<(usize, u64)>,
    /// Sorted by (image, addr).
    pub fixups: Vec<FixupAction>,
}

struct Loaded<'a> {
    path: String,
    img: Image<'a>,
    deps: Vec<Option<usize>>,
}

fn err(image: &str, kind: ErrorKind, detail: impl Into<String>) -> PlanError {
    PlanError {
        image: image.to_string(),
        kind,
        detail: detail.into(),
    }
}

fn chained_weak_lookup(img: &Image<'_>, profile: Profile) -> bool {
    profile == Profile::Aliases
        && !img.is_flat()
        && img.chained.is_some()
        && img.dyld_info.is_none()
        && img.flags & macho::MH_BINDS_TO_WEAK != 0
}

// Unlike classic overlays, a chained weak lookup is the original bind.
// Choose a direct definition in load order, allowing one strong override.
// Do not follow an alias into a different lookup scope.
fn chained_provider(
    path: &str,
    symbol: &str,
    exports: &[Vec<Export>],
    planned: &[PlannedImage],
) -> Result<Option<usize>, PlanError> {
    let reject = || {
        err(
            path,
            ErrorKind::Unsupported(Unsupported::WeakLookup),
            symbol,
        )
    };
    // Never coalesce storage from different TLV templates. The caller also
    // checks the slot, the defining image and the validated descriptor.
    let mut local_tlv = None;
    let mut first_weak = None;
    let mut strong = None;
    for (i, list) in exports.iter().enumerate() {
        let Ok(k) = list.binary_search_by(|e| e.name.as_str().cmp(symbol)) else {
            continue;
        };
        let e = &list[k];
        if e.alias.is_some() || e.absolute || local_tlv.is_some() {
            return Err(reject());
        }
        if e.thread_local {
            if !e.weak_def || strong.is_some() || first_weak.is_some() {
                return Err(reject());
            }
            local_tlv = Some(i);
            continue;
        }
        let value = planned[i].base.checked_add(e.offset).ok_or_else(reject)?;
        if !planned[i]
            .segments
            .iter()
            .any(|s| s.initprot != 0 && value >= s.va && value - s.va < s.vmsize)
        {
            return Err(reject());
        }
        if e.weak_def {
            first_weak.get_or_insert(i);
        } else if strong.replace(i).is_some() {
            return Err(reject());
        }
    }
    Ok(local_tlv.or(strong).or(first_weak))
}

// Main-image run paths only. Expand against guest names, without any
// filesystem, environment, symlink or framework fallback on the host.
fn run_dir(main: &str, raw: &str) -> Option<String> {
    if main.len() > 1024 || raw.len() > 1024 || macho::is_relative(main) {
        return None;
    }
    let expanded = if raw.starts_with('/') {
        raw.to_string()
    } else {
        let tail = raw
            .strip_prefix("@executable_path/")
            .or_else(|| raw.strip_prefix("@loader_path/"))?;
        format!("{}/{}", main.rsplit_once('/')?.0, tail)
    };
    let mut parts = Vec::new();
    for part in expanded.strip_prefix('/')?.split('/') {
        match part {
            "" | "." => continue,
            ".." => {
                parts.pop()?;
            }
            s if s.starts_with('@') => return None,
            s => parts.push(s),
        }
    }
    Some(format!("/{}", parts.join("/")))
}

fn rpath_suffix(name: &str) -> Option<&str> {
    let suffix = name.strip_prefix("@rpath/")?;
    (name.len() <= 1024 && suffix.split('/').all(|p| !matches!(p, "" | "." | "..")))
        .then_some(suffix)
}

fn first_unsupported(path: &str, img: &Image<'_>, profile: Profile) -> Result<(), PlanError> {
    let runpaths = profile == Profile::Aliases
        && img.kind == Kind::Executable
        && !img.rpaths.is_empty()
        && img.rpaths.iter().all(|r| run_dir(path, r).is_some())
        && img
            .deps
            .iter()
            .all(|d| !macho::is_relative(d.path) || rpath_suffix(d.path).is_some());
    match img.unsupported.iter().find(|u| {
        if runpaths && matches!(u, Unsupported::Rpath | Unsupported::RelativeDylibPath) {
            return false;
        }
        if matches!(u, Unsupported::InitFuncOffsets) && profile == Profile::Aliases {
            return false;
        }
        if matches!(u, Unsupported::WeakCoalescing) && chained_weak_lookup(img, profile) {
            return false;
        }
        img.kind != Kind::Dylib
            || !match u {
                Unsupported::LoadCommand(macho::LC_ROUTINES_64) => {
                    profile == Profile::Aliases && img.routine.is_some()
                }
                Unsupported::TlvVariablePointers => profile == Profile::Aliases && !img.is_flat(),
                Unsupported::ReexportDylib => profile != Profile::Strict,
                Unsupported::UpwardDylib => {
                    matches!(profile, Profile::Upward | Profile::Weak | Profile::Aliases)
                }
                Unsupported::WeakCoalescing => {
                    matches!(profile, Profile::Weak | Profile::Aliases)
                        && img.dyld_info.is_some()
                        && img.flags & macho::MH_BINDS_TO_WEAK != 0
                }
                _ => false,
            }
    }) {
        Some(u) => {
            let detail = match u {
                Unsupported::RelativeDylibPath => img
                    .deps
                    .iter()
                    .map(|d| d.path)
                    .find(|p| macho::is_relative(p))
                    .unwrap_or(""),
                _ => "",
            };
            Err(err(path, ErrorKind::Unsupported(u.clone()), detail))
        }
        None => Ok(()),
    }
}

fn fixup_err(path: &str, e: FixupError) -> PlanError {
    match e {
        FixupError::Malformed(m) => err(path, ErrorKind::Malformed(m), m.what),
        FixupError::Unsupported(u) => err(path, ErrorKind::Unsupported(u), ""),
        FixupError::Bounds {
            segment,
            offset,
            why,
        } => err(
            path,
            ErrorKind::FixupBounds {
                segment,
                offset,
                why,
            },
            why,
        ),
        FixupError::TooMany => err(path, ErrorKind::TooManyFixups, ""),
    }
}

fn trie_err(path: &str, e: TrieError) -> PlanError {
    match e {
        TrieError::Malformed(m) => err(path, ErrorKind::Malformed(m), m.what),
        TrieError::Unsupported(u) => err(path, ErrorKind::Unsupported(u), ""),
    }
}

fn exports_of(
    img: &Image<'_>,
    aliases: bool,
    large: bool,
    host: bool,
) -> Result<Vec<Export>, TrieError> {
    let b = img
        .dyld_info
        .map(|d| d.export)
        .or(img.exports_trie)
        .unwrap_or_default();
    trie::walk_bounded(
        &img.bytes[b.off as usize..b.off as usize + b.size as usize],
        b.off as u64,
        aliases,
        img.large_dylib(aliases, large),
        host.then_some(img.bytes.len()),
    )
}

/// List every unsupported mechanism found in one image without stopping at the first.
pub fn survey(bytes: &[u8]) -> Result<Vec<Unsupported>, Malformed> {
    let img = macho::parse(bytes)?;
    let mut out = img.unsupported.clone();
    if let Err(TrieError::Unsupported(u)) = exports_of(&img, false, false, false) {
        out.push(u);
    }
    if let Err(FixupError::Unsupported(u)) = fixups::decode(&img) {
        out.push(u);
    }
    out.dedup();
    Ok(out)
}

fn load<'a, S: Store + ?Sized>(
    store: &'a S,
    req: &Request<'_>,
    profile: Profile,
    host: bool,
) -> Result<Vec<Loaded<'a>>, PlanError> {
    let image_limit = if profile == Profile::Aliases && (host || store.large_store()) {
        LARGE_MAX_IMAGES
    } else {
        MAX_IMAGES
    };
    let bytes = store
        .get(req.main)
        .ok_or_else(|| err(req.main, ErrorKind::MissingDylib, req.main))?;
    let img = macho::parse(bytes).map_err(|m| err(req.main, ErrorKind::Malformed(m), m.what))?;
    first_unsupported(req.main, &img, profile)?;
    if img.kind != Kind::Executable {
        return Err(err(req.main, ErrorKind::NotAnExecutable, ""));
    }
    let mut imgs = alloc::vec![Loaded {
        path: req.main.to_string(),
        img,
        deps: Vec::new()
    }];
    let mut i = 0;
    while i < imgs.len() {
        let deps: Vec<(DepKind, &'a str)> =
            imgs[i].img.deps.iter().map(|d| (d.kind, d.path)).collect();
        let mut links = Vec::new();
        for (kind, install) in deps {
            let resolved;
            let path = if let Some(suffix) = rpath_suffix(install) {
                resolved = imgs[i].img.rpaths.iter().find_map(|r| {
                    let dir = run_dir(req.main, r)?;
                    let candidate = format!("{}/{}", dir.trim_end_matches('/'), suffix);
                    (candidate.len() <= 1024 && store.get(&candidate).is_some())
                        .then_some(candidate)
                });
                let Some(candidate) = resolved.as_deref() else {
                    if kind == DepKind::Weak {
                        links.push(None);
                        continue;
                    }
                    return Err(err(&imgs[i].path, ErrorKind::MissingDylib, install));
                };
                candidate
            } else {
                install
            };
            if let Some(j) = imgs.iter().position(|l| l.path == path) {
                if j != 0 && imgs[j].img.id != Some(install) {
                    return Err(err(path, ErrorKind::IdMismatch, install));
                }
                links.push(Some(j));
                continue;
            }
            let Some(bytes) = store.get(path) else {
                if kind == DepKind::Weak {
                    links.push(None);
                    continue;
                }
                return Err(err(&imgs[i].path, ErrorKind::MissingDylib, path));
            };
            let img = macho::parse_dependency(bytes, host)
                .map_err(|m| err(path, ErrorKind::Malformed(m), m.what))?;
            first_unsupported(path, &img, profile)?;
            if img.kind != Kind::Dylib {
                return Err(err(path, ErrorKind::NotADylib, path));
            }
            if img.id != Some(install) {
                return Err(err(path, ErrorKind::IdMismatch, img.id.unwrap_or("")));
            }
            if imgs.len() >= image_limit {
                return Err(err(path, ErrorKind::TooManyImages, ""));
            }
            links.push(Some(imgs.len()));
            imgs.push(Loaded {
                path: path.to_string(),
                img,
                deps: Vec::new(),
            });
        }
        imgs[i].deps = links;
        i += 1;
    }
    Ok(imgs)
}

#[derive(Clone, Copy, Default)]
struct ImageSet([u64; LARGE_MAX_IMAGES.div_ceil(64)]);

impl ImageSet {
    fn insert(&mut self, index: usize) {
        self.0[index / 64] |= 1 << (index % 64);
    }

    fn contains(&self, index: usize) -> bool {
        self.0[index / 64] & (1 << (index % 64)) != 0
    }

    fn covers(&self, other: &Self) -> bool {
        self.0.iter().zip(other.0).all(|(a, b)| a & b == b)
    }
}

// Warshall closure. A DFS back edge alone cannot establish that
// another branch of the same component has no initializer.
fn reachable(edges: &[Vec<usize>]) -> Vec<ImageSet> {
    let mut reach = alloc::vec![ImageSet::default(); edges.len()];
    for (row, deps) in reach.iter_mut().zip(edges) {
        for &j in deps {
            row.insert(j);
        }
    }
    for k in 0..edges.len() {
        let targets = reach[k];
        for row in &mut reach {
            if row.contains(k) {
                for (bits, add) in row.0.iter_mut().zip(targets.0) {
                    *bits |= add;
                }
            }
        }
    }
    reach
}

// Only admit a nontrivial component already strongly connected by ordinary
// loads. Upward constraints must not enlarge it. No member may carry
// constructors, self edges or internal re-exports. Keep every outgoing edge.
fn inert_components(imgs: &[Loaded<'_>], before: &[Vec<usize>]) -> Vec<ImageSet> {
    let ordinary: Vec<Vec<usize>> = imgs
        .iter()
        .map(|l| {
            l.img
                .deps
                .iter()
                .zip(&l.deps)
                .filter_map(|(dep, &link)| {
                    if dep.kind == DepKind::Normal {
                        link
                    } else {
                        None
                    }
                })
                .collect()
        })
        .collect();
    let normal = reachable(&ordinary);
    let full = reachable(before);
    let mut safe = alloc::vec![ImageSet::default(); imgs.len()];
    for (i, row) in full.iter().enumerate() {
        let mut group = ImageSet::default();
        let mut members = 0;
        for (j, back) in full.iter().enumerate() {
            if row.contains(j) && back.contains(i) {
                group.insert(j);
                members += 1;
            }
        }
        if members < 2 {
            continue;
        }
        if imgs.iter().enumerate().all(|(j, l)| {
            !group.contains(j)
                || (normal[j].covers(&group)
                    && !before[j].contains(&j)
                    && l.img.routine.is_none()
                    && !l.img.sections.iter().any(|s| {
                        matches!(s.ty, S_MOD_INIT_FUNC_POINTERS | macho::S_INIT_FUNC_OFFSETS)
                            && s.size != 0
                    })
                    && !l.img.deps.iter().zip(&l.deps).any(|(dep, link)| {
                        dep.kind == DepKind::Reexport && link.is_some_and(|k| group.contains(k))
                    }))
        }) {
            safe[i] = group;
        }
    }
    safe
}

// Keep load ordinals untouched. Only initializer precedence reverses for
// upward edges. An upward-only target may be unreachable in this graph,
// so visit all remaining dylibs before finishing the executable.
fn init_order(imgs: &[Loaded<'_>], profile: Profile) -> Result<Vec<usize>, PlanError> {
    let mut before = alloc::vec![Vec::new(); imgs.len()];
    for (i, image) in imgs.iter().enumerate() {
        for (dep, link) in image.img.deps.iter().zip(&image.deps) {
            let Some(j) = *link else { continue };
            if dep.kind == DepKind::Upward {
                before[j].push(i);
            } else {
                before[i].push(j);
            }
        }
    }
    let inert = if matches!(profile, Profile::Upward | Profile::Weak | Profile::Aliases) {
        inert_components(imgs, &before)
    } else {
        alloc::vec![ImageSet::default(); imgs.len()]
    };
    before[0].extend(1..imgs.len());
    let mut order = Vec::new();
    // 0 white, 1 on stack, 2 done
    let mut color = alloc::vec![0u8; imgs.len()];
    let mut stack: Vec<(usize, usize)> = alloc::vec![(0, 0)];
    color[0] = 1;
    while let Some(&mut (n, ref mut k)) = stack.last_mut() {
        if let Some(&d) = before[n].get(*k) {
            *k += 1;

            match color[d] {
                0 => {
                    color[d] = 1;
                    stack.push((d, 0));
                }
                1 if inert[n].contains(d) => continue,
                1 => {
                    let from = stack.iter().position(|&(x, _)| x == d).unwrap_or(0);
                    let mut path: Vec<&str> = stack[from..]
                        .iter()
                        .map(|&(x, _)| imgs[x].path.as_str())
                        .collect();
                    path.push(imgs[d].path.as_str());
                    return Err(err(
                        &imgs[n].path,
                        ErrorKind::Unsupported(Unsupported::DependencyCycle),
                        path.join(" -> "),
                    ));
                }
                _ => {}
            }
        } else {
            order.push(n);
            color[n] = 2;
            stack.pop();
        }
    }
    Ok(order)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Profile {
    Strict,
    Reexports,
    Upward,
    Weak,
    Aliases,
}

/// First loaded image, in load order (main first, then breadth-first), that exports
/// `symbol`. None when no image does.
fn flat_lookup(exports: &[Vec<Export>], symbol: &str) -> Option<usize> {
    exports
        .iter()
        .position(|ex| ex.binary_search_by(|e| e.name.as_str().cmp(symbol)).is_ok())
}

pub fn plan<S: Store + ?Sized>(store: &S, req: &Request<'_>) -> Result<LinkPlan, PlanError> {
    build(store, req, Profile::Strict, None).map(|(plan, _)| plan)
}

/// Plan whole-dylib re-exports for independent analysis. The default loader
/// continues to use plan() until it validates indirect provider provenance.
pub fn plan_with_reexports<S: Store + ?Sized>(
    store: &S,
    req: &Request<'_>,
) -> Result<LinkPlan, PlanError> {
    build(store, req, Profile::Reexports, None).map(|(plan, _)| plan)
}

/// Experimental whole-dylib re-exports plus required upward dependencies.
/// Reject contradictory initializer precedence rather than breaking cycles.
pub fn plan_with_upward<S: Store + ?Sized>(
    store: &S,
    req: &Request<'_>,
) -> Result<LinkPlan, PlanError> {
    build(store, req, Profile::Upward, None).map(|(plan, _)| plan)
}

/// Opt in to checked classic weak-definition pointer overlays.
pub fn plan_with_weak<S: Store + ?Sized>(
    store: &S,
    req: &Request<'_>,
) -> Result<LinkPlan, PlanError> {
    build(store, req, Profile::Weak, None).map(|(plan, _)| plan)
}

/// Include checked prefix terminals and direct export aliases.
pub fn plan_with_aliases<S: Store + ?Sized>(
    store: &S,
    req: &Request<'_>,
) -> Result<LinkPlan, PlanError> {
    build(store, req, Profile::Aliases, None).map(|(plan, _)| plan)
}

/// Build the aliases plan and look up one regular export in the named image's
/// two-level scope. The index is the final provider in the returned plan.
/// An absent image or symbol gives None. The caller checks actual mappings
/// and permissions before using the slid address as code or data.
pub fn plan_with_lookup<S: Store + ?Sized>(
    store: &S,
    req: &Request<'_>,
    image: &str,
    symbol: &str,
) -> Result<(LinkPlan, Option<(usize, u64)>), PlanError> {
    build(store, req, Profile::Aliases, Some((image, symbol)))
}

// Precompute local-first, depth-first search in load-command order. Visit
// each image once per root even when many umbrellas share the same children.
fn providers(imgs: &[Loaded<'_>], root: usize) -> Vec<usize> {
    let mut order = Vec::new();
    let mut seen = [false; LARGE_MAX_IMAGES];
    let mut stack = alloc::vec![root];
    while let Some(i) = stack.pop() {
        if seen[i] {
            continue;
        }
        seen[i] = true;
        order.push(i);
        let l = &imgs[i];
        for (dep, link) in l.img.deps.iter().zip(&l.deps).rev() {
            if dep.kind == DepKind::Reexport {
                stack.extend(*link);
            }
        }
    }
    order
}

fn build<S: Store + ?Sized>(
    store: &S,
    req: &Request<'_>,
    profile: Profile,
    lookup: Option<(&str, &str)>,
) -> Result<(LinkPlan, Option<(usize, u64)>), PlanError> {
    build_bounded(
        store,
        req,
        profile,
        lookup,
        profile == Profile::Aliases && store.large_store() && store.cpu_frames(),
    )
}

/// Inspect a single host input. Propagate structural and budget errors even
/// when the regular survey would only collect unsupported mechanisms.
#[cfg(not(target_os = "none"))]
pub fn survey_host_aliases(path: &str, bytes: &[u8]) -> Result<Vec<Unsupported>, PlanError> {
    let img = macho::parse_dependency(bytes, true)
        .map_err(|m| err(path, ErrorKind::Malformed(m), m.what))?;
    let mut out = img.unsupported.clone();
    if let Err(e) = exports_of(&img, true, true, true) {
        match e {
            TrieError::Unsupported(u) => out.push(u),
            _ => return Err(trie_err(path, e)),
        }
    }
    if let Err(e) = fixups::decode_profile(&img, true, true, Some(HOST_FIXUPS)) {
        match e {
            FixupError::Unsupported(u) => out.push(u),
            _ => return Err(fixup_err(path, e)),
        }
    }
    out.dedup();
    Ok(out)
}

/// Host diagnostics only. No guest mapping or signature verification.
#[cfg(not(target_os = "none"))]
pub fn plan_host_aliases(
    store: &[(&str, &[u8])],
    req: &Request<'_>,
) -> Result<LinkPlan, PlanError> {
    build_bounded(store, req, Profile::Aliases, None, true).map(|(plan, _)| plan)
}

fn build_bounded<S: Store + ?Sized>(
    store: &S,
    req: &Request<'_>,
    profile: Profile,
    lookup: Option<(&str, &str)>,
    host: bool,
) -> Result<(LinkPlan, Option<(usize, u64)>), PlanError> {
    let imgs = load(store, req, profile, host)?;
    let large = host || store.large_store();
    let order = init_order(&imgs, profile)?;

    // Slides and slid segment layout.
    let mut planned = Vec::new();
    for l in &imgs {
        let slide = req
            .slides
            .iter()
            .find(|(p, _)| *p == l.path)
            .map(|&(_, s)| s)
            .unwrap_or(0);
        if slide % PAGE != 0 {
            return Err(err(
                &l.path,
                ErrorKind::Slide {
                    why: "slide is not a multiple of 16 KiB",
                },
                format!("{slide:#x}"),
            ));
        }
        if slide != 0 && !l.img.is_pie() {
            return Err(err(
                &l.path,
                ErrorKind::Unsupported(Unsupported::NonPieSlide),
                format!("{slide:#x}"),
            ));
        }
        let mut segs = Vec::new();
        for s in &l.img.segments {
            let va = s
                .vmaddr
                .checked_add(slide)
                .filter(|v| v.checked_add(s.vmsize).map_or(false, |e| e <= USER_VA_END));
            let va = va.ok_or_else(|| {
                err(
                    &l.path,
                    ErrorKind::Slide {
                        why: "slid segment outside user VA",
                    },
                    s.name(),
                )
            })?;
            segs.push(PlannedSegment {
                name: s.name().to_string(),
                va,
                vmsize: s.vmsize,
                fileoff: s.fileoff,
                filesize: s.filesize,
                initprot: s.initprot,
                maxprot: s.maxprot,
            });
        }
        let deps = l
            .img
            .deps
            .iter()
            .zip(&l.deps)
            .enumerate()
            .map(|(i, (d, &link))| PlannedDep {
                ordinal: i as u32 + 1,
                path: d.path.to_string(),
                kind: d.kind.as_str(),
                image: link,
            })
            .collect();
        planned.push(PlannedImage {
            path: l.path.clone(),
            kind: if l.img.kind == Kind::Executable {
                "executable"
            } else {
                "dylib"
            },
            slide,
            base: l.img.base() + slide,
            deps,
            segments: segs,
            ignored: l.img.ignored.clone(),
            tlv: None,
        });
    }
    // No two images may overlap once slid.
    for (i, a) in planned.iter().enumerate() {
        for b in &planned[i + 1..] {
            for x in a.segments.iter().filter(|s| s.vmsize != 0) {
                for y in b.segments.iter().filter(|s| s.vmsize != 0) {
                    if x.va < y.va + y.vmsize && y.va < x.va + x.vmsize {
                        return Err(err(&b.path, ErrorKind::ImageOverlap, a.path.clone()));
                    }
                }
            }
        }
    }

    let mut exports = Vec::new();
    for l in &imgs {
        exports.push(
            exports_of(&l.img, profile == Profile::Aliases, large, host)
                .map_err(|e| trie_err(&l.path, e))?,
        );
    }

    let search: Vec<_> = if profile != Profile::Strict {
        (0..imgs.len()).map(|i| providers(&imgs, i)).collect()
    } else {
        Vec::new()
    };
    let mut aliases = alloc::collections::BTreeMap::new();
    if profile == Profile::Aliases {
        for (i, list) in exports.iter().enumerate() {
            for (k, e) in list.iter().enumerate() {
                let Some((ordinal, rename)) = &e.alias else {
                    continue;
                };
                let path = &imgs[i].path;
                let dep = imgs[i]
                    .deps
                    .get(ordinal - 1)
                    .copied()
                    .flatten()
                    .ok_or_else(|| err(path, ErrorKind::BadOrdinal(*ordinal as i64), &e.name))?;
                let symbol = if rename.is_empty() { &e.name } else { rename };
                let (j, idx) = search[dep]
                    .iter()
                    .find_map(|&j| {
                        exports[j]
                            .binary_search_by(|x| x.name.cmp(symbol))
                            .ok()
                            .map(|idx| (j, idx))
                    })
                    .ok_or_else(|| err(path, ErrorKind::UnresolvedSymbol, symbol))?;
                if exports[j][idx].thread_local {
                    return Err(err(
                        path,
                        ErrorKind::Unsupported(Unsupported::TlvExport),
                        symbol,
                    ));
                }
                if exports[j][idx].alias.is_some() || j == i {
                    return Err(err(
                        path,
                        ErrorKind::Unsupported(Unsupported::ExportReexport),
                        symbol,
                    ));
                }
                aliases.insert((i, k), (j, idx));
            }
        }
    }
    let resolve = |root: usize, symbol: &str| {
        let scope = search
            .get(root)
            .map(Vec::as_slice)
            .unwrap_or(core::slice::from_ref(&root));
        scope.iter().find_map(|&t| {
            let ex = &exports[t];
            ex.binary_search_by(|e| e.name.as_str().cmp(symbol))
                .ok()
                .map(|k| {
                    let (j, idx) = aliases.get(&(t, k)).copied().unwrap_or((t, k));
                    (j, &exports[j][idx])
                })
        })
    };
    // Charge raw entries before any valid lazy pair or overlay collapses.
    let mut fixups_left = host.then_some(HOST_FIXUPS);
    let mut actions: Vec<FixupAction> = Vec::new();
    for (ii, l) in imgs.iter().enumerate() {
        let raw = fixups::decode_profile(&l.img, profile == Profile::Aliases, large, fixups_left)
            .map_err(|e| fixup_err(&l.path, e))?;
        if let Some(left) = &mut fixups_left {
            *left -= raw.len();
        }
        let slide = planned[ii].slide;
        let flat = l.img.is_flat();
        let start = actions.len();
        let mut addend_addrs = Vec::new();
        // A pointer section must consist entirely of eager descriptor imports.
        // Count slots without allocating from an untrusted section length.
        let mut local_threads = alloc::collections::BTreeSet::new();
        let mut remaining = 0_u64;
        let bad_pointer = || {
            err(
                &l.path,
                ErrorKind::Unsupported(Unsupported::TlvVariablePointers),
                "invalid TLV pointer section",
            )
        };
        let pointers: Vec<_> = l
            .img
            .sections
            .iter()
            .filter(|s| s.ty == macho::S_THREAD_LOCAL_VARIABLE_POINTERS)
            .collect();
        for s in &pointers {
            let seg = &l.img.segments[s.segment];
            if s.size == 0
                || s.size % 8 != 0
                || s.align < 3
                || s.align > 31
                || s.addr % (1_u64 << s.align) != 0
                || seg.initprot != (macho::VM_PROT_READ | macho::VM_PROT_WRITE)
                || s.addr - seg.vmaddr + s.size > seg.filesize
                || l.img.sections.iter().any(|other| {
                    !core::ptr::eq(*s, other)
                        && other.size != 0
                        && other.addr < s.addr + s.size
                        && s.addr < other.addr + other.size
                })
            {
                return Err(bad_pointer());
            }
            remaining = remaining.checked_add(s.size / 8).ok_or_else(bad_pointer)?;
        }
        let chained_main = ii == 0 && profile == Profile::Aliases && l.img.chained.is_some();
        let mut type_names = alloc::collections::BTreeSet::new();
        if profile == Profile::Aliases
            && l.img.kind == Kind::Dylib
            && l.img.dyld_info.is_some()
            && !flat
        {
            for f in &raw {
                if let RawKind::Bind {
                    symbol,
                    ordinal,
                    addend: 16,
                    lazy: false,
                    weak_import: false,
                } = f.kind
                {
                    if ordinal > 0 && class_vtable(symbol) {
                        let segment = &l.img.segments[f.segment];
                        type_names.insert(segment.vmaddr + f.offset + 8);
                    }
                }
            }
        }
        for f in raw {
            let addr = l.img.segments[f.segment].vmaddr + f.offset + slide;
            let action = match f.kind {
                RawKind::Rebase { target } => {
                    let tag = target & DATA_TAG;
                    let low = target & !DATA_TAG;
                    let fail = || {
                        err(
                            &l.path,
                            ErrorKind::RebaseTarget { addr },
                            format!("{target:#x}"),
                        )
                    };
                    if l.img.segment_of_va(low).is_none() {
                        return Err(fail());
                    }
                    if tag != 0 {
                        let valid = if chained_main {
                            tagged_data(&l.img, addr - slide, low)
                        } else {
                            type_names.contains(&(addr - slide))
                                && type_name(&l.img, addr - slide, low)
                        };
                        if !valid {
                            return Err(fail());
                        }
                    }
                    let slid = low
                        .checked_add(slide)
                        .filter(|v| *v < USER_VA_END)
                        .ok_or_else(fail)?;
                    Action::Rebase { value: slid | tag }
                }
                RawKind::Bind {
                    ordinal,
                    symbol,
                    weak_import,
                    addend,
                    lazy,
                } => {
                    let from = match ordinal {
                        // Flat namespace: the ordinal does not pick the source image. It is
                        // still checked, and weak lookup (-3) stays outside the subset.
                        o if flat && (-2..=0).contains(&o)
                            || flat && o > 0 && (o as usize) <= l.deps.len() =>
                        {
                            flat_lookup(&exports, symbol)
                        }
                        0 => Some(ii),
                        -1 => Some(0),
                        -2 => {
                            return Err(err(
                                &l.path,
                                ErrorKind::Unsupported(Unsupported::FlatLookup),
                                symbol,
                            ))
                        }
                        -3 if chained_weak_lookup(&l.img, profile) && addend == 0 => {
                            chained_provider(&l.path, symbol, &exports, &planned)?
                        }
                        -3 => {
                            return Err(err(
                                &l.path,
                                ErrorKind::Unsupported(Unsupported::WeakLookup),
                                symbol,
                            ))
                        }
                        o if o > 0 && (o as usize) <= l.deps.len() => l.deps[o as usize - 1],
                        o => return Err(err(&l.path, ErrorKind::BadOrdinal(o), symbol)),
                    };
                    if addend != 0 {
                        addend_addrs.push(addr);
                    }
                    let found = from.and_then(|root| resolve(root, symbol));
                    match found {
                        Some((t, e)) => {
                            if e.thread_local {
                                let valid_source = if e.weak_def {
                                    ordinal == -3
                                        && t == ii
                                        && l.img.flags & macho::MH_WEAK_DEFINES != 0
                                } else {
                                    ordinal > 0
                                };
                                if !valid_source
                                    || weak_import
                                    || lazy
                                    || addend != 0
                                    || !pointers.iter().any(|s| {
                                        s.segment == f.segment
                                            && addr % 8 == 0
                                            && (s.addr..s.addr + s.size).contains(&(addr - slide))
                                    })
                                {
                                    return Err(err(
                                        &l.path,
                                        ErrorKind::Unsupported(Unsupported::TlvExport),
                                        symbol,
                                    ));
                                }
                                if e.weak_def {
                                    local_threads.insert(e.name.as_str());
                                }
                                remaining = remaining.checked_sub(1).ok_or_else(bad_pointer)?;
                            }
                            let v = if e.absolute {
                                e.offset
                            } else {
                                planned[t].base.wrapping_add(e.offset)
                            };
                            let value = v.wrapping_add(addend as u64);
                            Action::Bind {
                                symbol: symbol.to_string(),
                                ordinal,
                                from: Some(t),
                                weak_import,
                                resolved: true,
                                lazy,
                                flat,
                                value,
                            }
                        }
                        None if weak_import => Action::Bind {
                            symbol: symbol.to_string(),
                            ordinal,
                            from,
                            weak_import,
                            resolved: false,
                            lazy,
                            flat,
                            value: 0,
                        },
                        None => {
                            let dep = match from {
                                _ if ordinal == -3 => "weak lookup",
                                _ if flat => "flat namespace",
                                Some(t) => imgs[t].path.as_str(),
                                None => "absent weak dylib",
                            };
                            return Err(err(
                                &l.path,
                                ErrorKind::UnresolvedSymbol,
                                format!("{symbol} in {dep}"),
                            ));
                        }
                    }
                }
            };
            actions.push(FixupAction {
                image: ii,
                addr,
                action,
            });
        }
        if remaining != 0 {
            return Err(bad_pointer());
        }
        actions[start..].sort_by_key(|a| a.addr);
        if matches!(profile, Profile::Weak | Profile::Aliases) {
            if let Some(info) = l.img.dyld_info.filter(|d| d.weak_bind.size != 0) {
                let overlays = fixups::decode_weak(&l.img, info.weak_bind, fixups_left)
                    .map_err(|e| fixup_err(&l.path, e))?;
                if let Some(left) = &mut fixups_left {
                    *left -= overlays.len();
                }
                apply_weak(
                    ii,
                    l,
                    &planned,
                    &exports,
                    &mut actions,
                    start,
                    overlays,
                    &addend_addrs,
                )?;
            }
        }
        if profile == Profile::Aliases && l.img.dyld_info.is_some() {
            // Stable address sort preserves rebase-before-bind stream order.
            // Keep only the eager result, never publish the helper pointer.
            actions.dedup_by(|next, prior| {
                if prior.image != ii || next.image != ii || prior.addr != next.addr {
                    return false;
                }
                let Action::Rebase { value } = prior.action else {
                    return false;
                };
                if !matches!(
                    next.action,
                    Action::Bind {
                        resolved: true,
                        from: Some(_),
                        ..
                    }
                ) || addend_addrs.contains(&prior.addr)
                    || !lazy_pair(&l.img, prior.addr - slide, value - slide)
                {
                    return false;
                }
                core::mem::swap(prior, next);
                true
            });
        }
        for w in actions[start..].windows(2) {
            if w[0].addr == w[1].addr {
                return Err(err(
                    &l.path,
                    ErrorKind::DuplicateFixup { addr: w[0].addr },
                    format!("{:#x}", w[0].addr),
                ));
            }
        }
        for (index, action) in actions[start..].iter().enumerate() {
            let Action::Rebase { value } = action.action else {
                continue;
            };
            // Classic RTTI additionally requires the adjacent libc++abi
            // vtable. Chained data offsets were checked by section above.
            if value & DATA_TAG == 0 || chained_main {
                continue;
            }
            let valid = index.checked_sub(1).is_some_and(|i| {
                let prior = &actions[start + i];
                let Action::Bind {
                    symbol,
                    from: Some(provider),
                    resolved: true,
                    value: table,
                    ..
                } = &prior.action
                else {
                    return false;
                };
                let abi = &planned[*provider];
                prior.addr + 8 == action.addr
                    && class_vtable(symbol)
                    && abi.path == "/usr/lib/libc++abi.dylib"
                    && exports[*provider].iter().any(|e| {
                        e.name == *symbol
                            && !e.absolute
                            && e.alias.is_none()
                            && abi
                                .base
                                .checked_add(e.offset)
                                .and_then(|v| v.checked_add(16))
                                == Some(*table)
                    })
                    && abi.segments.iter().any(|seg| {
                        seg.initprot & 1 != 0
                            && *table >= seg.va + 16
                            && *table - seg.va < seg.filesize.min(seg.vmsize)
                    })
            });
            if !valid {
                return Err(err(
                    &l.path,
                    ErrorKind::RebaseTarget { addr: action.addr },
                    "unverified typeinfo vtable",
                ));
            }
        }
        planned[ii].tlv = tlv::plan_image(&l.img, slide, &actions[start..], &addend_addrs)
            .map_err(|(kind, detail)| err(&l.path, kind, detail))?;
        // Validate every provider, even if its consumer was visited first.
        // Never let a normal pointer bind consume a thread-local symbol.
        for e in exports[ii].iter().filter(|e| e.thread_local) {
            let image = &planned[ii];
            let descriptor = image.base.checked_add(e.offset).is_some_and(|addr| {
                image.tlv.as_ref().is_some_and(|t| {
                    t.descriptors
                        .binary_search_by_key(&addr, |d| d.addr)
                        .is_ok()
                })
            });
            if l.img.kind != Kind::Dylib
                || !descriptor
                || (e.weak_def && !local_threads.contains(e.name.as_str()))
            {
                return Err(err(
                    &l.path,
                    ErrorKind::Unsupported(Unsupported::TlvExport),
                    &e.name,
                ));
            }
        }
    }

    let exec_va = |ii: usize, pc: u64| {
        planned[ii].segments.iter().any(|s| {
            s.initprot & VM_PROT_EXECUTE != 0
                && pc >= s.va
                && pc + 4 <= s.va + s.filesize.min(s.vmsize)
        })
    };

    let mut inits = Vec::new();
    for ii in order {
        let l = &imgs[ii];
        // LC_ROUTINES_64 carries a preferred VA, not an image offset. Run
        // it after dependencies but before this image's section constructors.
        if let Some(addr) = l.img.routine {
            let fail = || {
                err(
                    &l.path,
                    ErrorKind::Initializer {
                        addr,
                        why: "invalid LC_ROUTINES_64 target",
                    },
                    "",
                )
            };
            let pc = addr.checked_add(planned[ii].slide).ok_or_else(fail)?;
            if addr == 0 || addr % 4 != 0 || pc >= USER_VA_END || !exec_va(ii, pc) {
                return Err(fail());
            }
            let mut hits = l
                .img
                .sections
                .iter()
                .filter(|s| s.addr < addr + 4 && addr < s.addr + s.size);
            let sec = hits.next().ok_or_else(fail)?;
            let seg = &l.img.segments[sec.segment];
            if hits.next().is_some()
                || sec.ty != macho::S_REGULAR
                || sec.name() != "__TEXT,__text"
                || sec.segname != seg.name
                || addr < sec.addr
                || addr + 4 > sec.addr + sec.size
                || seg.initprot != (macho::VM_PROT_READ | VM_PROT_EXECUTE)
                || seg.maxprot & macho::VM_PROT_WRITE != 0
            {
                return Err(fail());
            }
            inits.push((ii, pc));
        }
        for sec in l
            .img
            .sections
            .iter()
            .filter(|s| matches!(s.ty, S_MOD_INIT_FUNC_POINTERS | macho::S_INIT_FUNC_OFFSETS))
        {
            if sec.ty == macho::S_INIT_FUNC_OFFSETS {
                let seg = &l.img.segments[sec.segment];
                let off = sec.addr - seg.vmaddr;
                let fail = |why| {
                    err(
                        &l.path,
                        ErrorKind::Initializer {
                            addr: sec.addr,
                            why,
                        },
                        "",
                    )
                };
                if sec.addr % 4 != 0
                    || sec.size % 4 != 0
                    || sec.size > 64 * 4
                    || off + sec.size > seg.filesize
                    || seg.initprot != (macho::VM_PROT_READ | VM_PROT_EXECUTE)
                    || seg.maxprot & macho::VM_PROT_WRITE != 0
                    || l.img
                        .sections
                        .iter()
                        .any(|s| s.ty == S_MOD_INIT_FUNC_POINTERS && s.size != 0)
                {
                    return Err(fail("invalid initializer offset section"));
                }
                let at = (seg.fileoff + off) as usize;
                for word in l.img.bytes[at..at + sec.size as usize].chunks_exact(4) {
                    let offset = u32::from_le_bytes(word.try_into().unwrap()) as u64;
                    let pc = planned[ii]
                        .base
                        .checked_add(offset)
                        .ok_or_else(|| fail("initializer offset overflow"))?;
                    if pc % 4 != 0
                        || !exec_va(ii, pc)
                        || !l.img.sections.iter().any(|s| {
                            s.ty == macho::S_REGULAR
                                && s.name() == "__TEXT,__text"
                                && s.size >= 4
                                && pc >= s.addr + planned[ii].slide
                                && pc - (s.addr + planned[ii].slide) <= s.size - 4
                        })
                    {
                        return Err(fail("initializer offset outside text"));
                    }
                    inits.push((ii, pc));
                }
                continue;
            }
            if sec.size % 8 != 0 {
                return Err(err(
                    &l.path,
                    ErrorKind::Initializer {
                        addr: sec.addr,
                        why: "section size not a multiple of 8",
                    },
                    "",
                ));
            }
            for k in 0..sec.size / 8 {
                let addr = sec.addr + 8 * k + planned[ii].slide;
                let a = actions.iter().find(|a| a.image == ii && a.addr == addr);
                let pc = match a.map(|a| &a.action) {
                    Some(Action::Rebase { value }) => *value,
                    _ => {
                        return Err(err(
                            &l.path,
                            ErrorKind::Initializer {
                                addr,
                                why: "initializer slot without rebase",
                            },
                            format!("{addr:#x}"),
                        ))
                    }
                };
                if pc % 4 != 0 || !exec_va(ii, pc) {
                    return Err(err(
                        &l.path,
                        ErrorKind::Initializer {
                            addr,
                            why: "initializer not in executable code",
                        },
                        format!("{pc:#x}"),
                    ));
                }
                inits.push((ii, pc));
            }
        }
    }

    let main = &imgs[0];
    let (entryoff, stack_size) = main
        .img
        .main
        .ok_or_else(|| err(&main.path, ErrorKind::Entry { why: "no LC_MAIN" }, ""))?;
    let entry_pc = planned[0].base.checked_add(entryoff).ok_or_else(|| {
        err(
            &main.path,
            ErrorKind::Entry {
                why: "entry overflow",
            },
            "",
        )
    })?;
    if entry_pc % 4 != 0 || !exec_va(0, entry_pc) {
        return Err(err(
            &main.path,
            ErrorKind::Entry {
                why: "entry not in executable code",
            },
            format!("{entry_pc:#x}"),
        ));
    }

    // Validate the entire plan even for a missing lookup.
    let result = if let Some((image, symbol)) = lookup {
        let found = planned
            .iter()
            .position(|p| p.path == image)
            .and_then(|root| resolve(root, symbol));
        match found {
            None => None,
            Some((i, e)) => {
                let provider = &planned[i];
                if e.thread_local || e.absolute {
                    let kind = if e.thread_local {
                        Unsupported::TlvExport
                    } else {
                        Unsupported::ExportFlags(trie::KIND_ABSOLUTE)
                    };
                    return Err(err(&provider.path, ErrorKind::Unsupported(kind), symbol));
                }
                let va = provider
                    .base
                    .checked_add(e.offset)
                    .filter(|&v| v < USER_VA_END)
                    .ok_or_else(|| {
                        err(
                            &provider.path,
                            ErrorKind::Slide {
                                why: "export address out of range",
                            },
                            symbol,
                        )
                    })?;
                Some((i, va))
            }
        }
    } else {
        None
    };
    Ok((
        LinkPlan {
            images: planned,
            dylinker: main.img.dylinker.map(|s| s.to_string()),
            entry_pc,
            stack_size,
            init_order: inits,
            fixups: actions,
        },
        result,
    ))
}

// A weak stream refines an existing pointer, never creates a new write.
// Validate the pre-coalescing provider before selecting a global winner.
fn apply_weak(
    ii: usize,
    image: &Loaded<'_>,
    planned: &[PlannedImage],
    exports: &[Vec<Export>],
    actions: &mut Vec<FixupAction>,
    start: usize,
    overlays: Vec<fixups::RawFixup<'_>>,
    addends: &[u64],
) -> Result<(), PlanError> {
    use alloc::collections::BTreeMap;
    let reject = |name: &str| {
        err(
            &image.path,
            ErrorKind::Unsupported(Unsupported::WeakCoalescing),
            name,
        )
    };
    let mut slots = BTreeMap::new();
    for f in overlays {
        let RawKind::Bind { symbol, .. } = f.kind else {
            return Err(reject("expected pointer bind"));
        };
        let addr = planned[ii].segments[f.segment].va + f.offset;
        let (name, count) = slots.entry(addr).or_insert((symbol, 0usize));
        if *name != symbol || symbol.is_empty() {
            return Err(reject(symbol));
        }
        *count += 1;
    }
    let slice = &mut actions[start..];
    for (&addr, &(symbol, count)) in &slots {
        let fail = || reject(symbol);
        let lo = slice.partition_point(|a| a.addr < addr);
        let hi = slice.partition_point(|a| a.addr <= addr);
        if hi - lo != count
            || addends.contains(&addr)
            || slice[lo..hi].iter().any(|a| a != &slice[lo])
        {
            return Err(fail());
        }
        let (source, original, ordinal) = match &slice[lo].action {
            Action::Rebase { value } => (ii, *value, 0),
            Action::Bind {
                symbol: name,
                from: Some(i),
                value,
                ordinal,
                resolved: true,
                weak_import: false,
                lazy: false,
                flat: false,
            } if name == symbol => (*i, *value, *ordinal),
            _ => return Err(fail()),
        };
        let mut winner = None;
        let mut valid = false;
        for (i, list) in exports.iter().enumerate() {
            let Ok(k) = list.binary_search_by(|e| e.name.as_str().cmp(symbol)) else {
                continue;
            };
            let e = &list[k];
            if e.alias.is_some() {
                continue;
            }
            if e.absolute || e.thread_local {
                return Err(fail());
            }
            let value = planned[i].base.checked_add(e.offset).ok_or_else(fail)?;
            if !planned[i]
                .segments
                .iter()
                .any(|s| s.initprot != 0 && value >= s.va && value - s.va < s.vmsize)
            {
                return Err(fail());
            }
            if i == source && e.weak_def && original == value {
                valid = true;
            }
            // First weak in load order unless a unique strong definition exists.
            if !e.weak_def && matches!(winner, Some((_, _, false))) {
                return Err(fail());
            }
            if winner.is_none() || !e.weak_def {
                winner = Some((i, value, e.weak_def));
            }
        }
        if !valid {
            return Err(fail());
        }
        let (provider, value, _) = winner.ok_or_else(fail)?;
        for a in &mut slice[lo..hi] {
            a.action = Action::Bind {
                symbol: symbol.to_string(),
                ordinal,
                from: Some(provider),
                resolved: true,
                weak_import: false,
                lazy: false,
                flat: false,
                value,
            };
        }
    }
    // Only exact, matched repeated pairs may collapse. The normal duplicate
    // check still applies to every other location.
    actions.dedup_by(|a, b| {
        a.image == ii && b.image == ii && a.addr == b.addr && slots.contains_key(&a.addr)
    });
    Ok(())
}

// Accept only a pointer-sized lazy slot and a file-backed executable helper
// in the same image. Reject ambiguous section overlaps and other duplicate writes.
fn lazy_pair(img: &Image<'_>, slot: u64, helper: u64) -> bool {
    let section = |va: u64, width: u64| {
        let mut hits = img
            .sections
            .iter()
            .filter(|s| va < s.addr.saturating_add(s.size) && s.addr < va.saturating_add(width));
        let s = hits.next()?;
        let end = va.checked_add(width)?;
        let seg = &img.segments[s.segment];
        if hits.next().is_some()
            || va < s.addr
            || end > s.addr.checked_add(s.size)?
            || va < seg.vmaddr
            || end > seg.vmaddr.checked_add(seg.filesize)?
        {
            return None;
        }
        Some((s, seg))
    };
    let Some((ptr, _)) = section(slot, 8) else {
        return false;
    };
    let Some((stub, code)) = section(helper, 4) else {
        return false;
    };
    ptr.ty == 0x7
        && (slot - ptr.addr) % 8 == 0
        && helper % 4 == 0
        && code.initprot & VM_PROT_EXECUTE != 0
        && stub.name() == "__TEXT,__stub_helper"
}

// A tagged offset in the executable denotes data, never a callable PC.
// Both ends must be unambiguous and backed by the indicated segment.
fn tagged_data(img: &Image<'_>, slot: u64, target: u64) -> bool {
    let section = |va: u64, len: u64| {
        let end = va.checked_add(len)?;
        let mut hits = img
            .sections
            .iter()
            .filter(|s| s.addr < end && va < s.addr.saturating_add(s.size));
        let s = hits.next()?;
        let seg = &img.segments[s.segment];
        if hits.next().is_some()
            || s.segname != seg.name
            || va < s.addr
            || end > s.addr.checked_add(s.size)?
            || va < seg.vmaddr
            || end - seg.vmaddr > seg.filesize
        {
            return None;
        }
        Some((s.name(), s.ty, seg.initprot))
    };
    let (Some((src, 0, 3)), Some((dst, ty, 1 | 5))) = (section(slot, 8), section(target, 1)) else {
        return false;
    };
    matches!(
        (src.as_str(), dst.as_str(), ty),
        ("__DATA_CONST,__const", "__TEXT,__const", 0) | ("__DATA,__data", "__TEXT,__cstring", 2)
    )
}

const DATA_TAG: u64 = 1 << 63;

fn class_vtable(name: &str) -> bool {
    matches!(
        name,
        "__ZTVN10__cxxabiv117__class_type_infoE"
            | "__ZTVN10__cxxabiv120__si_class_type_infoE"
            | "__ZTVN10__cxxabiv121__vmi_class_type_infoE"
    )
}

// ARM64 non-unique C++ type names keep their discriminator when slid.
// Both the two-word record and its name must fit inside file-backed sections.
fn type_name(img: &Image<'_>, slot: u64, low: u64) -> bool {
    let Some(record) = slot.checked_sub(8) else {
        return false;
    };
    let mut fields = img
        .sections
        .iter()
        .filter(|s| s.addr < slot + 8 && record < s.addr.saturating_add(s.size));
    let Some(field) = fields.next() else {
        return false;
    };
    let seg = &img.segments[field.segment];
    if fields.next().is_some()
        || field.ty != 0
        || field.segname != seg.name
        || record % 8 != 0
        || record < field.addr
        || slot + 8 > field.addr.saturating_add(field.size)
        || !matches!(
            field.name().as_str(),
            "__DATA_CONST,__const" | "__DATA,__const_weak"
        )
        || seg.initprot & 1 == 0
        || record < seg.vmaddr
        || slot + 8 - seg.vmaddr > seg.filesize
    {
        return false;
    }
    let mut names = img
        .sections
        .iter()
        .filter(|s| low >= s.addr && low - s.addr < s.size);
    let Some(name) = names.next() else {
        return false;
    };
    let text = &img.segments[name.segment];
    if names.next().is_some()
        || name.ty != 0
        || name.segname != text.name
        || name.name() != "__TEXT,__const"
        || text.initprot & 3 != 1
        || low < text.vmaddr
    {
        return false;
    }
    let offset = low - text.vmaddr;
    let Some(available) = text.filesize.checked_sub(offset) else {
        return false;
    };
    let limit = available.min(name.size - (low - name.addr)).min(1025);
    let at = (text.fileoff + offset) as usize;
    let bytes = &img.bytes[at..at + limit as usize];
    let Some(n) = bytes.iter().position(|b| *b == 0) else {
        return false;
    };
    n > 0
        && bytes[..n]
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || *b == b'_')
}
