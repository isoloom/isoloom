//! The checks of what the command line writes: every example validates, generation is
//! deterministic, and the generated Terraform is valid for its providers.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, RwLock};

use crate::{Res, generate_all, process, repo};

/// How many folders `terraform validate` checks at once, once the provider cache is filled.
const VALIDATORS: usize = 4;

/// How many times `terraform init` is tried: the registry resets a connection now and then.
const INIT_TRIES: u32 = 3;

/// Every example validates (its files skipped) and lists its targets.
pub(super) fn examples(root: &Path) -> Res<bool> {
    let isoloom = generate_all::binary(root)?;
    let mut ok = true;
    for e in generate_all::examples(root)? {
        ok &= process::passed(Command::new(&isoloom).arg("validate").arg(&e).arg("--skip-files"))?;
        ok &= process::passed(Command::new(&isoloom).arg("targets").arg(&e).stdout(Stdio::null()))?;
    }
    Ok(ok)
}

/// Every example generated twice in its own folder, as a user runs it, gives the same files.
pub(super) fn determinism(root: &Path) -> Res<bool> {
    let isoloom = generate_all::binary(root)?;
    let mut same = true;
    for e in generate_all::examples(root)? {
        let first = generated(&isoloom, &e)?;
        let second = generated(&isoloom, &e)?;
        for path in differences(&first, &second) {
            eprintln!("{}: {} differs between two runs", e.display(), path.display());
            same = false;
        }
    }
    Ok(same)
}

/// The files `isoloom generate` writes into `example/.isoloom`, from a clean folder: each path
/// (relative to it) with its bytes.
fn generated(isoloom: &Path, example: &Path) -> Res<BTreeMap<PathBuf, Vec<u8>>> {
    let out = example.join(".isoloom");
    repo::remove(&out)?;
    if !process::passed(Command::new(isoloom).arg("generate").arg(example).stdout(Stdio::null()))? {
        return Err(format!("{} failed to generate", example.display()).into());
    }
    let mut files = BTreeMap::new();
    read_tree(&out, &out, &mut files)?;
    Ok(files)
}

fn read_tree(base: &Path, dir: &Path, files: &mut BTreeMap<PathBuf, Vec<u8>>) -> Res<()> {
    if !dir.is_dir() {
        return Ok(());
    }
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            read_tree(base, &path, files)?;
        } else {
            let relative = path.strip_prefix(base)?.to_path_buf();
            files.insert(relative, std::fs::read(&path)?);
        }
    }
    Ok(())
}

/// The paths only one of two trees has, or that the two hold different bytes at.
pub(super) fn differences<'a>(a: &'a BTreeMap<PathBuf, Vec<u8>>, b: &'a BTreeMap<PathBuf, Vec<u8>>) -> Vec<&'a Path> {
    let mut out: Vec<&Path> = a.iter().filter(|(p, bytes)| b.get(*p) != Some(bytes)).map(|(p, _)| p.as_path()).collect();
    out.extend(b.keys().filter(|p| !a.contains_key(*p)).map(PathBuf::as_path));
    out
}

/// Every generated Terraform module (`proxmox`, `esxi`, `cloud-docker/*`, `cloud-container/*`, `cloud-vm/*`) passes
/// `terraform validate`, its providers from the plugin cache (`TF_PLUGIN_CACHE_DIR`, by default
/// `terraform-plugin-cache` in the build folder).
pub(super) fn terraform(root: &Path) -> Res<bool> {
    let isoloom = generate_all::binary(root)?;
    let mut modules = Vec::new();
    for e in generate_all::examples(root)? {
        if !process::passed(Command::new(&isoloom).arg("generate").arg(&e).stdout(Stdio::null()))? {
            return Err(format!("{} failed to generate", e.display()).into());
        }
        for m in modules_of(&e.join(".isoloom"))? {
            let providers = providers_of(&m)?;
            modules.push((m, providers));
        }
    }
    let cache = std::env::var_os("TF_PLUGIN_CACHE_DIR").map_or_else(|| repo::target_dir(root).join("terraform-plugin-cache"), PathBuf::from);
    std::fs::create_dir_all(&cache)?;
    for gone in prune_unbuilt(&cache)? {
        println!("== the plugin cache's {} has no provider binary: removed", gone.display());
    }
    let (first, rest) = phases(&modules);
    let projects = Projects::of(modules.iter().map(|(m, _)| m.as_path()));
    // The cache isn't safe for concurrent writes: the modules that bring a provider it lacks fill
    // it in turn, then the others read it, a few at a time.
    let mut valid = true;
    for m in first {
        valid &= validate(m, &cache, &projects);
    }
    let queue = Mutex::new(rest.into_iter());
    let results = Mutex::new(true);
    std::thread::scope(|s| {
        for _ in 0..VALIDATORS {
            s.spawn(|| {
                while let Some(m) = queue.lock().ok().and_then(|mut q| q.next()) {
                    let ok = validate(m, &cache, &projects);
                    if let Ok(mut all) = results.lock() {
                        *all &= ok;
                    }
                }
            });
        }
    });
    Ok(valid && results.into_inner().unwrap_or(false))
}

/// Removes each provider of the plugin cache (`<host>/<namespace>/<type>/<version>/<platform>`)
/// whose folder holds no `terraform-provider-*` binary, and says which: Terraform takes such a
/// folder for the provider and never fetches it again ("provider binary not found"). A cache
/// restored without its binaries (CI's build-folder cache) or an interrupted fetch leaves them.
pub(super) fn prune_unbuilt(cache: &Path) -> Res<Vec<PathBuf>> {
    fn dirs(dir: &Path) -> Vec<PathBuf> {
        std::fs::read_dir(dir)
            .map(|d| d.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect())
            .unwrap_or_default()
    }
    let mut removed = Vec::new();
    let mut level = vec![cache.to_path_buf()];
    for _ in 0..5 {
        level = level.iter().flat_map(|d| dirs(d)).collect();
    }
    for platform in level {
        let built = std::fs::read_dir(&platform)?
            .flatten()
            .any(|e| e.file_name().to_string_lossy().starts_with("terraform-provider-"));
        if !built {
            repo::remove(&platform)?;
            removed.push(platform.strip_prefix(cache).unwrap_or(&platform).to_path_buf());
        }
    }
    Ok(removed)
}

/// The Terraform modules of a generated tree, sorted.
fn modules_of(out: &Path) -> Res<Vec<PathBuf>> {
    let mut found = Vec::new();
    for single in ["proxmox", "esxi"] {
        if out.join(single).is_dir() {
            found.push(out.join(single));
        }
    }
    for family in ["cloud-docker", "cloud-container", "cloud-vm"] {
        let dir = out.join(family);
        if dir.is_dir() {
            // A cloud's folder holds its module; the family's other folders (the checks' runner
            // scripts) aren't one.
            found.extend(std::fs::read_dir(&dir)?.flatten().map(|e| e.path()).filter(|p| p.join("main.tf").is_file()));
        }
    }
    found.sort();
    Ok(found)
}

/// A lock on each project's files (the folder holding the module's `.isoloom/`). `terraform init`
/// writes in the project (the module's `.terraform/` and lock file, the lock file to a temporary
/// name first), while a sibling module's `terraform validate` lists the project's every file
/// (`fileset(local.root, "**")`) and fails on one renamed away: an `init` holds its project's
/// lock alone, a `validate` with the others.
struct Projects(BTreeMap<PathBuf, RwLock<()>>);

impl Projects {
    fn of<'a>(modules: impl Iterator<Item = &'a Path>) -> Self {
        Self(modules.map(|m| (project_of(m).to_path_buf(), RwLock::new(()))).collect())
    }

    /// The lock on `module`'s project.
    fn of_module(&self, module: &Path) -> Option<&RwLock<()>> {
        self.0.get(project_of(module))
    }
}

/// The project `module` is in: the folder holding its `.isoloom/`; the module itself when it
/// isn't in one.
pub(super) fn project_of(module: &Path) -> &Path {
    module
        .ancestors()
        .find(|a| a.file_name().is_some_and(|n| n == ".isoloom"))
        .and_then(Path::parent)
        .unwrap_or(module)
}

/// The modules split in two: each that requires a provider no module before it does (a provider
/// is its source and version constraint), then every other one, whose providers are all cached
/// by then. One target's modules don't all require the same providers (`tls`, `random` and
/// `time` only where a spec needs them), so the first of each target isn't enough: four
/// `terraform init`s fetching the same provider into the cache at once corrupt it.
pub(super) fn phases(modules: &[(PathBuf, Vec<String>)]) -> (Vec<&Path>, Vec<&Path>) {
    let mut seen: Vec<&str> = Vec::new();
    let (mut first, mut rest) = (Vec::new(), Vec::new());
    for (m, providers) in modules {
        let new: Vec<&str> = providers.iter().map(String::as_str).filter(|p| !seen.contains(p)).collect();
        if new.is_empty() {
            rest.push(m.as_path());
        } else {
            seen.extend(new);
            first.push(m.as_path());
        }
    }
    (first, rest)
}

/// The providers `module` requires, each its source and version constraint
/// (`hashicorp/aws ~> 6.67.0`), from its `required_providers` entries: one line each, as the
/// generator writes them.
fn providers_of(module: &Path) -> Res<Vec<String>> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(module)?.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|x| x == "tf") {
            out.extend(std::fs::read_to_string(&path)?.lines().filter_map(provider_entry));
        }
    }
    out.sort();
    out.dedup();
    Ok(out)
}

/// A `required_providers` entry's source and version (`aws = { source = "hashicorp/aws",
/// version = "~> 6.67.0" }` gives `hashicorp/aws ~> 6.67.0`); `None` for any other line.
pub(super) fn provider_entry(line: &str) -> Option<String> {
    let quoted = |key: &str| {
        let (_, after) = line.split_once(key)?;
        let after = after.trim_start().strip_prefix('=')?.trim_start().strip_prefix('"')?;
        after.split_once('"').map(|(value, _)| value.to_owned())
    };
    Some(format!("{} {}", quoted("source")?, quoted("version")?))
}

/// `terraform init`, retried, then `terraform validate` in one module; whether it's valid. What
/// terraform said is printed when it isn't. `init` holds the project's lock alone, `validate`
/// with the project's other readers ([`Projects`]).
fn validate(module: &Path, cache: &Path, projects: &Projects) -> bool {
    let lock = projects.of_module(module);
    let run = |args: &[&str]| {
        Command::new("terraform")
            .arg(format!("-chdir={}", module.display()))
            .args(args)
            .env("TF_PLUGIN_CACHE_DIR", cache)
            // A generated module has no lock file, and without one terraform (1.4 on) fetches a
            // cached provider again to learn its checksums, rewriting the cache while the other
            // validators read it. This lets it link the cached provider instead: only the first
            // phase writes the cache. The lock files it writes are the throwaway tree's.
            .env("TF_PLUGIN_CACHE_MAY_BREAK_DEPENDENCY_LOCK_FILE", "true")
            .output()
    };
    let mut said = String::new();
    for attempt in 1..=INIT_TRIES {
        let init = {
            let _alone = lock.map(|l| l.write().unwrap_or_else(std::sync::PoisonError::into_inner));
            run(&["init", "-backend=false", "-input=false", "-no-color"])
        };
        match init {
            Ok(out) if out.status.success() => {
                said.clear();
                break;
            }
            Ok(out) => said = String::from_utf8_lossy(&out.stderr).into_owned(),
            Err(e) => said = format!("terraform couldn't start: {e} (is terraform installed?)"),
        }
        if attempt < INIT_TRIES {
            std::thread::sleep(std::time::Duration::from_secs(10));
        }
    }
    if !said.is_empty() {
        println!("== {}: init failed\n{said}", module.display());
        return false;
    }
    let validated = {
        let _shared = lock.map(|l| l.read().unwrap_or_else(std::sync::PoisonError::into_inner));
        run(&["validate", "-no-color"])
    };
    match validated {
        Ok(out) if out.status.success() => {
            println!("== {}: valid", module.display());
            true
        }
        Ok(out) => {
            println!(
                "== {}: INVALID\n{}{}",
                module.display(),
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            false
        }
        Err(e) => {
            println!("== {}: terraform couldn't start: {e}", module.display());
            false
        }
    }
}
