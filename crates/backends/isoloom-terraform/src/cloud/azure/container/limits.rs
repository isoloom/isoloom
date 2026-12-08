//! What Container Apps can't give, refused with the reason, and the size an app gets.

use isoloom_plan::checks::Position;
use isoloom_plan::{Environment, VolumeKind};
use isoloom_spec::model::{Arch, Port, Protocol};

use crate::cloud::container::Container;
use crate::cloud::container::files::at_root;

/// The most an app of the Consumption profile has: 4 vCPUs and 8 GB, in quarters of a vCPU
/// with twice as many GB (<https://learn.microsoft.com/azure/container-apps/containers#allocations>).
const MOST_QUARTERS: u32 = 16;

/// The longest subnet a Container Apps environment of workload profiles takes.
pub(super) const LONGEST_SUBNET: u8 = 27;

/// The size of an app's container: its vCPUs in quarters, with half a GB of memory each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Size {
    /// Quarters of a vCPU.
    pub(super) quarters: u32,
}

impl Size {
    /// The size of Isoloom's own containers: a quarter of a vCPU, half a GB.
    pub(super) const LEAST: Size = Size { quarters: 1 };

    /// Its vCPUs, as Container Apps writes them (`0.25`).
    pub(super) fn cpu(self) -> f64 {
        f64::from(self.quarters) / 4.0
    }

    /// Its memory, as Container Apps writes it (`0.5Gi`).
    pub(super) fn memory(self) -> String {
        let gb = f64::from(self.quarters) / 2.0;
        format!("{gb}Gi")
    }
}

/// The smallest size with `cpus` vCPUs (`None`: the least that holds the memory) and `memory_mb`
/// of memory, beside `beside` quarters Isoloom's own containers take; `None` when the Consumption
/// profile has none that large.
pub(super) fn size(cpus: Option<u32>, memory_mb: u32, beside: u32) -> Option<Size> {
    let for_cpus = cpus.unwrap_or(0).saturating_mul(4);
    // Half a GB (512 MB) a quarter.
    let for_memory = memory_mb.div_ceil(512);
    let quarters = for_cpus.max(for_memory).max(1);
    (quarters + beside <= MOST_QUARTERS).then_some(Size { quarters })
}

/// The size of machine `c`'s container, beside the check container when checks stand on it.
pub(super) fn size_of(c: &Container, checked: bool) -> Option<Size> {
    size(c.plan.resources.cpus, c.plan.size().memory_mb, u32::from(checked))
}

/// Why Container Apps can't run `env`, if it can't: its network, then the first machine in
/// spec order it can't run, then its ports across machines, then its checks.
pub(super) fn refusal(env: &Environment) -> Option<String> {
    network(env)
        .or_else(|| Container::all(env).iter().find_map(|c| machine(env, c)))
        .or_else(|| ports(env))
        .or_else(|| checks(env))
}

/// Why the environment's networks can't be one environment's subnet.
fn network(env: &Environment) -> Option<String> {
    if env.networks.len() > 1 {
        return Some(
            "a Container Apps environment is on one subnet, and its apps reach each other through its own ingress, with no rule between networks: Isoloom writes one environment, so one network".to_owned(),
        );
    }
    let (name, _) = env.networks.iter().find(|(_, p)| p.cidr.cidr().prefix() > LONGEST_SUBNET)?;
    Some(format!(
        "network `{name}` is smaller than a /{LONGEST_SUBNET}, the smallest subnet a Container Apps environment takes"
    ))
}

/// Whether `name` is a Container App's name: lowercase letters, digits and hyphens, starting
/// with a letter, ending with a letter or digit, no two hyphens in a row, 2 to 32 characters.
pub(super) fn app_name(name: &str) -> bool {
    let ok_chars = name.chars().all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-');
    let starts = name.starts_with(|ch: char| ch.is_ascii_lowercase());
    let ends = name.ends_with(|ch: char| ch.is_ascii_lowercase() || ch.is_ascii_digit());
    (2..=32).contains(&name.len()) && ok_chars && starts && ends && !name.contains("--")
}

/// Why Container Apps can't run machine `c` as its runtime settings ask, if it can't.
fn runtime(c: &Container) -> Option<String> {
    let name = c.name;
    let no = |what: &str, why: &str| Some(format!("machine `{name}` {what}: {why}"));
    if c.spec.privileged {
        return no("is `privileged`", "Container Apps runs no privileged container");
    }
    if c.plan.platform.unwrap_or(c.plan.arch) == Arch::Arm64 {
        return no("runs on arm64", "Container Apps runs amd64 containers only");
    }
    if c.spec.read_only {
        return no("has a `read_only` root", "Container Apps can't make a container's root read-only");
    }
    if !c.spec.tmpfs.is_empty() || c.spec.shm_size.is_some() {
        return no("has a memory-backed mount (`tmpfs`, `shm_size`)", "Container Apps has none");
    }
    if c.spec.dns.is_some() {
        return no("sets its own resolver (`dns`)", "an app resolves through its environment's");
    }
    if c.plan.process.working_dir.is_some() {
        return no("sets its working folder (`working_dir`)", "Container Apps sets none: it starts in the image's");
    }
    if c.plan.process.health.is_some() {
        return no(
            "has a `healthcheck` of its own",
            "Container Apps probes a container over HTTP or TCP only, never with a command",
        );
    }
    if !c.plan.settings.ulimits.is_empty() || !c.plan.settings.sysctls.is_empty() {
        return no("sets `ulimits` or `sysctls`", "Container Apps sets neither");
    }
    None
}

/// Why Container Apps can't run machine `c`, if it can't.
fn machine(env: &Environment, c: &Container) -> Option<String> {
    let name = c.name;
    let no = |what: &str, why: &str| Some(format!("machine `{name}` {what}: {why}"));
    if !app_name(name) {
        return no(
            "has a name Container Apps refuses",
            "an app's name is 2 to 32 lowercase letters, digits and hyphens, starting with a letter",
        );
    }
    if let Some(why) = runtime(c) {
        return Some(why);
    }
    if !c.set_up().is_empty() {
        return no(
            "has `setup` scripts",
            "they run with the project's files, which Isoloom doesn't bring to Container Apps",
        );
    }
    if let Some(v) = c.plan.volumes.iter().find(|v| matches!(v.kind, VolumeKind::Shared { .. })) {
        return no(
            &format!("shares volume `{}` with another machine", v.name),
            "two apps share nothing but a network file share, which Isoloom doesn't write",
        );
    }
    if let Some(f) = at_root(c) {
        return no(
            &format!("gets file `{f}` at the root"),
            "an app gets a file through a volume mounted on its folder, and `/` can't be one. Place it in a folder",
        );
    }
    let checked = crate::cloud::container::checks::stands(env).iter().any(|s| s.on(c.name) && s.runner.is_some());
    if size_of(c, checked).is_none() {
        return no(
            "is larger than any Container App",
            "the largest has 4 vCPUs and 8 GB of memory (less a quarter of a vCPU when checks stand on it)",
        );
    }
    own_ports(c)
}

/// How a port is reached in the environment: HTTP on the environment's port 80, or TCP on its
/// own number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Transport {
    /// HTTP, routed by the app's name.
    Http,
    /// TCP, on its own number.
    Tcp,
}

impl Transport {
    /// As the ingress writes it.
    pub(super) fn id(self) -> &'static str {
        match self {
            Transport::Http => "http",
            Transport::Tcp => "tcp",
        }
    }
}

/// How port `p` is reached: HTTP when it is plain HTTP on 80, the port the environment serves
/// HTTP on; TCP on its own number otherwise.
pub(super) fn transport(p: &Port) -> Transport {
    if p.port == 80 && p.http && !p.tls { Transport::Http } else { Transport::Tcp }
}

/// Why the ingress can't carry machine `c`'s ports.
fn own_ports(c: &Container) -> Option<String> {
    let name = c.name;
    let no = |why: String| Some(format!("machine `{name}` {why}"));
    if c.spec.ports.len() > 1 {
        return no("has several ports: Isoloom gives a Container App one ingress, on one port".to_owned());
    }
    let p = c.spec.ports.first()?;
    if p.protocol == Protocol::Udp {
        return no(format!("has UDP port {}: Container Apps carries TCP only", p.port));
    }
    if transport(p) == Transport::Tcp && matches!(p.port, 80 | 443) {
        return no(format!(
            "has TCP port {} that isn't plain HTTP: the environment keeps 80 and 443 for its HTTP ingress",
            p.port
        ));
    }
    let published = c.plan.ports.iter().find(|pp| pp.publish != pp.port)?;
    no(format!(
        "publishes port {} as {}: a Container App answers outside on its own port",
        published.port, published.publish
    ))
}

/// Why two machines' ports can't share the environment: a TCP port is the environment's once.
fn ports(env: &Environment) -> Option<String> {
    let containers = Container::all(env);
    let tcp = |c: &Container| {
        c.spec
            .ports
            .iter()
            .filter(|p| transport(p) == Transport::Tcp)
            .map(|p| p.port)
            .collect::<Vec<_>>()
    };
    for (i, a) in containers.iter().enumerate() {
        for b in containers.iter().skip(i + 1) {
            if let Some(port) = tcp(a).into_iter().find(|p| tcp(b).contains(p)) {
                return Some(format!(
                    "machines `{}` and `{}` both listen on TCP port {port}: a Container Apps environment gives a TCP port to one app",
                    a.name, b.name
                ));
            }
        }
    }
    None
}

/// Why the environment's checks can't stand where they do.
fn checks(env: &Environment) -> Option<String> {
    let stands = crate::cloud::container::checks::stands(env);
    if stands.iter().any(|s| s.scripts) {
        return Some("a check runs a project script, and Isoloom doesn't bring the project's files to Container Apps".to_owned());
    }
    let own = stands.iter().any(|s| s.position == Position::Networks && s.runner.is_some());
    (own && env.machines.contains_key(super::checks::OWN)).then(|| {
        format!(
            "a machine is named `{}`, the app the checks that stand on the network run in",
            super::checks::OWN
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_app_is_the_smallest_consumption_size_that_holds_the_machine() {
        let quarters = |cpus, mb, beside| size(cpus, mb, beside).map(|s| s.quarters);
        assert_eq!(quarters(None, 256, 0), Some(1));
        assert_eq!(quarters(None, 513, 0), Some(2));
        assert_eq!(quarters(Some(1), 512, 0), Some(4));
        assert_eq!(quarters(Some(2), 6000, 0), Some(12));
        assert_eq!(quarters(Some(4), 512, 0), Some(16));
        // The check container takes its quarter of the most.
        assert_eq!(quarters(Some(4), 512, 1), None);
        assert_eq!(quarters(None, 8193, 0), None);
        let s = Size { quarters: 3 };
        assert_eq!((s.cpu(), s.memory()), (0.75, "1.5Gi".to_owned()));
        assert_eq!(Size::LEAST.memory(), "0.5Gi");
    }

    #[test]
    fn an_app_name_is_what_container_apps_takes() {
        assert!(app_name("web"));
        assert!(app_name("db-01"));
        assert!(!app_name("w"));
        assert!(!app_name("Web"));
        assert!(!app_name("1web"));
        assert!(!app_name("web-"));
        assert!(!app_name("we--b"));
        assert!(!app_name("web_1"));
        assert!(!app_name(&"a".repeat(33)));
    }

    use crate::cloud::Cloud;
    use crate::cloud::container::CloudContainerModule;
    use isoloom_spec::model::Target;

    /// Two machines on one network: TCP on 6379, HTTP on 80.
    const PAIR: &str = "version: 1\nname: pair\nnetworks:\n  lab: { cidr: 10.70.0.0/24 }\nmachines:\n  web:\n    networks: { lab: 10 }\n    ports: { web: { port: 80, protocol: http } }\n    app: { image: \"nginx:1.27-alpine\" }\n  cache:\n    networks: { lab: 20 }\n    ports: { redis: 6379 }\n    app: { image: \"redis:7-alpine\" }\n";

    fn why(yaml: &str) -> Option<String> {
        CloudContainerModule::new(Cloud::Azure).refusal(&crate::testing::planned(yaml, Target::CloudContainer))
    }

    #[test]
    fn what_container_apps_cant_carry_is_refused() {
        assert_eq!(why(PAIR), None);
        let udp = PAIR.replace("ports: { redis: 6379 }", "ports: { dns: { port: 53, protocol: udp } }");
        assert!(why(&udp).is_some_and(|w| w.contains("TCP only")), "{:?}", why(&udp));
        let twice = PAIR.replace("ports: { web: { port: 80, protocol: http } }", "ports: { redis: 6379 }");
        assert!(why(&twice).is_some_and(|w| w.contains("TCP port 6379")), "{:?}", why(&twice));
        let small = PAIR.replace("10.70.0.0/24", "10.70.0.0/28");
        assert!(why(&small).is_some_and(|w| w.contains("/27")), "{:?}", why(&small));
        let tcp80 = PAIR.replace("{ port: 80, protocol: http }", "80");
        assert!(why(&tcp80).is_some_and(|w| w.contains("isn't plain HTTP")), "{:?}", why(&tcp80));
    }
}
