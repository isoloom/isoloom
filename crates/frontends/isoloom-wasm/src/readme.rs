//! The download's README: what each folder of the download is, and how to start and stop each
//! target, in the words of its own files (the `Start:` and `Stop:` lines Isoloom writes at the top
//! of a target's main file), so the commands are the ones the files were written for.

use isoloom_spec::model::Target;

use crate::File;

/// The labels of a target's header lines the README repeats: what it needs, then how to start and
/// stop it.
const LABELS: [&str; 4] = ["Needs:", "Auth:", "Start:", "Stop:"];

/// What a top folder of the download that isn't a target holds.
fn support(folder: &str) -> Option<&'static str> {
    match folder {
        "configure" => Some("the machines' setup scripts, which the targets' files run"),
        "catalogue" => Some("the packaged services' files, which the targets' files copy"),
        _ => None,
    }
}

/// What a target's folder is: how it runs the environment.
fn what(target: Target) -> &'static str {
    match target {
        Target::Docker => "Docker Compose: every machine a container on this computer",
        Target::Hosted => "a hosting service running the Docker Compose form",
        Target::CloudDocker => "Docker on one cloud VM (Terraform), a folder per cloud",
        Target::CloudContainer => "the containers on a cloud's managed container service (Terraform), a folder per cloud",
        Target::Kubernetes => "Kubernetes: the containers on a cluster (kubectl, or the Helm chart in `chart/`)",
        Target::Vagrant => "Vagrant: one VM per machine on this computer",
        Target::VagrantDocker => "Docker on one VM Vagrant builds: on this computer, or on an ESXi host",
        Target::Proxmox => "one VM per machine on a Proxmox server (Terraform)",
        Target::Esxi => "one VM per machine on an ESXi host (Terraform)",
        Target::XcpNg => "one VM per machine on an XCP-ng host (Terraform)",
        Target::CloudVm => "one cloud VM per machine (Terraform), a folder per cloud",
        Target::External => "machines that already exist, set up over SSH (Ansible)",
    }
}

/// The README of a download named `name`: its `outputs` (visible, as [`crate::layout::visible`]
/// leaves them) and the project's own files (`own`, their paths).
pub(crate) fn readme(name: &str, outputs: &[File], own: &[String]) -> String {
    let mut parts = vec![format!(
        "# {name}\n\n\
         `isoloom.yml` describes this environment. Each folder below is one way to run it, written by\n\
         [Isoloom](https://github.com/isoloom/isoloom) for that tool: run its commands from this folder,\n\
         the one holding `isoloom.yml`. Change `isoloom.yml` rather than the generated files: with the\n\
         Isoloom command line, `isoloom run <target>` generates them again and starts that target.\n\n\
         ## Folders\n"
    )];
    for folder in top_folders(outputs) {
        let said = Target::ALL
            .into_iter()
            .find(|t| t.id() == folder)
            .map(what)
            .or_else(|| support(&folder))
            .unwrap_or("files the targets share");
        parts.push(format!("\n### `{folder}/`\n\n{said}.\n"));
        for (dir, lines) in runs(outputs, &folder) {
            if dir != folder {
                parts.push(format!("\n`{dir}/`:\n"));
            }
            parts.push(format!("\n```\n{}\n```\n", lines.join("\n")));
        }
    }
    let own_tops = top_folders_of(own.iter().map(String::as_str));
    if !own_tops.is_empty() {
        let listed: Vec<String> = own_tops.iter().map(|f| format!("`{f}`")).collect();
        parts.push(format!(
            "\n### The project's own files\n\n{}: the files `isoloom.yml` names (provisioning steps to edit, the\n\
             network appliances' configurations), which the targets copy into the machines.\n",
            listed.join(", ")
        ));
    }
    parts.concat()
}

/// The top folders of `outputs`, each once, in order.
fn top_folders(outputs: &[File]) -> Vec<String> {
    top_folders_of(outputs.iter().map(|f| f.path.as_str()))
}

/// The first part of each of `paths` (a folder, or a file at the top), each once, in order.
fn top_folders_of<'a>(paths: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut tops: Vec<String> = Vec::new();
    for path in paths {
        let top = path.split('/').next().unwrap_or(path);
        if !tops.iter().any(|t| t == top) {
            tops.push(top.to_owned());
        }
    }
    tops
}

/// The start and stop lines of each folder in `folder` (itself, or a cloud's under it) whose file
/// says them, with the folder: the header lines of [`LABELS`] and those continuing them, as the
/// file writes them, without the comment's `#`.
fn runs(outputs: &[File], folder: &str) -> Vec<(String, Vec<String>)> {
    let mut found: Vec<(String, Vec<String>)> = Vec::new();
    let inside = format!("{folder}/");
    let mut files: Vec<&File> = outputs.iter().filter(|f| f.path.starts_with(&inside)).collect();
    // The shallowest first: a folder's own file says how to run it, not one of its subfolders'.
    files.sort_by_key(|f| f.path.matches('/').count());
    for f in files {
        let dir = f.path.rsplit_once('/').map_or(folder, |(d, _)| d);
        if found.iter().any(|(d, _)| d == dir || dir.starts_with(&format!("{d}/"))) {
            continue;
        }
        let lines = header_lines(&f.contents);
        if lines.iter().any(|l| l.starts_with("Start:")) {
            found.push((dir.to_owned(), lines));
        }
    }
    found
}

/// The lines of [`LABELS`] at the top of `contents` (its first comment block), with the lines
/// continuing them (a comment line indented past the label), without the `# `.
fn header_lines(contents: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut taking = false;
    for line in contents.lines() {
        let Some(comment) = line.strip_prefix('#') else { break };
        let text = comment.strip_prefix(' ').unwrap_or(comment);
        if LABELS.iter().any(|l| text.starts_with(l)) {
            taking = true;
            lines.push(text.trim_end().to_owned());
        } else if taking && text.starts_with("  ") && !text.trim().is_empty() {
            lines.push(text.trim_end().to_owned());
        } else {
            taking = false;
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file;

    #[test]
    fn a_target_says_what_it_is_and_its_own_start_and_stop_lines() {
        let compose = "# Generated by isoloom.\n# Start:  docker compose -f docker/compose.yml up -d\n# Access: x\n# Stop:   docker compose -f docker/compose.yml down -v\nname: lab\n";
        let aws = "# Start:  terraform -chdir=cloud-docker/aws init \\\n#           -var a=b\n# Stop:   terraform -chdir=cloud-docker/aws destroy\n";
        let outputs = [
            file("docker/compose.yml", compose),
            file("docker/checks/web.sh", "# Start: not a header of the folder's\n"),
            file("cloud-docker/aws/main.tf", aws),
            file("configure/lib/configure.sh", "#!/bin/sh\n"),
        ];
        let text = readme("lab", &outputs, &["provision/web.sh".to_owned()]);
        assert!(text.starts_with("# lab\n"), "{text}");
        assert!(
            text.contains("### `docker/`\n\nDocker Compose: every machine a container on this computer.\n\n```\nStart:  docker compose -f docker/compose.yml up -d\nStop:   docker compose -f docker/compose.yml down -v\n```\n"),
            "{text}"
        );
        assert!(
            text.contains("`cloud-docker/aws/`:\n\n```\nStart:  terraform -chdir=cloud-docker/aws init \\\n          -var a=b\nStop:   terraform -chdir=cloud-docker/aws destroy\n```\n"),
            "{text}"
        );
        assert!(text.contains("### `configure/`\n\nthe machines' setup scripts"), "{text}");
        assert!(text.contains("`provision`: the files `isoloom.yml` names"), "{text}");
        assert!(!text.contains("not a header"), "{text}");
    }
}
