//! The Compose file of a planned [`Environment`]: a service per container machine (with its
//! `init:` jobs and network sidecar), Isoloom's router, VLAN switches, check runners and
//! tools, then the networks and volumes; every resource labelled as the environment's.

mod appliance;
mod configs;
mod hardware;
mod init_jobs;
mod process;
mod secrets;
pub(crate) mod service;

pub(crate) use service::readiness;

use std::fmt;

use indexmap::IndexMap;
use isoloom_plan::Environment;
use isoloom_plan::checks::{Position, Probe};
use isoloom_render::backend::Files;
use isoloom_render::container::exec_runner;
use isoloom_render::{GeneratedFile, header};
use isoloom_spec::contract::{OUTPUT_DIR, PUBLISH_ADDRESS};

use crate::backend::ComposeTarget;
use crate::error::{Error, Result};
use crate::file::{Attachment, ComposeFile, Restart, Service, Volume};
use crate::trunks;

use crate::check_runners::PROFILE as CHECK_PROFILE;
use crate::layout::DIR;
use crate::machine::Machine;
use crate::names::{STAND_IN, check_runner_service, routes_service, tool_service};
use crate::{check_runners, ipv6, labels, networks, outside, router, storage};

/// How to start, check and stop `file` with Compose alone, at its top: the `up` that waits for
/// everything, then its set-up jobs, waited for ([`start`](crate::start)); the access machine, in its
/// profile; the checks, each position's runner run once in the `check` profile (and a machine's
/// `exec` checks piped into it).
fn usage(env: &Environment, file: &ComposeFile) -> String {
    let compose = format!("docker compose -f {OUTPUT_DIR}/{DIR}/compose.yml");
    let mut lines = crate::start::lines(&compose, &file.services);
    let mut inputs: Vec<&str> = Vec::new();
    for i in Machine::containers(env).flat_map(|m| m.plan.inputs.iter()) {
        if !inputs.contains(&i.as_str()) {
            inputs.push(i);
        }
    }
    if !inputs.is_empty() {
        lines.push(format!(
            "Inputs: set {} in Compose's environment (the shell's, else .env) for `up` and `start` ({}).",
            inputs.join(", "),
            if inputs.iter().any(|i| env.input_default(i).is_some()) {
                "unset or empty: the spec's default, else empty"
            } else {
                "unset: empty"
            }
        ));
    }
    let access = isoloom_spec::contract::ACCESS_PROFILE;
    let on_demand = file
        .services
        .iter()
        .filter(|(n, s)| s.profiles.iter().any(|p| p == access) && env.machines.contains_key(*n));
    lines.extend(on_demand.map(|(name, _)| format!("Access: {compose} --profile {access} up -d {name}")));
    let default = env.default_position();
    let mut checks = Vec::new();
    for (pos, group) in env.checks_by_position() {
        if group.iter().any(|c| !matches!(c.probe, Probe::Exec { .. })) {
            let runner = check_runner_service(&pos, &default);
            checks.push(format!("{compose} --profile {CHECK_PROFILE} run --rm {runner}"));
        }
        if let Position::Machine(m) = &pos
            && group.iter().any(|c| matches!(c.probe, Probe::Exec { .. }))
        {
            checks.push(format!("{compose} exec -T {m} sh -s < {OUTPUT_DIR}/{DIR}/checks/{}", exec_runner(m)));
        }
    }
    if !checks.is_empty() {
        lines.push(format!("Checks: {}", checks.join("\n        ")));
        lines.push(
            "        Each prints a PASS or FAIL line per check, and fails when one does (`run -e ISOLOOM_DERIVED=0` leaves the derived checks out).".to_owned(),
        );
        if file.services.contains_key(STAND_IN) {
            let routes = routes_service(STAND_IN);
            let sidecar = if file.services.contains_key(&routes) {
                format!(" {routes}")
            } else {
                String::new()
            };
            lines.push(format!(
                "        Then {compose} --profile {CHECK_PROFILE} rm -sf {STAND_IN}{sidecar}: the access machine's stand-in, which a run starts."
            ));
        }
    }
    lines.push(format!("Stop:   {compose} --profile {CHECK_PROFILE} down -v"));
    let text = lines.join("\n");
    text.lines().flat_map(|l| ["# ", l, "\n"]).collect()
}

/// The Compose file of `env` and the files it mounts (check runners, appliance configurations),
/// refused as `target` when `env` needs what Compose can't do.
///
/// # Errors
///
/// [`Error::Refused`] when `env` needs what Compose can't do, [`Error::Unwritable`] when the
/// file can't be written as YAML.
pub(crate) fn render(target: ComposeTarget, env: &Environment) -> Result<Files> {
    let Rendered { file, files: mounted } = compose_file(target, env)?;
    let yaml = to_yaml(target, &file)?;
    let mut files = vec![GeneratedFile {
        path: format!("{OUTPUT_DIR}/{DIR}/compose.yml"),
        contents: format!(
            "{}{}{}{}{}{}\n{yaml}",
            header("#"),
            usage(env, &file),
            secrets::usage(env, &file),
            secrets::defaults_usage(env),
            configs::usage(env),
            Moved(env)
        ),
    }];
    files.extend(mounted);
    Ok(files)
}

/// A Compose file before it is written, and the files it mounts.
#[derive(Debug, Clone)]
pub(crate) struct Rendered {
    /// The Compose file.
    pub(crate) file: ComposeFile,
    /// The files next to it: check runners, appliance configurations, Dockerfiles.
    pub(crate) files: Files,
}

/// The typed Compose file of `env` and the files it mounts, for a target that adapts it before
/// writing it (a Docker host's own run). Refused as `target` when `env` needs what Compose can't
/// do.
pub(crate) fn compose_file(target: ComposeTarget, env: &Environment) -> Result<Rendered> {
    if let Some(refusal) = isoloom_plan::refusal(&env.requirements, &crate::backend::capabilities(target)) {
        return Err(Error::Refused {
            target: target.target(),
            refusal,
        });
    }
    let mut out = Out::default();
    let ts = trunks::containers(env.spec());
    router::services(env, &ts, &mut out.services);
    for m in Machine::containers(env) {
        service::machine(env, m, &ts, &mut out);
    }
    // The access machine renders as an on-demand service even when it is
    // `Supplied` (no `docker:`/`vm:` form of its own): the runner hot-adds it. Container-shape
    // access machines are already covered by `containers()` above.
    for m in Machine::supplied_access(env) {
        service::machine(env, m, &ts, &mut out);
    }
    storage::folders(env, &mut out.services);
    let runners = check_runners::services(env, &mut out.services);
    tools(env, &mut out.services);
    let mut file = ComposeFile {
        name: env.name.clone(),
        networks: networks::declared(env, &ts),
        volumes: volumes(env),
        secrets: secrets::of_file(env),
        configs: configs::declared(env).into_iter().chain(secrets::configs(env)).collect(),
        ..ComposeFile::default()
    };
    crate::start::mark_jobs(&mut out.services);
    file.services = out.services;
    labels::mark(env, &mut file);
    // Existing networks aren't the environment's: unlabelled, so nothing collects them.
    file.networks.extend(outside::networks(env));
    let mut files = runners;
    files.extend(out.files);
    files.extend(isoloom_render::configure::dockerfile::files(env));
    Ok(Rendered { file, files })
}

/// `file` as YAML, a failure reported as `target`'s.
pub(crate) fn to_yaml(target: ComposeTarget, file: &ComposeFile) -> Result<String> {
    serde_yaml_ng::to_string(file).map_err(|source| Error::Unwritable {
        target: target.target(),
        source,
    })
}

/// What rendering the machines collects besides their services.
#[derive(Default)]
struct Out {
    services: IndexMap<String, Service>,
    /// Appliance configurations and Dockerfiles, next to the Compose file.
    files: Vec<GeneratedFile>,
}

/// The comment saying which networks moved to their Docker block, a line each.
struct Moved<'a>(&'a Environment);

impl fmt::Display for Moved<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (name, n) in self.0.networks.iter().filter(|(_, n)| n.declared_cidr != n.cidr) {
            writeln!(
                f,
                "# On Docker, network `{name}` uses {} instead of {} (same last octets).",
                n.cidr, n.declared_cidr
            )?;
        }
        Ok(())
    }
}

/// Tools: observers on every network at the reserved addresses, outside the environment's
/// contract (no reach rule, no check names them).
fn tools(env: &Environment, services: &mut IndexMap<String, Service>) {
    for (name, plan) in &env.tools {
        let tool = &plan.tool;
        let shell = name == "shell";
        let mut t = Service {
            image: Some(env.images.pull(&plan.image)),
            hostname: Some(name.clone()),
            command: tool.command.clone(),
            restart: Some(Restart::UnlessStopped),
            ..Service::default()
        };
        if tool.command.is_empty() && shell {
            t.init = true;
            t.entrypoint = vec!["sleep".into(), "infinity".into()];
        }
        if shell {
            t.cap_add = vec!["NET_ADMIN".into(), "NET_RAW".into()];
        }
        for (net, ip) in &plan.addresses {
            // On an IPv6-only network, Docker hands the tool its address.
            let at = (!ipv6::only(env, net)).then(|| Attachment::at(*ip));
            t.networks.insert(net.clone(), at);
        }
        if let (Some(port), Some(host)) = (tool.port, tool.publish) {
            t.ports = vec![format!("${{{PUBLISH_ADDRESS}:-127.0.0.1}}:{host}:{port}")];
        }
        services.insert(tool_service(name), t);
    }
}

/// The named volumes: the machines' (and their disks'), and the inputs'.
fn volumes(env: &Environment) -> IndexMap<String, Volume> {
    let mut out = storage::declared(env);
    out.extend(secrets::inputs_volumes(env));
    out
}
