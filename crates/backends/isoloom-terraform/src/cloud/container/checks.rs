//! The checks of the `cloud-container` target, the part every cloud shares: a runner script per
//! position under `.isoloom/cloud-container/checks/` (`<position>.sh`; a position's `exec`
//! checks in a runner of their own, `isoloom-exec-<position>.sh`, which runs inside that
//! machine), the machines reached by their bare names, which resolve on every cloud's service.
//! Each cloud's module says where a runner stands and how to run it.

use isoloom_plan::Environment;
use isoloom_plan::checks::{Host, Position, Probe, Resolved};
use isoloom_render::GeneratedFile;
use isoloom_render::checks::{Render, script, script_command};
use isoloom_render::container::exec_runner;
use isoloom_spec::contract::OUTPUT_DIR;
use isoloom_spec::model::Target;

use crate::hcl_builder::{Expression, Template, call, reference};

/// One position's runners.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Stand {
    /// Where the checks run from.
    pub(crate) position: Position,
    /// The runner of its checks from outside a machine (HTTP, TCP, scripts), as a path from the
    /// project folder; `None` when it has none.
    pub(crate) runner: Option<String>,
    /// The runner of its `exec` checks, which runs inside the machine.
    pub(crate) exec: Option<String>,
    /// Whether its runner runs project scripts.
    pub(crate) scripts: bool,
}

impl Stand {
    /// Whether it stands on machine `name`.
    pub(crate) fn on(&self, name: &str) -> bool {
        matches!(&self.position, Position::Machine(m) if m == name)
    }
}

/// A runner (a path from the project folder) read where the module runs, base64.
pub(crate) fn read(runner: &str) -> Expression {
    let file = runner.rsplit('/').next().unwrap_or_default();
    let path = Template::new().with_expr(reference("path.module")).with_text(format!("/../checks/{file}"));
    call("filebase64", [path.into_expression()])
}

/// The stand on machine `name`, if checks stand there.
pub(crate) fn on<'a>(stands: &'a [Stand], name: &str) -> Option<&'a Stand> {
    stands.iter().find(|s| s.on(name))
}

/// The stand on the networks themselves, with a runner.
pub(crate) fn own(stands: &[Stand]) -> Option<&Stand> {
    stands.iter().find(|s| s.position == Position::Networks && s.runner.is_some())
}

/// A runner's path from the project folder.
fn path(file: &str) -> String {
    format!("{OUTPUT_DIR}/{}/checks/{file}", Target::CloudContainer.id())
}

/// A position's checks: those run inside its machine, then the others.
fn split(group: Vec<&Resolved>) -> (Vec<&Resolved>, Vec<&Resolved>) {
    group.into_iter().partition(|c| matches!(c.probe, Probe::Exec { .. }))
}

/// Each position with checks, in the order the plan lists them.
pub(crate) fn stands(env: &Environment) -> Vec<Stand> {
    env.checks_by_position()
        .into_iter()
        .map(|(position, group)| {
            let (execs, others) = split(group);
            Stand {
                runner: (!others.is_empty()).then(|| path(&format!("{}.sh", position.id()))),
                exec: (!execs.is_empty()).then(|| path(&exec_runner(position.id()))),
                scripts: others.iter().any(|c| matches!(c.probe, Probe::Script { .. })),
                position,
            }
        })
        .collect()
}

/// The runner scripts. A managed service picks each machine's address, so a check reaches a
/// machine by its name: the bare name, the one every cloud's service resolves (AWS through its
/// VPC's search domain, Azure's Container Apps by the app's name); a script check runs from the
/// project copy at `/opt/isoloom`.
pub(crate) fn runners(env: &Environment) -> Vec<GeneratedFile> {
    let host = |h: &Host, _: &Position| match h {
        Host::Literal(l) => l.clone(),
        Host::Machine { name, .. } => name.clone(),
    };
    let render = Render {
        host: &host,
        script: Some(&script_command),
        playbook: None,
    };
    let mut out = Vec::new();
    for (position, group) in env.checks_by_position() {
        let (execs, others) = split(group);
        if !execs.is_empty() {
            out.push(GeneratedFile {
                path: path(&exec_runner(position.id())),
                contents: script(&position, &execs, &render),
            });
        }
        if !others.is_empty() {
            out.push(GeneratedFile {
                path: path(&format!("{}.sh", position.id())),
                contents: script(&position, &others, &render),
            });
        }
    }
    out
}
