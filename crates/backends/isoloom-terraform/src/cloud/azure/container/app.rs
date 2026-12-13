//! A machine's Container App: one replica of its own container, after the ones that prepare
//! it.
//!
//! - `isoloom-probe`, an init container, copies Isoloom's static busybox into a volume the
//!   machine sees read-only at [`PROBE_DIR`], with the runner of the `exec` checks that run
//!   inside it.
//! - `isoloom-files`, an init container, places the machine's files and secrets
//!   ([`crate::cloud::container::files`]). Their values are secrets of the app, given to it in
//!   its environment.
//! - The machine's container starts once these have ended well. A TCP probe on its first port
//!   says when it is ready.
//! - `isoloom-check` stays beside the machine when checks stand on it ([`super::checks`]).
//! - Its ingress carries its port, in the environment only unless it is published
//!   ([`ingress`]).

use isoloom_plan::Environment;
use isoloom_render::constraints;
use isoloom_render::container::{PROBE_DIR, PROBE_IMAGE};

use super::limits::{self, Size, Transport};
use super::{checks, network};
use crate::cloud::container::Container;
use crate::cloud::container::checks::Stand;
use crate::cloud::container::files::{FILES_DIR, Placed, files_script, folders, placed};
use crate::hcl_builder::{Block, BlockBuilder, Expression, boolean, list, number, reference, string};
use crate::module::{ResourceRef, ident};

/// The volume Isoloom's busybox is copied into.
const PROBE_VOLUME: &str = "isoloom-probe";
/// The container that copies it.
const PROBE_CONTAINER: &str = "isoloom-probe";
/// The container that places the files and secrets.
const FILES_CONTAINER: &str = "isoloom-files";
/// The workload profile every app runs on: serverless, billed by use.
pub(super) const PROFILE: &str = "Consumption";

/// App `name`'s resource.
pub(super) fn of(name: &str) -> ResourceRef {
    ResourceRef::new("azurerm_container_app", &ident(name))
}

/// An app called `name` in the environment, with nothing in it yet: one revision at a time.
pub(super) fn app_block(name: &str) -> BlockBuilder {
    of(name)
        .block()
        .add_attribute(("name", string(name)))
        .add_attribute(("container_app_environment_id", network::environment().attr("id")))
        .add_attribute(("resource_group_name", reference("azurerm_resource_group.env.name")))
        .add_attribute(("revision_mode", string("Single")))
        .add_attribute(("workload_profile_name", string(PROFILE)))
        .add_attribute(("tags", reference("local.tags")))
}

/// A `container` or `init_container` block (`kind`) of `size`.
pub(super) fn container_block(kind: &str, name: &str, image: &str, size: Size) -> BlockBuilder {
    Block::builder(kind)
        .add_attribute(("name", string(name)))
        .add_attribute(("image", string(image)))
        .add_attribute(("cpu", Expression::from(size.cpu())))
        .add_attribute(("memory", string(size.memory())))
}

/// An `env` block with its value.
pub(super) fn env(name: &str, value: Expression) -> Block {
    Block::builder("env")
        .add_attribute(("name", string(name)))
        .add_attribute(("value", value))
        .build()
}

/// An `env` block read from the app's secret `secret`.
fn env_secret(name: &str, secret: &str) -> Block {
    Block::builder("env")
        .add_attribute(("name", string(name)))
        .add_attribute(("secret_name", string(secret)))
        .build()
}

/// A `volume_mounts` block.
fn mount(volume: &str, path: &str) -> Block {
    Block::builder("volume_mounts")
        .add_attribute(("name", string(volume)))
        .add_attribute(("path", string(path)))
        .build()
}

/// The volume of the `n`th folder.
fn folder_volume(n: usize) -> String {
    format!("isoloom-files-{n}")
}

/// The secret holding the `k`th placed value.
fn file_secret(k: usize) -> String {
    format!("isoloom-file-{k}")
}

/// The init container that brings Isoloom's busybox, and with it the runner of the `exec` checks
/// that run inside the machine (`exec`, its content in base64), as a program busybox runs.
fn probe_container(exec: Option<Expression>) -> Block {
    let b = container_block("init_container", PROBE_CONTAINER, PROBE_IMAGE, Size::LEAST).add_block(mount(PROBE_VOLUME, "/probe"));
    match exec {
        None => b.add_attribute(("command", list(["cp", "/bin/busybox", "/probe/busybox"].map(string)))),
        Some(runner) => {
            let file = format!("/probe/{}", checks::EXEC_FILE);
            let both = format!(
                "cp /bin/busybox /probe/busybox && {{ echo '#!{PROBE_DIR}/busybox sh'; printf %s \"$ISOLOOM_EXEC\" | base64 -d; }} > {file} && chmod 755 {file}"
            );
            b.add_attribute(("command", list([string("sh"), string("-c")])))
                .add_attribute(("args", list([string(both)])))
                .add_block(env("ISOLOOM_EXEC", runner))
        }
    }
    .build()
}

/// The init container that places the files and secrets: the machine's own image as root, run
/// by Isoloom's busybox, each value from the app's secrets.
fn files_container(c: &Container, dirs: &[&str], placed: &[Placed]) -> Block {
    let mut b = container_block("init_container", FILES_CONTAINER, c.reference, Size::LEAST)
        .add_attribute(("command", list([string(format!("{PROBE_DIR}/busybox")), string("sh"), string("-c")])))
        .add_attribute(("args", list([string(files_script(dirs, placed))])))
        .add_block(mount(PROBE_VOLUME, PROBE_DIR));
    for n in 0..dirs.len() {
        b = b.add_block(mount(&folder_volume(n), &format!("{FILES_DIR}/{n}")));
    }
    for k in 0..placed.len() {
        b = b.add_block(env_secret(&format!("ISOLOOM_FILE_{k}"), &file_secret(k)));
    }
    b.build()
}

/// The machine's own container: its image, its command (or kept idle), its environment, its
/// volumes and its readiness probe.
fn machine_container(env_: &Environment, c: &Container, dirs: &[&str], probed: bool, size: Size) -> Block {
    let mut b = container_block("container", c.name, c.reference, size);
    if let Some(command) = &c.plan.process.command {
        b = b.add_attribute(("args", list(command.argv().into_iter().map(string))));
    } else if c.idle() {
        // Kept running for the user to work from, whatever the image starts.
        b = b
            .add_attribute(("command", list([string("sleep")])))
            .add_attribute(("args", list([string("infinity")])));
    }
    let mut fixed = constraints::machine_env(env_.constraints.as_ref());
    fixed.extend(c.plan.settings.environment.iter().map(|(k, v)| (k.clone(), v.clone())));
    for (k, v) in fixed {
        b = b.add_block(env(&k, string(v)));
    }
    for i in &c.plan.inputs {
        b = b.add_block(env(i, reference(&format!("var.{i}"))));
    }
    if probed {
        b = b.add_block(mount(PROBE_VOLUME, PROBE_DIR));
    }
    for (n, dir) in dirs.iter().enumerate() {
        b = b.add_block(mount(&folder_volume(n), dir));
    }
    if let Some(port) = c.spec.ready_ports().first() {
        b = b.add_block(
            Block::builder("readiness_probe")
                .add_attribute(("transport", string("TCP")))
                .add_attribute(("port", number(u64::from(*port))))
                .build(),
        );
    }
    b.build()
}

/// The machine's ingress, when it has a port: in the environment only, or open outside to
/// `allowed_cidr` (and to its own network, which the same rules filter) when it is published.
/// Plain HTTP on 80 is the environment's HTTP, routed by the app's name; any other port is TCP on
/// its own number.
fn ingress(env_: &Environment, c: &Container) -> Option<Block> {
    let p = c.spec.ports.first()?;
    let transport = limits::transport(p);
    let published = !c.plan.ports.is_empty();
    let mut b = Block::builder("ingress")
        .add_attribute(("external_enabled", boolean(published)))
        .add_attribute(("target_port", number(u64::from(p.port))))
        .add_attribute(("transport", string(transport.id())));
    if transport == Transport::Tcp {
        b = b.add_attribute(("exposed_port", number(u64::from(p.port))));
    } else {
        b = b.add_attribute(("allow_insecure_connections", boolean(true)));
    }
    b = b.add_block(
        Block::builder("traffic_weight")
            .add_attribute(("latest_revision", boolean(true)))
            .add_attribute(("percentage", number(100)))
            .build(),
    );
    if published {
        let own = env_.networks.values().map(|n| ("network", string(n.cidr.to_string())));
        for (name, range) in std::iter::once(("allowed", reference("var.allowed_cidr"))).chain(own) {
            b = b.add_block(
                Block::builder("ip_security_restriction")
                    .add_attribute(("name", string(name)))
                    .add_attribute(("action", string("Allow")))
                    .add_attribute(("ip_address_range", range))
                    .build(),
            );
        }
    }
    Some(b.build())
}

/// The machine's app: its secrets, its containers and volumes, its ingress. `apply` makes it
/// after the machines it depends on.
pub(super) fn block(env_: &Environment, c: &Container, stands: &[Stand]) -> Block {
    let placed = placed(c);
    let dirs = folders(c, &placed);
    let stand = checks::on(stands, c.name);
    let exec = stand.and_then(|s| s.exec.as_deref()).map(checks::read);
    let check = stand.and_then(checks::container);
    let probed = !dirs.is_empty() || exec.is_some();
    let size = limits::size_of(c, check.is_some()).unwrap_or(Size::LEAST);
    let mut template = Block::builder("template")
        .add_attribute(("min_replicas", number(1)))
        .add_attribute(("max_replicas", number(1)));
    if probed {
        template = template.add_block(probe_container(exec));
    }
    if !dirs.is_empty() {
        template = template.add_block(files_container(c, &dirs, &placed));
    }
    template = template.add_block(machine_container(env_, c, &dirs, probed, size));
    template = template.add_blocks(check);
    let volumes = probed.then(|| PROBE_VOLUME.to_owned()).into_iter().chain((0..dirs.len()).map(folder_volume));
    for volume in volumes {
        template = template.add_block(
            Block::builder("volume")
                .add_attribute(("name", string(volume)))
                .add_attribute(("storage_type", string("EmptyDir")))
                .build(),
        );
    }
    let mut b = app_block(c.name);
    for (k, p) in placed.iter().enumerate() {
        b = b.add_block(
            Block::builder("secret")
                .add_attribute(("name", string(file_secret(k))))
                .add_attribute(("value", p.value.clone()))
                .build(),
        );
    }
    b = b.add_block(template.build()).add_blocks(ingress(env_, c));
    let known = |dep: &&String| env_.machines.contains_key(dep.as_str());
    let after: Vec<Expression> = c.plan.depends_on.iter().filter(known).map(|dep| of(dep).whole()).collect();
    if !after.is_empty() {
        b = b.add_attribute(("depends_on", list(after)));
    }
    b.build()
}
