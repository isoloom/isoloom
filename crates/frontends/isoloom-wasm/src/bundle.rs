//! The zips the user downloads: the whole project, or one target's files. Both are a project as a
//! person unzips it ([`layout`](crate::layout)): `README.md` and `isoloom.yml` at the top, the
//! project's own files where `isoloom.yml` points, and each target's files in a visible folder
//! of its own (`docker/`, `vagrant/`, `cloud-docker/aws/`...), ready for its tool.

use std::io::{Cursor, Write};

use isoloom_spec::contract::OUTPUT_DIR;
use isoloom_spec::model::Target;
use isoloom_targets::Lab;
use zip::write::SimpleFileOptions;

use crate::layout::{README, visible};
use crate::plan::{compiled, planned};
use crate::readme::readme;
use crate::{Error, File, Result};

/// The zip the user downloads: every target's files, each in its folder.
///
/// # Errors
///
/// [`Error`]: the topology is malformed or doesn't compile, Isoloom finds problems in the
/// spec, no target generates any file for the project ([`Error::NothingGenerated`]), one of the
/// project's own files is in a target's folder ([`Error::FolderTaken`]), or the zip can't be
/// written.
pub(crate) fn bundle_bytes(topology_json: &str) -> Result<Vec<u8>> {
    let project = Project::read(topology_json)?;
    let files = project.all_files()?;
    project.zip(files)
}

/// One target's zip (`docker`, `vagrant`, `cloud-docker/aws`...): its folder, and the folders its
/// files use (the Docker files Kubernetes builds images from, the Compose project a cloud's
/// Docker VM runs), with every one of the project's own files: which ones a target's files use is
/// Isoloom's to know, and a file left out would break the project where one kept that isn't run
/// costs a few lines. A folder that is no target's (`configure`) is that folder alone.
///
/// # Errors
///
/// [`Error`], as [`bundle_bytes`], or [`Error::NoFiles`] when the project generates
/// nothing for `target_dir`.
pub(crate) fn bundle_target_bytes(topology_json: &str, target_dir: &str) -> Result<Vec<u8>> {
    let project = Project::read(topology_json)?;
    let files = project.target_files(target_dir)?;
    project.zip(files)
}

/// A topology compiled, its spec free of problems, ready to download.
struct Project {
    /// The spec's name.
    name: String,
    /// `isoloom.yml`'s text.
    yaml: String,
    /// The project's own files.
    own: Vec<File>,
    /// The project as Isoloom reads it.
    lab: Lab,
    /// Every target's files, at Isoloom's paths.
    generated: Vec<File>,
}

impl Project {
    /// The project of `topology_json`, refused while Isoloom finds problems in its spec.
    fn read(topology_json: &str) -> Result<Project> {
        let (topo, compiled) = compiled(topology_json)?;
        let (yaml, spec, own) = compiled.into_parts();
        let plan = planned(&topo, yaml.clone(), spec.clone());
        if !plan.problems.is_empty() {
            return Err(Error::Problems(plan.problems));
        }
        Ok(Project {
            name: topo.name,
            yaml,
            own: own.into_iter().map(File::from).collect(),
            lab: Lab::new(spec),
            generated: plan.files,
        })
    }

    /// Every target's files.
    fn all_files(&self) -> Result<Vec<File>> {
        if self.generated.is_empty() {
            return Err(Error::NothingGenerated);
        }
        Ok(self.generated.clone())
    }

    /// The files of the target in `target_dir` (`docker`, `cloud-docker/aws`...) and the folders
    /// they use; for a folder that is no target's, that folder's files.
    fn target_files(&self, target_dir: &str) -> Result<Vec<File>> {
        let dir = target_dir.trim_matches('/');
        let (id, variant) = dir.split_once('/').map_or((dir, None), |(id, v)| (id, Some(v)));
        let target = Target::ALL.into_iter().find(|t| t.id() == id);
        let files: Vec<File> = match target {
            Some(t) if self.lab.possible().contains(&t) => isoloom_targets::generate(&self.lab, t)
                .map(|fs| fs.into_iter().map(File::from).collect())
                .unwrap_or_default(),
            Some(_) => Vec::new(),
            None => {
                let prefix = format!("{OUTPUT_DIR}/{dir}/");
                self.generated.iter().filter(|f| f.path.starts_with(&prefix)).cloned().collect()
            }
        };
        let files = match (target, variant) {
            (Some(_), Some(v)) => one_variant(&files, id, v),
            _ => files,
        };
        let own_folder = format!("{OUTPUT_DIR}/{dir}/");
        if !files.iter().any(|f| f.path.starts_with(&own_folder)) {
            return Err(Error::NoFiles(dir.to_owned()));
        }
        Ok(files)
    }

    /// The zip of `generated` (at Isoloom's paths): the README, `isoloom.yml`, the project's own
    /// files, then the generated ones in their visible folders.
    fn zip(&self, generated: Vec<File>) -> Result<Vec<u8>> {
        let outputs = visible(generated);
        if let Some((path, folder)) = self.own.iter().find_map(|f| {
            let top = f.path.split_once('/')?.0;
            outputs
                .iter()
                .any(|o| o.path.starts_with(&format!("{top}/")))
                .then(|| (f.path.clone(), top.to_owned()))
        }) {
            return Err(Error::FolderTaken { path, folder });
        }
        let own_paths: Vec<String> = self.own.iter().map(|f| f.path.clone()).collect();
        let top = [
            File {
                path: README.into(),
                contents: readme(&self.name, &outputs, &own_paths),
            },
            File {
                path: isoloom_spec::SPEC_FILE.into(),
                contents: self.yaml.clone(),
            },
        ];
        zip_of(top.iter().chain(&self.own).chain(&outputs))
    }
}

/// Of a target's `files`, those of its variant `variant` (a cloud: `aws`): its own folder
/// `.isoloom/<id>/<variant>/`, and every file outside its sibling variants' folders (a sibling
/// is a folder beside it holding a file of the same name: another cloud's `main.tf`, where a
/// shared folder such as `checks/` holds none).
fn one_variant(files: &[File], id: &str, variant: &str) -> Vec<File> {
    let base = format!("{OUTPUT_DIR}/{id}/");
    let mine = format!("{base}{variant}/");
    let own_names: Vec<&str> = files.iter().filter_map(|f| f.path.strip_prefix(&mine)).filter(|n| !n.contains('/')).collect();
    let sibling = |folder: &str| -> bool {
        folder != variant
            && files
                .iter()
                .filter_map(|f| f.path.strip_prefix(&format!("{base}{folder}/")))
                .any(|n| own_names.contains(&n))
    };
    let siblings: Vec<String> = files
        .iter()
        .filter_map(|f| f.path.strip_prefix(&base)?.split_once('/').map(|(d, _)| d.to_owned()))
        .filter(|d| sibling(d))
        .collect();
    files
        .iter()
        .filter(|f| !siblings.iter().any(|s| f.path.starts_with(&format!("{base}{s}/"))))
        .cloned()
        .collect()
}

/// A zip of `files`, deflated, in order.
fn zip_of<'a>(files: impl Iterator<Item = &'a File>) -> Result<Vec<u8>> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for f in files {
        zip.start_file(f.path.as_str(), options)?;
        zip.write_all(f.contents.as_bytes())?;
    }
    Ok(zip.finish()?.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str) -> File {
        File {
            path: path.into(),
            contents: String::new(),
        }
    }

    #[test]
    fn one_cloud_keeps_its_folder_and_the_shared_ones_and_not_the_other_clouds() {
        let files = [
            ".isoloom/cloud-docker/aws/main.tf",
            ".isoloom/cloud-docker/gcp/main.tf",
            ".isoloom/cloud-docker/checks/web.sh",
            ".isoloom/docker/compose.yml",
        ]
        .map(file)
        .to_vec();
        let kept: Vec<String> = one_variant(&files, "cloud-docker", "aws").into_iter().map(|f| f.path).collect();
        assert_eq!(
            kept,
            [
                ".isoloom/cloud-docker/aws/main.tf",
                ".isoloom/cloud-docker/checks/web.sh",
                ".isoloom/docker/compose.yml"
            ]
        );
    }
}
