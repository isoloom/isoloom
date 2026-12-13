//! The download's layout: what a person unzipping it sees. Isoloom writes a target's files under
//! its hidden `.isoloom/<target>/` folder; a download has them in a visible folder of the
//! project instead (`docker/`, `vagrant/`, `cloud-docker/aws/`...), beside `isoloom.yml` and a
//! README saying what each folder is and how to start it. Isoloom's own bookkeeping (the resolved
//! snapshot, the outputs' `.gitignore`) stays out: a download is a project to run, not one
//! Isoloom checks.
//!
//! Moving the files one folder up changes three things in them, each by one rule, so a path one
//! file names is still where the file it names is:
//!
//! - **Paths into the outputs.** Every `.isoloom/` goes, in the paths and in what the files hold
//!   (as [`isoloom_spec::instance::relocate`] moves an instance's outputs): `.isoloom/docker/x`
//!   is `docker/x` wherever it is named, on this computer or in a machine the outputs go to.
//! - **The project's folder, as a file names it.** A file names the project relative to itself
//!   (`../..` from `.isoloom/docker/`, Compose's build contexts and mounts, Vagrant's and
//!   Terraform's roots): one folder shallower, the climb that reaches the project loses one `..`.
//!   A shorter climb stays inside the outputs (`../configure` from `docker/`), which moved
//!   together, and keeps its length.
//! - **What a copy of the project leaves out.** The copies a machine gets leave Isoloom's outputs
//!   out by their name (`/.isoloom*`, in `tar`'s exclusions and in the copy rules); each visible
//!   folder is left out beside it, so a machine gets the project as Isoloom would send it.

use isoloom_spec::contract::OUTPUT_DIR;

use crate::File;

/// Isoloom's bookkeeping under its outputs, left out of a download: the resolved snapshot and the
/// `.gitignore` of the outputs' folder.
const BOOKKEEPING: [&str; 2] = ["resolved.json", ".gitignore"];

/// How a copy of the project names Isoloom's outputs, at its top
/// ([`isoloom_spec::ignore::OUTPUTS`]).
const OUTPUTS_RULE: &str = isoloom_spec::ignore::OUTPUTS;

/// The README's name, at the top of the download.
pub(crate) const README: &str = "README.md";

/// `files` (Isoloom's outputs, at their paths under `.isoloom/`) as a download has them: in
/// visible folders, Isoloom's bookkeeping left out.
pub(crate) fn visible(files: Vec<File>) -> Vec<File> {
    let prefix = format!("{OUTPUT_DIR}/");
    let kept: Vec<File> = files
        .into_iter()
        .filter(|f| f.path.strip_prefix(&prefix).is_none_or(|rest| !BOOKKEEPING.contains(&rest)))
        .collect();
    let folders = top_folders(kept.iter().map(|f| f.path.as_str()));
    kept.into_iter()
        .map(|f| {
            let depth = f.path.matches('/').count();
            let moved = f.contents.replace(&prefix, "");
            File {
                path: f.path.replace(&prefix, ""),
                contents: excluding(&shallower(&moved, depth), &folders),
            }
        })
        .collect()
}

/// The outputs' top folders once visible (`docker`, `configure`...), each once, in order.
fn top_folders<'a>(paths: impl Iterator<Item = &'a str>) -> Vec<String> {
    let prefix = format!("{OUTPUT_DIR}/");
    let mut folders: Vec<String> = Vec::new();
    for path in paths {
        if let Some((top, _)) = path.strip_prefix(&prefix).and_then(|rest| rest.split_once('/'))
            && !folders.iter().any(|f| f == top)
        {
            folders.push(top.to_owned());
        }
    }
    folders
}

/// Whether `c` can be part of a file or folder name: a climb (`..`) next to one is part of a
/// longer name (`a..b`, `...`), not a climb.
fn in_name(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')
}

/// `text`, from a file `depth` folders under the project as Isoloom writes it, as the file one
/// folder shallower: each climb (`..`, `../..`...) of `depth` steps or more, which reaches the
/// project or past it, loses one step. A shorter one stays inside the outputs and keeps its
/// length. A climb is `..` steps joined by `/`, standing alone: not inside a longer name, and
/// not after a folder's name (`a/../..` climbs from `a`).
fn shallower(text: &str, depth: usize) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("..") {
        let (before, from) = rest.split_at(at);
        out.push_str(before);
        let steps = climb_steps(from);
        let starts = match out.strip_suffix('/') {
            Some(folder) => !folder.chars().next_back().is_some_and(in_name),
            None => !out.chars().next_back().is_some_and(in_name),
        };
        // A climb is ASCII: `steps` of `..` and the `/` between them.
        let (climb, after) = from.split_at_checked(if steps == 0 { 2 } else { steps * 3 - 1 }).unwrap_or((from, ""));
        let ends = !after.chars().next().is_some_and(in_name);
        if steps > 0 && starts && ends && steps >= depth {
            out.push_str(&if steps == 1 { ".".to_owned() } else { vec![".."; steps - 1].join("/") });
        } else {
            out.push_str(climb);
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

/// How many `..` steps `text` starts with, joined by `/` (`../..` is 2; `...` is none).
fn climb_steps(text: &str) -> usize {
    let mut steps = 0;
    let mut rest = text;
    while let Some(after) = rest.strip_prefix("..") {
        if after.starts_with('.') {
            break;
        }
        steps += 1;
        match after.strip_prefix('/') {
            Some(next) if next.starts_with("..") && !next.starts_with("...") => rest = next,
            _ => break,
        }
    }
    steps
}

/// `text` with each of `folders` left out of a copy of the project wherever Isoloom's outputs are
/// ([`OUTPUTS_RULE`], `/.isoloom*`): beside a `tar --exclude=` of it, the same exclusion for each
/// folder; beside a line of the copy rules, a line `/<folder>/` for each (the rules a machine
/// reads after them, which bring back what it needs, still do).
fn excluding(text: &str, folders: &[String]) -> String {
    if folders.is_empty() || !text.contains(OUTPUTS_RULE) {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(OUTPUTS_RULE) {
        let (before, from) = rest.split_at(at);
        let after = from.strip_prefix(OUTPUTS_RULE).unwrap_or(from);
        out.push_str(before);
        out.push_str(OUTPUTS_RULE);
        rest = after;
        if let Some((extra, kept)) = tar_exclusions(before, after, folders).or_else(|| rule_lines(before, after, folders))
            && let Some((quote, next)) = after.split_at_checked(kept)
        {
            out.push_str(&extra);
            out.push_str(quote);
            rest = next;
        }
    }
    out.push_str(rest);
    out
}

/// After `--exclude=<quote><top>/.isoloom*<quote>` (`before` ending in `--exclude=<quote><top>`,
/// `after` starting with the closing quote): the closing quote, then the same exclusion of each
/// folder. What is inserted, and how much of `after` (the quote) goes before it.
fn tar_exclusions(before: &str, after: &str, folders: &[String]) -> Option<(String, usize)> {
    let line = before.rsplit_once('\n').map_or(before, |(_, line)| line);
    let opening = line.rsplit_once("--exclude=")?.1;
    let quote: String = opening.chars().take_while(|c| matches!(c, '\\' | '"' | '\'')).collect();
    let top = opening.strip_prefix(quote.as_str())?;
    if top.contains(char::is_whitespace) || !after.starts_with(&quote) {
        return None;
    }
    // Each folder's exclusion closes the one before; the original's closing quote closes the last.
    let extra: String = folders
        .iter()
        .map(|f| format!("{quote} --exclude={quote}{top}/{f}"))
        .collect::<Vec<_>>()
        .concat();
    Some((extra, quote.len()))
}

/// After a line `/.isoloom*` of the copy rules (one line of a string: between newlines, written
/// `\n` in a Terraform string or as they are in a Ruby one): a line `/<folder>/` for each folder.
fn rule_lines(before: &str, after: &str, folders: &[String]) -> Option<(String, usize)> {
    let newline = if after.starts_with("\\n") {
        "\\n"
    } else if after.starts_with('\n') {
        "\n"
    } else {
        return None;
    };
    let own_line = before.ends_with(newline) || before.ends_with('"');
    own_line.then(|| (folders.iter().map(|f| format!("{newline}/{f}/")).collect::<Vec<_>>().concat(), 0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file;

    #[test]
    fn a_climb_to_the_project_loses_a_step_and_one_inside_the_outputs_does_not() {
        assert_eq!(shallower("context: ../..\n", 2), "context: ..\n");
        assert_eq!(shallower("- ../../configs/r1.cfg:/iol/own.txt", 2), "- ../configs/r1.cfg:/iol/own.txt");
        assert_eq!(
            shallower(r#"root = abspath("${path.module}/../../..")"#, 3),
            r#"root = abspath("${path.module}/../..")"#
        );
        assert_eq!(shallower(r#"File.expand_path("../..", __dir__)"#, 2), r#"File.expand_path("..", __dir__)"#);
        assert_eq!(shallower("(playbook_dir + '/../..') | realpath", 2), "(playbook_dir + '/..') | realpath");
        assert_eq!(shallower("- ../configure/web:/c", 2), "- ../configure/web:/c", "inside the outputs");
        assert_eq!(shallower("../../../up", 2), "../../up", "past the project");
    }

    #[test]
    fn what_only_looks_like_a_climb_is_left_alone() {
        for text in ["a/../..", "x...y", "...", "\"$$d\"/..?*", "1..2", "../..b", "range(0..10)"] {
            assert_eq!(shallower(text, 2), text);
        }
    }

    #[test]
    fn tar_leaves_out_each_folder_beside_the_outputs() {
        let folders = ["docker".to_owned(), "cloud-docker".to_owned()];
        let tar = r#"tar -czf \"x.tgz\" --exclude=\"${basename(local.root)}/.isoloom*\" --exclude=\".git\""#;
        assert_eq!(
            excluding(tar, &folders),
            r#"tar -czf \"x.tgz\" --exclude=\"${basename(local.root)}/.isoloom*\" --exclude=\"${basename(local.root)}/docker\" --exclude=\"${basename(local.root)}/cloud-docker\" --exclude=\".git\""#
        );
    }

    #[test]
    fn the_copy_rules_leave_out_each_folder_beside_the_outputs() {
        let folders = ["docker".to_owned(), "configure".to_owned()];
        assert_eq!(
            excluding(r#""${x}\n/.isoloom*\n.git/\n""#, &folders),
            r#""${x}\n/.isoloom*\n/docker/\n/configure/\n.git/\n""#
        );
        assert_eq!(
            excluding("COPY_RULES = \"/.isoloom*\n!/configure\n\"", &folders),
            "COPY_RULES = \"/.isoloom*\n/docker/\n/configure/\n!/configure\n\""
        );
        let prose = "# the outputs (`/.isoloom*`) stay out\n";
        assert_eq!(excluding(prose, &folders), prose, "prose about the rule isn't a rule");
    }

    #[test]
    fn the_outputs_are_visible_and_the_bookkeeping_left_out() {
        let files = vec![
            file(
                ".isoloom/docker/compose.yml",
                "# docker compose -f .isoloom/docker/compose.yml up\ncontext: ../..\n",
            ),
            file(".isoloom/resolved.json", "{}"),
            file(".isoloom/.gitignore", "*"),
            file(
                ".isoloom/cloud-docker/aws/main.tf",
                "tar -C root .isoloom/docker\nroot = \"${path.module}/../../..\"\n",
            ),
        ];
        let moved = visible(files);
        assert_eq!(
            moved,
            [
                file("docker/compose.yml", "# docker compose -f docker/compose.yml up\ncontext: ..\n"),
                file("cloud-docker/aws/main.tf", "tar -C root docker\nroot = \"${path.module}/../..\"\n"),
            ]
        );
    }

    /// `path` (`/`-separated, relative to the project) with its `.` and `..` worked out; `None`
    /// when it climbs out of the project.
    fn normal(path: &str) -> Option<String> {
        let mut parts: Vec<&str> = Vec::new();
        for part in path.split('/') {
            match part {
                "" | "." => {}
                ".." => {
                    parts.pop()?;
                }
                p => parts.push(p),
            }
        }
        Some(parts.join("/"))
    }

    /// The folder of a file's path (`""` at the top).
    fn folder(path: &str) -> &str {
        path.rsplit_once('/').map_or("", |(d, _)| d)
    }

    /// Every example of the repository with the files Isoloom generates for it.
    fn examples() -> Vec<(String, Vec<File>)> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../examples");
        let mut out = Vec::new();
        for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
            let Ok(text) = std::fs::read_to_string(entry.path().join("isoloom.yml")) else {
                continue;
            };
            let Ok(lab) = isoloom_targets::Lab::parse(&text) else { continue };
            let files = isoloom_targets::generate_all(&lab).0.into_iter().map(File::from).collect();
            out.push((entry.file_name().to_string_lossy().into_owned(), files));
        }
        out
    }

    /// The paths a Compose file names relative to its folder: build contexts with their
    /// Dockerfiles, and the sources of its mounts.
    fn compose_paths(text: &str) -> Vec<String> {
        let doc: serde_yaml_ng::Value = serde_yaml_ng::from_str(text).unwrap_or_default();
        let mut paths = Vec::new();
        for service in doc["services"].as_mapping().into_iter().flatten().map(|(_, s)| s) {
            if let Some(context) = service["build"]["context"].as_str() {
                paths.push(context.to_owned());
                if let Some(dockerfile) = service["build"]["dockerfile"].as_str() {
                    paths.push(format!("{context}/{dockerfile}"));
                }
            }
            for volume in service["volumes"].as_sequence().into_iter().flatten() {
                let source = volume.as_str().and_then(|v| v.split(':').next()).or_else(|| volume["source"].as_str());
                if let Some(source) = source.filter(|s| s.starts_with('.')) {
                    paths.push(source.to_owned());
                }
            }
        }
        paths
    }

    /// The climbs (`..`...) written right after each `marker` in `text`, up to `end`.
    fn climbs_after(text: &str, marker: &str, end: char) -> Vec<String> {
        text.split(marker)
            .skip(1)
            .filter_map(|after| after.split(end).next())
            .filter(|path| path.starts_with(".."))
            .map(str::to_owned)
            .collect()
    }

    /// Checks one visible file: nothing hidden, nothing under `.isoloom/` named, each climb
    /// Terraform or Vagrant writes the download's top (the project's folder) or one of `all`,
    /// the download's files (a module reads a file the outputs share, `../checks/web.sh`), and
    /// each of `tops` left out of a cloud's copy. How many roots and exclusions it checked.
    fn check_visible(name: &str, f: &File, all: &[File], tops: &[String]) -> (usize, usize) {
        assert!(!f.path.split('/').any(|p| p.starts_with('.')), "{name}: {}", f.path);
        assert!(!f.contents.contains(".isoloom/"), "{name}: {}", f.path);
        let dir = folder(&f.path);
        let mut climbs = climbs_after(&f.contents, "${path.module}/", '"');
        climbs.extend(climbs_after(&f.contents, "File.expand_path(\"", '"'));
        let mut roots = 0;
        for climb in &climbs {
            let named = normal(&format!("{dir}/{climb}"));
            if all.iter().any(|o| Some(&o.path) == named.as_ref()) {
                continue;
            }
            assert_eq!(named.as_deref(), Some(""), "{name}: {} {climb}", f.path);
            roots += 1;
        }
        let mut exclusions = 0;
        if f.contents.contains("--exclude=\\\"${basename(local.root)}/.isoloom*\\\"") {
            for top in tops {
                let left_out = format!("--exclude=\\\"${{basename(local.root)}}/{top}\\\"");
                assert!(f.contents.contains(&left_out), "{name}: {} leaves {top} in", f.path);
                exclusions += 1;
            }
        }
        (roots, exclusions)
    }

    /// Checks that each path the Compose file `native` (at Isoloom's path) names is the same file
    /// in its visible form among `after`. How many it checked.
    fn check_compose(name: &str, native: &File, after: &[File]) -> usize {
        let path = native.path.replace(".isoloom/", "");
        let moved = after.iter().find(|f| f.path == path).map(|f| f.contents.as_str());
        let (was, now) = (compose_paths(&native.contents), compose_paths(moved.unwrap_or_default()));
        assert_eq!(was.len(), now.len(), "{name}");
        for (w, n) in was.iter().zip(&now) {
            let w = normal(&format!("{}/{w}", folder(&native.path))).map(|p| p.replace(".isoloom/", ""));
            let n = normal(&format!("{}/{n}", folder(&path)));
            assert_eq!(w, n, "{name}: {}", native.path);
        }
        was.len()
    }

    /// Over every example: each path a Compose file names is the same file, moved, once the
    /// outputs are visible; Terraform's and Vagrant's project folder is the download's top; each
    /// visible folder is left out of a cloud's copy of the project; nothing is hidden.
    #[test]
    fn every_examples_files_name_the_same_files_once_visible() {
        let examples = examples();
        assert!(examples.len() > 20, "the repository's examples: {}", examples.len());
        // What was checked, so a change that left nothing to check fails too.
        let (mut roots, mut exclusions, mut compose) = (0, 0, 0);
        for (name, files) in examples {
            let before: Vec<File> = files.iter().filter(|f| f.path.ends_with("compose.yml")).cloned().collect();
            let after = visible(files);
            let tops = top_folders_of(&after);
            for f in &after {
                let (r, e) = check_visible(&name, f, &after, &tops);
                roots += r;
                exclusions += e;
            }
            compose += before.iter().map(|native| check_compose(&name, native, &after)).sum::<usize>();
        }
        assert!(
            roots > 100 && exclusions > 100 && compose > 20,
            "{roots} roots, {exclusions} exclusions, {compose} Compose paths"
        );
    }

    /// The top folders of `files`, each once.
    fn top_folders_of(files: &[File]) -> Vec<String> {
        let mut tops: Vec<String> = Vec::new();
        for f in files {
            if let Some((top, _)) = f.path.split_once('/')
                && !tops.iter().any(|t| t == top)
            {
                tops.push(top.to_owned());
            }
        }
        tops
    }
}
