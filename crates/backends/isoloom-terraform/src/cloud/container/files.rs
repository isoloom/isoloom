//! A machine's files and secrets on a managed container service, the part every cloud shares.
//! A service mounts nothing from a host, so each folder that gets a file is a volume of the
//! machine: a container that runs before it, the machine's own image as root run by Isoloom's
//! busybox, copies what the image has in that folder into the volume (a volume hides it), then
//! writes each file with its owner and mode. The values travel in its environment, base64: a
//! file's text, a project file (read where the module runs), a secret's or an input's value. The
//! machine's own volumes are volumes of it too, filled the same way: they live as long as it.

use isoloom_plan::{ValueSource, VolumeKind};
use isoloom_render::container::PROBE_DIR;
use isoloom_spec::shell;

use super::Container;
use crate::hcl_builder::{Expression, Template, call, reference, string};

/// Where the container that places the files sees the folders' volumes.
pub(crate) const FILES_DIR: &str = "/.isoloom-files";

/// A file the machine gets: where, the expression of its content in base64, its owner and mode.
pub(crate) struct Placed {
    /// Its path in the machine.
    pub(crate) path: String,
    /// Its content, base64.
    pub(crate) value: Expression,
    /// Its owner.
    pub(crate) uid: u32,
    /// Its group.
    pub(crate) gid: u32,
    /// Its mode, octal.
    pub(crate) mode: String,
}

/// The files and secrets machine `c` gets, files first.
pub(crate) fn placed(c: &Container) -> Vec<Placed> {
    let files = c.plan.files.iter().map(|f| {
        let value = match (&f.source, &f.content) {
            (Some(source), _) => {
                let path = Template::new().with_expr(reference("local.root")).with_text(format!("/{source}"));
                call("filebase64", [path.into_expression()])
            }
            (None, content) => call("base64encode", [string(content.clone().unwrap_or_default())]),
        };
        Placed {
            path: f.path.clone(),
            value,
            uid: f.uid.unwrap_or(0),
            gid: f.gid.unwrap_or(0),
            mode: f.mode_or_default().to_owned(),
        }
    });
    let secrets = c.plan.secrets.iter().map(|s| {
        let variable = match &s.source {
            ValueSource::Secret(name) => isoloom_spec::contract::secret_variable(name),
            ValueSource::Input(input) => input.clone(),
        };
        Placed {
            path: s.path.clone(),
            value: call("base64encode", [reference(&format!("var.{variable}"))]),
            uid: s.uid.unwrap_or(0),
            gid: s.gid.unwrap_or(0),
            mode: format!("{:04o}", s.mode.unwrap_or(isoloom_plan::secrets::DEFAULT_MODE)),
        }
    });
    files.chain(secrets).collect()
}

/// The folders that are volumes of the machine, in the order they first appear: each folder that
/// gets a file, then each of the machine's own volumes.
pub(crate) fn folders<'a>(c: &Container<'a>, placed: &'a [Placed]) -> Vec<&'a str> {
    let own = c.plan.volumes.iter().filter(|v| v.kind == VolumeKind::Own).map(|v| v.path.as_str());
    let mut out: Vec<&str> = Vec::new();
    for dir in placed.iter().map(|p| folder(&p.path)).chain(own) {
        let dir = if dir.len() > 1 { dir.trim_end_matches('/') } else { dir };
        if !out.contains(&dir) {
            out.push(dir);
        }
    }
    out
}

/// The script that fills the folders' volumes: what the image has there, then each file.
pub(crate) fn files_script(dirs: &[&str], placed: &[Placed]) -> String {
    let b = format!("{PROBE_DIR}/busybox");
    let mut lines = vec!["set -e".to_owned()];
    for (n, dir) in dirs.iter().enumerate() {
        let (from, to) = (shell::quote(dir), format!("{FILES_DIR}/{n}"));
        lines.push(format!(
            "if [ -d {from} ]; then {b} cp -a {from}/. {to}/; {b} chown \"$({b} stat -c %u:%g {from})\" {to}; {b} chmod \"$({b} stat -c %a {from})\" {to}; fi"
        ));
    }
    for (k, p) in placed.iter().enumerate() {
        let n = dirs.iter().position(|d| *d == folder(&p.path)).unwrap_or(0);
        let name = p.path.trim_end_matches('/').rsplit('/').next().unwrap_or_default();
        let to = shell::quote(&format!("{FILES_DIR}/{n}/{name}"));
        lines.push(format!(
            "printf %s \"$ISOLOOM_FILE_{k}\" | {b} base64 -d > {to}; {b} chown {}:{} {to}; {b} chmod {} {to}",
            p.uid, p.gid, p.mode
        ));
    }
    lines.join("\n")
}

/// The folder a file at `path` is in (`/` for one at the root).
pub(crate) fn folder(path: &str) -> &str {
    match path.trim_end_matches('/').rsplit_once('/') {
        Some(("", _)) | None => "/",
        Some((dir, _)) => dir,
    }
}

/// The first file or secret of machine `c` placed directly under `/`, which no volume can hold.
pub(crate) fn at_root<'a>(c: &Container<'a>) -> Option<&'a str> {
    c.plan
        .files
        .iter()
        .map(|f| f.path.as_str())
        .chain(c.plan.secrets.iter().map(|s| s.path.as_str()))
        .find(|p| folder(p) == "/")
}

/// The first volume machine `c` shares with another machine, by name: a cloud's container
/// service shares one only through a network file system, which Isoloom doesn't write.
pub(crate) fn shared_volume<'a>(c: &Container<'a>) -> Option<&'a str> {
    c.plan
        .volumes
        .iter()
        .find(|v| matches!(v.kind, VolumeKind::Shared { .. }))
        .map(|v| v.name.as_str())
}

#[cfg(test)]
mod tests {
    use super::folder;

    #[test]
    fn a_files_folder_is_its_parent() {
        assert_eq!(folder("/run/lab/token"), "/run/lab");
        assert_eq!(folder("/etc/app/"), "/etc");
        assert_eq!(folder("/flag.txt"), "/");
    }
}
