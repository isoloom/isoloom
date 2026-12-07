//! Where the checks stand on Container Apps, and how they are run.
//!
//! - A position's runner runs in a container of its own, `isoloom-check`, which starts with the
//!   environment and stays idle: beside the machine the checks stand on (an app's containers
//!   share its network, so they see what it sees), or, for checks from the network itself, in an
//!   app of its own. It is there before a network without internet is sealed, which an app
//!   started later, with an image to pull, wouldn't be.
//! - A position's `exec` checks run inside the machine itself, from a runner Isoloom's busybox
//!   volume carries.
//! - Both are run through `az containerapp exec` (the `checks` output gives each command). It
//!   runs one program with no arguments, so each runner is written as a program of its own: the
//!   check container's with its `#!/bin/sh`, the machine's with Isoloom's busybox as its
//!   interpreter.

use isoloom_plan::checks::Position;
use isoloom_render::container::{CHECK_IMAGE, PROBE_DIR};

use super::{app, limits};
use crate::cloud::container::Container;
use crate::cloud::container::checks::Stand;
use crate::hcl_builder::{Block, Expression, Template, call, list, object, reference, string};
use crate::module::output;

/// The container a position's runner runs in.
pub(super) const CHECK_CONTAINER: &str = "isoloom-check";
/// The app of the checks that stand on the network itself.
pub(super) const OWN: &str = "isoloom-check";
/// The runner, a program in the check container.
const RUNNER: &str = "/tmp/isoloom-run";
/// The runner of a machine's `exec` checks, a program in Isoloom's busybox volume.
pub(super) const EXEC_FILE: &str = "isoloom-exec";

/// A runner (a path from the project folder) read where the module runs, base64.
pub(super) fn read(runner: &str) -> Expression {
    let file = runner.rsplit('/').next().unwrap_or_default();
    let path = Template::new().with_expr(reference("path.module")).with_text(format!("/../checks/{file}"));
    call("filebase64", [path.into_expression()])
}

/// The stand on machine `name`, if checks stand there.
pub(super) fn on<'a>(stands: &'a [Stand], name: &str) -> Option<&'a Stand> {
    stands.iter().find(|s| s.on(name))
}

/// The stand on the network itself, with a runner.
pub(super) fn own(stands: &[Stand]) -> Option<&Stand> {
    stands.iter().find(|s| s.position == Position::Networks && s.runner.is_some())
}

/// The check container of `stand`'s runner: the check image kept idle, its runner written as a
/// program at its start.
pub(super) fn container(stand: &Stand) -> Option<Block> {
    let runner = stand.runner.as_deref()?;
    let start = format!("printf %s \"$ISOLOOM_RUNNER\" | base64 -d > {RUNNER} && chmod 755 {RUNNER} && exec sleep infinity");
    Some(
        app::container_block("container", CHECK_CONTAINER, CHECK_IMAGE, limits::Size::LEAST)
            .add_attribute(("command", list([string("/bin/sh"), string("-c")])))
            .add_attribute(("args", list([string(start)])))
            .add_block(app::env("ISOLOOM_RUNNER", read(runner)))
            .build(),
    )
}

/// The app of the checks that stand on the network itself, when they have a runner: the check
/// container alone, reaching the machines as one of them does.
pub(super) fn own_app(stands: &[Stand]) -> Option<Block> {
    let check = container(own(stands)?)?;
    let template = Block::builder("template")
        .add_attribute(("min_replicas", crate::hcl_builder::number(1)))
        .add_attribute(("max_replicas", crate::hcl_builder::number(1)))
        .add_block(check)
        .build();
    Some(app::app_block(OWN).add_block(template).build())
}

/// The command that runs `program` in `container` of app `name`.
fn command(name: &str, container: &str, program: &str) -> Expression {
    Template::text("az containerapp exec --resource-group ")
        .with_expr(reference("azurerm_resource_group.env.name"))
        .with_text(format!(" --name {name} --container {container} --command {program}"))
        .into_expression()
}

/// The `checks` output: each runner with the app and container it runs in and the command that
/// runs it (the Azure command line). `None` without checks.
pub(super) fn output_block(containers: &[Container], stands: &[Stand]) -> Option<Block> {
    let mut entries = Vec::new();
    for stand in stands {
        let machine = containers.iter().find(|c| stand.on(c.name)).map(|c| c.name);
        let name = machine.unwrap_or(OWN);
        let entry = |container: &str, script: &str, program: &str| {
            object([
                ("position", string(stand.position.id())),
                ("service", string(name)),
                ("container", string(container)),
                ("script", string(script)),
                ("command", command(name, container, program)),
            ])
        };
        if let Some(runner) = &stand.runner {
            entries.push(entry(CHECK_CONTAINER, runner, RUNNER));
        }
        if let (Some(exec), Some(machine)) = (&stand.exec, machine) {
            entries.push(entry(machine, exec, &format!("{PROBE_DIR}/{EXEC_FILE}")));
        }
    }
    (!entries.is_empty()).then(|| output("checks", list(entries)))
}
