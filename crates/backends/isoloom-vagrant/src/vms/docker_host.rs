//! The Vagrant half of the `vagrant-docker` target: the environment's Compose file (the `docker`
//! target's), run by Docker on one VM Vagrant builds, in `.isoloom/vagrant-docker/Vagrantfile`.
//! It is the containers' form on a computer with Vagrant and no Docker, and on a server Vagrant
//! reaches, a standalone ESXi host among them (vagrant-vmware-esxi).
//!
//! - One VM, [`NAME`], Debian 12 (the box Isoloom's own VMs boot, on every provider), sized for
//!   every container at once ([`HostSize`]). It is on none of the environment's networks: they
//!   are Docker's, inside it. On ESXi it is on the management port group alone, at the address
//!   ESXi gives it there.
//! - The project goes in as on every VM, with the Compose file's folder and what it mounts
//!   (`outputs`); Docker is installed from Docker's own repository (with the spec's constraints
//!   and certificate authorities first), then the Compose file starts (`docker compose … up
//!   --wait`) with the values the containers read in its environment: each input by its name,
//!   each secret as `ISOLOOM_SECRET_<NAME>`, read from the host's environment when Vagrant runs,
//!   in base64 so no shell reads anything into them.
//! - Each port a container publishes is forwarded from this computer's loopback at its host
//!   number (the runner's choice, as on the `vagrant` target), and answers on the VM's own
//!   address (on ESXi, where the containers are reached).

use isoloom_plan::{Environment, MachineShape};
use isoloom_render::backend::Files;
use isoloom_render::container::HostSize;
use isoloom_render::{GeneratedFile, header, steps};
use isoloom_spec::contract::OUTPUT_DIR;
use isoloom_spec::model::{Protocol, Target};

use super::own::{HELPER_BOX, helper};
use super::providers::{self, Size};
use super::qemu::{self, Link};
use super::transport::shell;
use super::{esxi_port_groups, hyperv, settings, utm};
use crate::boxes::{ARM_HOST, MainBox};
use crate::error::{Error, Result};
use crate::ruby::{Provision, Ruby, Start, Value};
use crate::vagrantfile;

/// The target's folder under [`OUTPUT_DIR`].
pub const DIR: &str = "vagrant-docker";

/// The Docker host's define name: the one machine of the Vagrantfile.
pub const NAME: &str = "docker-host";

/// What the Docker host runs, from the `docker` target's files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DockerHost {
    /// The folders of Isoloom's outputs the host gets with the project (`.isoloom/docker`).
    pub outputs: Vec<String>,
    /// The commands that start the Compose file in the project's copy (`docker compose … up -d
    /// --wait`), run as root.
    pub start: Vec<String>,
    /// The variables those commands read from their environment: the inputs and secrets the
    /// containers read (`ISOLOOM_SECRET_<NAME>`).
    pub values: Vec<String>,
}

/// A port the containers publish, as the host forwards it: its number in the VM (its `publish`),
/// the key the runner's choice of host port goes by (`<machine>/<port>`), whether it moves when
/// taken.
struct Forward {
    publish: u16,
    protocol: Protocol,
    key: String,
    fixed: bool,
}

/// Each port the containers publish, once per number and protocol, in the machines' order.
fn forwards(env: &Environment) -> Vec<Forward> {
    let mut out: Vec<Forward> = Vec::new();
    for (name, mp) in env.machines.iter().filter(|(_, m)| m.shape == MachineShape::Container) {
        for p in &mp.ports {
            if !out.iter().any(|f| f.publish == p.publish && f.protocol == p.protocol) {
                out.push(Forward {
                    publish: p.publish,
                    protocol: p.protocol,
                    key: format!("{name}/{}", p.name),
                    fixed: p.fixed,
                });
            }
        }
    }
    out
}

/// The Vagrantfile of `env`'s Docker host (`env` planned for the containers), running `host`.
///
/// # Errors
///
/// [`Error::Unsupported`] when the environment has no container to run.
pub(crate) fn render(env: &Environment, host: &DockerHost) -> Result<Files> {
    if !env.machines.values().any(|m| m.shape == MachineShape::Container) {
        return Err(Error::Unsupported {
            target: Target::VagrantDocker,
            reason: "no container to run on the Docker host".to_owned(),
        });
    }
    let forwards = forwards(env);
    let mut r = Ruby::new();
    preamble(&mut r, host, !forwards.is_empty());
    r.configure(|r| {
        settings(r, env);
        r.blank();
        r.define(NAME, Start::WithUp, |r| vm(r, env, host, &forwards));
    });
    Ok(vec![GeneratedFile {
        path: format!("{OUTPUT_DIR}/{DIR}/Vagrantfile"),
        contents: r.finish(),
    }])
}

/// Before `Vagrant.configure`: how to run it, then the constants and helpers the VM uses.
fn preamble(r: &mut Ruby, host: &DockerHost, published: bool) {
    r.text(&header("#"));
    r.comment(&usage(host));
    r.blank();
    r.assign("ROOT", Value::raw("File.expand_path(\"../..\", __dir__)"));
    r.comment("This host's CPU as QEMU names it: a machine built for another one runs emulated there.");
    r.assign(
        "HOST_ARCH",
        Value::raw(format!("{ARM_HOST} ? {} : {}", Value::str("aarch64"), Value::str("x86_64"))),
    );
    let outputs: Vec<&str> = host.outputs.iter().map(String::as_str).collect();
    r.text(&super::project_rb_reading(&outputs));
    r.text(&hyperv::hyperv_rb());
    r.text(utm::UTM_RB);
    r.text(qemu::QEMU_RB);
    r.text(vagrantfile::PORT_CHECK_RB);
    r.text(vagrantfile::KEY_RB);
    r.blank();
    vagrantfile::inputs(r, &[], !host.values.is_empty());
    if published {
        vagrantfile::chosen_ports(r);
    }
    esxi_port_groups(r, "none: the containers' networks are Docker's, inside the VM");
    r.blank();
}

/// How to start and stop the Docker host with Vagrant alone, and the values it reads.
fn usage(host: &DockerHost) -> String {
    let mut lines = vec![
        format!("Start:  cd {OUTPUT_DIR}/{DIR} && vagrant up"),
        format!("Stop:   cd {OUTPUT_DIR}/{DIR} && vagrant destroy -f"),
        format!(
            "Containers: vagrant ssh {NAME} -c {}",
            isoloom_spec::shell::quote(&format!("cd {} && sudo docker compose ls", steps::PROJECT_DIR))
        ),
    ];
    if !host.values.is_empty() {
        lines.push(format!(
            "Values: set {} in the environment of each vagrant command (unset: empty)",
            host.values.join(", ")
        ));
    }
    lines.join("\n")
}

/// The Docker host's define: its box, its forwards, its providers, the project, Docker, then the
/// Compose file started.
fn vm(r: &mut Ruby, env: &Environment, host: &DockerHost, forwards: &[Forward]) {
    MainBox::plain(HELPER_BOX).render(r, "m", None);
    r.assign("m.vm.hostname", Value::str(NAME));
    for f in forwards {
        let chosen = vagrantfile::chosen_host(&f.key, f.publish);
        let forward = vagrantfile::forwarded_port("m", f.publish, chosen, f.protocol);
        // Not `fixed`: a free host port when this one is taken (another lab's, a clone's).
        r.call(if f.fixed { forward } else { forward.kw("auto_correct", true) });
    }
    let s = HostSize::of(env);
    let size = Size {
        cpus: s.cpus,
        mem: s.memory_mb,
        disk: Some(s.disk_gb),
    };
    let link = Link::None;
    let mut guest = helper(env, NAME, size, Vec::new(), &link);
    // The Debian box's 64 GB disk holds the containers on ESXi, where it can't be grown:
    // vagrant-vmware-esxi grows a boot disk on the SCSI controller only, and the box's is on SATA
    // (it fails, unable to find the boot disk).
    guest.esxi_box_disk = true;
    providers::blocks(r, &guest);
    vagrantfile::prelude(r, env, "m");
    r.provision(Provision::new("m", "isoloom_project").kw("name", Value::str("project")));
    shell(r, "docker", &setup_body(env));
    for (i, command) in (1..).zip(&host.start) {
        let call = vagrantfile::shell("m", &format!("containers ({i})")).kw_opt("env", values_env(&host.values));
        r.provision(call.script("inline", &values_then(&host.values, command)));
    }
}

/// Docker's set-up as root, once the project is in: the spec's certificate authorities, then
/// Docker from Docker's own repository unless it is there, and published ports answering whatever
/// the containers' routes. Running it again changes nothing.
fn setup_body(env: &Environment) -> String {
    let trust = steps::trust_authorities(env).unwrap_or_default();
    format!("set -e\n{trust}{}\n{}", steps::install_docker(), steps::PUBLISHED_FROM_OUTSIDE)
}

/// The provisioner's environment: each of `values` from the host's environment, in base64.
/// Nothing when there is none.
fn values_env(values: &[String]) -> Option<Value> {
    (!values.is_empty()).then(|| {
        Value::hash(values.iter().map(|name| {
            (
                Value::str(name),
                Value::raw(format!("isoloom_b64(ENV.fetch({}, {}))", Value::str(name), Value::str(""))),
            )
        }))
    })
}

/// `command` run by `sh` with each of `values` decoded from base64 into its environment.
fn values_then(values: &[String], command: &str) -> String {
    let decoded: Vec<String> = values
        .iter()
        .map(|name| format!("{name}=\"$(printf %s \"${name}\" | base64 -d)\"; export {name}\n"))
        .collect();
    let decoded = decoded.concat();
    format!("set -e\n{decoded}sh -c {}", isoloom_spec::shell::quote(command))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::environment_for as environment;

    const SPEC: &str = "version: 1
name: shop
inputs: [GREETING]
secrets:
  db_password: { env: DB_PASSWORD }
networks: { lan: { cidr: 10.9.0.0/24 } }
machines:
  web:
    networks: { lan: 10 }
    app: { image: nginx }
    ports: { http: { port: 80, publish: 8080 } }
    environment: { GREETING: { input: GREETING } }
  db:
    networks: { lan: 11 }
    app: { image: postgres }
    ports: { pg: { port: 5432, publish: 15432 } }
    environment: { POSTGRES_PASSWORD: { secret: db_password } }
";

    fn host() -> DockerHost {
        DockerHost {
            outputs: vec![".isoloom/docker".to_owned()],
            start: vec!["cd /opt/isoloom && docker compose up --wait".to_owned()],
            values: vec!["GREETING".to_owned(), "ISOLOOM_SECRET_DB_PASSWORD".to_owned()],
        }
    }

    fn vagrantfile(spec: &str) -> String {
        let env = environment(spec, Target::Docker);
        let files = render(&env, &host()).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, ".isoloom/vagrant-docker/Vagrantfile");
        files[0].contents.clone()
    }

    #[test]
    fn one_debian_vm_sized_for_the_containers_runs_the_compose_file() {
        let v = vagrantfile(SPEC);
        assert!(v.contains("config.vm.define \"docker-host\" do |m|"), "{v}");
        assert!(v.contains("m.vm.box = \"bento/debian-12\""), "{v}");
        // On none of the environment's networks: they are Docker's.
        assert!(!v.contains("m.vm.network \"private_network\""), "{v}");
        // Two containers: 2 CPUs, Docker's gigabyte and theirs (at least 2 GB).
        assert!(v.contains("v.cpus = 2"), "{v}");
        assert!(v.contains("v.guest_memsize = 2048"), "{v}");
        // At least 40 GB, but on ESXi, which can't grow the box's disk (64 GB already).
        assert!(v.contains("o.vm.disk :disk, size: \"40GB\", primary: true"), "{v}");
        assert!(!v.contains("guest_boot_disk_size"), "{v}");
        // The project with the Compose file's folder, Docker, then the containers.
        assert!(v.contains("\n!/.isoloom/docker\n"), "{v}");
        let (project, docker, containers) = (
            v.find("\"isoloom_project\", name: \"project\"").unwrap(),
            v.find("name: \"docker\"").unwrap(),
            v.find("name: \"containers (1)\"").unwrap(),
        );
        assert!(project < docker && docker < containers, "{v}");
        assert!(v.contains("docker compose up --wait"), "{v}");
    }

    #[test]
    fn the_published_ports_are_forwarded_at_the_runners_host_ports() {
        let v = vagrantfile(SPEC);
        assert!(
            v.contains(
                "m.vm.network \"forwarded_port\", guest: 8080, host: ISOLOOM_HOSTPORTS.fetch(\"web/http\", 8080), host_ip: \"127.0.0.1\", auto_correct: true"
            ),
            "{v}"
        );
        assert!(v.contains("guest: 15432, host: ISOLOOM_HOSTPORTS.fetch(\"db/pg\", 15432)"), "{v}");
    }

    #[test]
    fn values_reach_the_compose_start_in_base64_from_the_hosts_environment() {
        let v = vagrantfile(SPEC);
        assert!(
            v.contains("env: { \"GREETING\" => isoloom_b64(ENV.fetch(\"GREETING\", \"\")), \"ISOLOOM_SECRET_DB_PASSWORD\" => isoloom_b64(ENV.fetch(\"ISOLOOM_SECRET_DB_PASSWORD\", \"\")) }"),
            "{v}"
        );
        assert!(v.contains("def isoloom_b64(value)"), "{v}");
        let script = values_then(&host().values, "docker compose up");
        assert_eq!(
            script,
            "set -e\nGREETING=\"$(printf %s \"$GREETING\" | base64 -d)\"; export GREETING\nISOLOOM_SECRET_DB_PASSWORD=\"$(printf %s \"$ISOLOOM_SECRET_DB_PASSWORD\" | base64 -d)\"; export ISOLOOM_SECRET_DB_PASSWORD\nsh -c 'docker compose up'"
        );
    }

    #[test]
    fn on_esxi_the_host_is_on_the_management_port_group_alone() {
        let v = vagrantfile(SPEC);
        assert!(v.contains("m.vm.provider \"vmware_esxi\" do |v|"), "{v}");
        assert!(v.contains("v.esxi_virtual_network = esxi_networks([])"), "{v}");
        assert!(v.contains("v.esxi_hostname = ENV.fetch(\"ESXI_HOSTNAME\", \"\")"), "{v}");
    }

    #[test]
    fn an_environment_without_containers_has_no_docker_host() {
        let vms = "version: 1\nname: t\nnetworks: { lan: { cidr: 10.9.0.0/24 } }\nmachines:\n  web: { networks: { lan: 10 }, os: debian@12 }\n";
        let env = environment(vms, Target::Vagrant);
        assert!(matches!(render(&env, &host()), Err(Error::Unsupported { .. })));
    }
}
