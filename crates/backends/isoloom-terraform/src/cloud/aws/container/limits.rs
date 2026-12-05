//! What Fargate can't give, refused with the reason, and the task size a machine gets.

use isoloom_plan::checks::Position;
use isoloom_plan::{Environment, VolumeKind};
use isoloom_spec::model::Protocol;
use isoloom_spec::net::Cidr;

use super::published;
use crate::cloud::container::Container;

/// A Fargate task size: its CPU units (1024 a vCPU) and its memory, in MB.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct TaskSize {
    /// CPU units.
    pub(super) cpu: u32,
    /// Memory, in MB.
    pub(super) memory_mb: u32,
}

/// The sizes Fargate has: each CPU size with the memory it takes, from its least to its most by
/// its step, in MB
/// (<https://docs.aws.amazon.com/AmazonECS/latest/developerguide/fargate-tasks-services.html#fargate-tasks-size>).
const SIZES: [(u32, u32, u32, u32); 7] = [
    (256, 512, 2048, 512),
    (512, 1024, 4096, 1024),
    (1024, 2048, 8192, 1024),
    (2048, 4096, 16384, 1024),
    (4096, 8192, 30720, 1024),
    (8192, 16384, 61440, 4096),
    (16384, 32768, 122_880, 8192),
];

/// The smallest task with `cpus` vCPUs (`None`: the machine asks for none, so the least that
/// holds its memory) and `memory_mb` of memory; `None` when Fargate has none that large.
pub(super) fn task_size(cpus: Option<u32>, memory_mb: u32) -> Option<TaskSize> {
    let units = cpus.map_or(0, |c| c.saturating_mul(1024));
    SIZES.iter().filter(|(cpu, ..)| *cpu >= units).find_map(|&(cpu, least, most, step)| {
        // 256 CPU units take 512, 1024 or 2048 MB: a step of 512 would add 1536.
        let fits = |m: &u32| *m >= memory_mb && (cpu != 256 || *m != 1536);
        let steps = (0..=(most - least) / step).map(|n| least + n * step);
        Some(TaskSize {
            cpu,
            memory_mb: steps.into_iter().find(fits)?,
        })
    })
}

/// The task size of machine `c`: its declared CPUs, its memory (its `resources`, else a
/// container's default).
pub(super) fn size_of(c: &Container) -> Option<TaskSize> {
    task_size(c.plan.resources.cpus, c.plan.size().memory_mb)
}

/// Why Fargate can't run `env`, if it can't: its networks' ranges, then the first machine in
/// spec order it can't run.
pub(super) fn refusal(env: &Environment) -> Option<String> {
    networks(env)
        .or_else(|| Container::all(env).iter().find_map(|c| machine(env, c)))
        .or_else(|| checks(env))
}

/// Why the environment's checks can't stand where they do.
fn checks(env: &Environment) -> Option<String> {
    let stands = crate::cloud::container::checks::stands(env);
    if env.networks.len() > 1 && stands.iter().any(|s| s.position == Position::Networks) {
        return Some(
            "the checks stand on every network at once (the spec has no access machine), and a Fargate task is on one network: give the spec an access machine (`access: true`) for them to run from"
                .to_owned(),
        );
    }
    let sealed = Container::all(env)
        .into_iter()
        .find(|c| c.spec.read_only && stands.iter().any(|s| s.on(c.name)))?;
    Some(format!(
        "checks run from machine `{}`, whose root is `read_only`: AWS runs them through ECS Exec, which writes there",
        sealed.name
    ))
}

/// Why the environment's networks can't be one VPC's subnets.
fn networks(env: &Environment) -> Option<String> {
    let nets: Vec<Cidr> = env.networks.values().map(|n| n.cidr.cidr()).collect();
    let family = |c: &Cidr| c.base() >> 24;
    if nets.iter().any(|c| family(c) != nets.first().map_or(0, family)) {
        return Some("AWS can't mix private ranges (10/8, 172.16/12, 192.168/16) in one VPC".to_owned());
    }
    let (name, _) = env.networks.iter().find(|(_, p)| p.cidr.cidr().prefix() > 28)?;
    Some(format!("network `{name}` is smaller than a /28, the smallest subnet AWS makes"))
}

/// Why Fargate can't run machine `c`, if it can't.
fn machine(env: &Environment, c: &Container) -> Option<String> {
    let name = c.name;
    let no = |what: &str, why: &str| Some(format!("machine `{name}` {what}: {why}"));
    if c.spec.privileged {
        return no("is `privileged`", "AWS Fargate runs no privileged container");
    }
    if c.plan.addresses.len() > 1 {
        return no("is on several networks", "a Fargate task has one network interface");
    }
    if !c.spec.tmpfs.is_empty() || c.spec.shm_size.is_some() {
        return no("has a memory-backed mount (`tmpfs`, `shm_size`)", "AWS Fargate has none");
    }
    if c.spec.dns.is_some() {
        return no("sets its own resolver (`dns`)", "a Fargate task resolves through its VPC's");
    }
    if let Some(v) = c.plan.volumes.iter().find(|v| matches!(v.kind, VolumeKind::Shared { .. })) {
        return no(
            &format!("shares volume `{}` with another machine", v.name),
            "two Fargate tasks share nothing but a network file system, which Isoloom doesn't write",
        );
    }
    if let Some(f) = c
        .plan
        .files
        .iter()
        .map(|f| f.path.as_str())
        .chain(c.plan.secrets.iter().map(|s| s.path.as_str()))
        .find(|p| folder(p) == "/")
    {
        return no(
            &format!("gets file `{f}` at the root"),
            "a Fargate task gets a file through a volume mounted on its folder, and `/` can't be one. Place it in a folder",
        );
    }
    if size_of(c).is_none() {
        return no("is larger than any Fargate task", "the largest has 16 vCPUs and 120 GB of memory");
    }
    published_ports(env, c)
}

/// Why the load balancer can't publish one of machine `c`'s ports.
fn published_ports(env: &Environment, c: &Container) -> Option<String> {
    let name = c.name;
    let udp = c.plan.ports.iter().find(|p| p.protocol == Protocol::Udp)?;
    if published::health_port(c).is_none() {
        return Some(format!(
            "machine `{name}` publishes UDP port `{}` and answers on no TCP port: an AWS load balancer checks a UDP target's health over TCP",
            udp.name
        ));
    }
    let twice = Container::all(env)
        .iter()
        .flat_map(|o| o.plan.ports.iter())
        .any(|p| p.protocol.is_tcp() && p.publish == udp.publish);
    twice.then(|| {
        format!(
            "port {} is published over both TCP and UDP: an AWS load balancer listens once on a port",
            udp.publish
        )
    })
}

/// The folder a file at `path` is in (`/` for one at the root).
pub(super) fn folder(path: &str) -> &str {
    match path.trim_end_matches('/').rsplit_once('/') {
        Some(("", _)) | None => "/",
        Some((dir, _)) => dir,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_task_is_the_smallest_fargate_size_that_holds_the_machine() {
        let size = |cpus, mb| task_size(cpus, mb).map(|s| (s.cpu, s.memory_mb));
        // No CPU asked for: the least CPU that takes the memory.
        assert_eq!(size(None, 256), Some((256, 512)));
        assert_eq!(size(None, 1500), Some((256, 2048)));
        assert_eq!(size(None, 3000), Some((512, 3072)));
        // A vCPU asked for starts at 2 GB.
        assert_eq!(size(Some(1), 512), Some((1024, 2048)));
        assert_eq!(size(Some(2), 16384), Some((2048, 16384)));
        assert_eq!(size(Some(2), 16385), Some((4096, 17408)));
        // The two largest sizes step by 4 and 8 GB.
        assert_eq!(size(Some(8), 17000), Some((8192, 20480)));
        assert_eq!(size(Some(16), 33000), Some((16384, 40960)));
        assert_eq!(size(Some(17), 1024), None);
        assert_eq!(size(None, 122_881), None);
    }

    #[test]
    fn a_files_folder_is_its_parent() {
        assert_eq!(folder("/run/lab/token"), "/run/lab");
        assert_eq!(folder("/etc/app/"), "/etc");
        assert_eq!(folder("/flag.txt"), "/");
    }
}
