//! The project's files for the machines with `setup` scripts and the checks that are scripts: a task mounts nothing from where
//! the module runs, so the module puts the files that go (`local.project_paths`, what
//! `.isoloomignore` leaves) in a private bucket of the environment, and each such task reads
//! them with its role before its machine starts. A file's mode doesn't travel: the scripts are
//! run with `sh`.

use crate::cloud::container::Container;
use crate::cloud::container::checks::Stand;
use crate::hcl_builder::{Block, Template, boolean, call, reference};
use crate::module::ResourceRef;

/// Whether machine `c`'s task reads the project: it has `setup` scripts, or checks that are
/// project scripts stand on it.
pub(super) fn read_by(c: &Container, stands: &[Stand]) -> bool {
    !c.set_up().is_empty() || stands.iter().any(|s| s.on(c.name) && s.scripts)
}

/// Whether any task reads the project: a machine's, or the checks' own.
pub(super) fn read(containers: &[Container], stands: &[Stand]) -> bool {
    containers.iter().any(|c| !c.set_up().is_empty()) || stands.iter().any(|s| s.scripts)
}

/// The bucket.
pub(super) fn bucket() -> ResourceRef {
    ResourceRef::new("aws_s3_bucket", "project")
}

/// The project's files in it.
pub(super) fn files() -> ResourceRef {
    ResourceRef::new("aws_s3_object", "project")
}

/// The bucket and the files, when a task reads the project.
pub(super) fn blocks(containers: &[Container], stands: &[Stand]) -> Vec<Block> {
    if !read(containers, stands) {
        return Vec::new();
    }
    let source = Template::new()
        .with_expr(reference("local.root"))
        .with_text("/")
        .with_expr(reference("each.value"));
    vec![
        bucket()
            .block()
            .add_attribute(("bucket", reference("local.name")))
            // `destroy` empties it: it holds nothing but this copy.
            .add_attribute(("force_destroy", boolean(true)))
            .build(),
        files()
            .block()
            .add_attribute(("for_each", call("toset", [reference("local.project_paths")])))
            .add_attribute(("bucket", bucket().attr("id")))
            .add_attribute(("key", reference("each.value")))
            .add_attribute(("source", source.clone().into_expression()))
            .add_attribute(("source_hash", call("filemd5", [source.into_expression()])))
            .build(),
    ]
}
