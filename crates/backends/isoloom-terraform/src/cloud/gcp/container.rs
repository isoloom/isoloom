//! Google Cloud's `cloud-container` module, `.isoloom/cloud-container/gcp/main.tf`: the
//! machine on Cloud Run, a service of one instance.
//!
//! Cloud Run is narrow, and the module takes only what it gives:
//!
//! - A service takes HTTP requests at its own URL, through Google's front end, and its instances
//!   have no address on a network: no machine can reach another, so the environment is one
//!   machine, serving HTTP on one port.
//! - A service has no exec: nothing runs the checks or opens a shell, so an environment with
//!   checks of its own, or a machine kept idle to work from, is refused. The checks Isoloom
//!   derives (no internet from an offline network) aren't run there.
//! - Nothing runs before the machine's container to place files, secrets or volumes.
//! - A published port answers at the service's URL, over HTTPS, to callers with the right to
//!   invoke it (an identity token: Cloud Run filters callers by who they are, not by address).
//!   An unpublished one answers inside the project only.
//! - A network without internet sends all the service's traffic into a subnet of its exact
//!   range with no way out (Direct VPC egress). Cloud Run pulls the image itself, outside it.

use isoloom_plan::Environment;
use isoloom_spec::model::{Arch, Protocol};

use super::own_project;
use crate::cloud::container::{Container, ContainerDriver};
use crate::cloud::instance::name_with;
use crate::hcl_builder::{Block, Expression, Module, attr, boolean, index, list, number, object, reference, string};
use crate::module::{ResourceRef, Usage, ident, output, providers};

/// Its `cloud-container` driver.
pub(crate) const DRIVER: ContainerDriver = ContainerDriver {
    base: super::BASE,
    usage: |folder| Usage {
        folder,
        before: "",
        apply: " -var billing_account=<id>",
        key: None,
        after: "",
    },
    requires: &[providers::GOOGLE],
    write,
    refusal,
    allowed_cidr: false,
};

/// The longest a Cloud Run service's name is.
const LONGEST_NAME: usize = 49;
/// The longest subnet Direct VPC egress takes.
const LONGEST_SUBNET: u8 = 26;
/// The length of `local.name` beside the environment's name: `isoloom-`, `-` and 8 hex digits.
const NAME_BESIDE: usize = 17;

/// A Cloud Run size: its vCPUs and its memory, in MB.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Size {
    /// vCPUs.
    cpus: u32,
    /// Memory, in MB.
    memory_mb: u32,
}

/// Cloud Run's vCPUs, each with the least and the most memory it takes, in MB
/// (<https://cloud.google.com/run/docs/configuring/services/memory-limits>).
const SIZES: [(u32, u32, u32); 4] = [(1, 512, 4096), (2, 512, 8192), (4, 2048, 16384), (8, 4096, 32768)];

/// The smallest size with `cpus` vCPUs (`None`: one, or more for the memory) holding
/// `memory_mb`; `None` when Cloud Run has none that large.
fn size(cpus: Option<u32>, memory_mb: u32) -> Option<Size> {
    let cpus_asked = cpus.unwrap_or(1);
    SIZES
        .iter()
        .find(|(c, _, most)| *c >= cpus_asked && *most >= memory_mb)
        .map(|&(vcpus, least, _)| Size {
            cpus: vcpus,
            memory_mb: memory_mb.max(least),
        })
}

/// Why Cloud Run can't run `env`, if it can't.
fn refusal(env: &Environment) -> Option<String> {
    let containers = Container::all(env);
    if containers.len() > 1 {
        return Some(
            "a Cloud Run service has no address on a network, so no machine reaches another: Isoloom runs an environment of one machine there".to_owned(),
        );
    }
    if env.checks.iter().any(|c| !c.derived) {
        return Some("the spec has checks, and Cloud Run has no exec to run them in a container".to_owned());
    }
    let closed = env.networks.iter().find(|(_, p)| !p.internet && p.cidr.cidr().prefix() > LONGEST_SUBNET);
    if let Some((name, _)) = closed {
        return Some(format!(
            "network `{name}` has no internet and is smaller than a /{LONGEST_SUBNET}, the smallest subnet Cloud Run sends a service's traffic through"
        ));
    }
    containers.iter().find_map(|c| machine(env, c))
}

/// Why Cloud Run can't run machine `c`, if it can't.
fn machine(env: &Environment, c: &Container) -> Option<String> {
    let name = c.name;
    let no = |what: &str, why: &str| Some(format!("machine `{name}` {what}: {why}"));
    let full = NAME_BESIDE + env.name.len() + 1 + name.len();
    if full > LONGEST_NAME || name.chars().any(|ch| !(ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')) {
        return no(
            "has a name Cloud Run refuses",
            "its service is `isoloom-<environment>-<id>-<machine>`, at most 49 lowercase letters, digits and hyphens",
        );
    }
    if c.idle() {
        return no("is kept idle to work from", "Cloud Run has no exec to open a shell in it");
    }
    if c.spec.privileged {
        return no("is `privileged`", "Cloud Run runs no privileged container");
    }
    if c.plan.platform.unwrap_or(c.plan.arch) == Arch::Arm64 {
        return no("runs on arm64", "Cloud Run runs amd64 containers only");
    }
    if c.plan.addresses.len() > 1 {
        return no("is on several networks", "a Cloud Run service sends its traffic into one subnet");
    }
    if c.spec.read_only {
        return no("has a `read_only` root", "Cloud Run can't make a container's root read-only");
    }
    if !c.spec.tmpfs.is_empty() || c.spec.shm_size.is_some() || !c.plan.volumes.is_empty() {
        return no("has volumes (`volumes`, `tmpfs`, `shm_size`)", "Isoloom writes none on Cloud Run");
    }
    if !c.plan.files.is_empty() || !c.plan.secrets.is_empty() {
        return no("gets files or secrets", "Cloud Run runs nothing before the machine's container to place them");
    }
    if c.spec.dns.is_some() {
        return no("sets its own resolver (`dns`)", "Cloud Run resolves for the service");
    }
    if c.plan.process.health.is_some() {
        return no(
            "has a `healthcheck` of its own",
            "Cloud Run probes a container over HTTP, TCP or gRPC only, never with a command",
        );
    }
    if !c.plan.settings.ulimits.is_empty() || !c.plan.settings.sysctls.is_empty() {
        return no("sets `ulimits` or `sysctls`", "Cloud Run sets neither");
    }
    if !c.set_up().is_empty() {
        return no("has `setup` scripts", "Cloud Run has no exec to run them in the container");
    }
    if size(c.plan.resources.cpus, c.plan.size().memory_mb).is_none() {
        return no("is larger than any Cloud Run instance", "the largest has 8 vCPUs and 32 GB of memory");
    }
    match c.spec.ports.as_slice() {
        [p] if p.protocol == Protocol::Tcp && p.http && !p.tls => None,
        [p] if p.tls => no(
            &format!("serves HTTPS on port {}", p.port),
            "Cloud Run brings HTTPS itself, and speaks plain HTTP to the container",
        ),
        _ => no(
            "doesn't serve plain HTTP on one port",
            "a Cloud Run service takes HTTP requests on one port only",
        ),
    }
}

/// Image `reference` as Cloud Run pulls it: one from Docker Hub with its registry written out.
fn pulled(reference: &str) -> String {
    let first = reference.split('/').next().unwrap_or_default();
    let has_registry = reference.contains('/') && (first.contains('.') || first.contains(':') || first == "localhost");
    match (has_registry, reference.contains('/')) {
        (true, _) => reference.to_owned(),
        (false, true) => format!("docker.io/{reference}"),
        (false, false) => format!("docker.io/library/{reference}"),
    }
}

/// Machine `name`'s service.
fn service(name: &str) -> ResourceRef {
    ResourceRef::new("google_cloud_run_v2_service", &ident(name))
}

/// The Cloud Run API, in the project of its own.
fn api() -> ResourceRef {
    ResourceRef::new("google_project_service", "run")
}

/// The module's blocks after its head: the Cloud Run API, the network when it has no internet,
/// the machine's service, the outputs.
fn write(env: &Environment, module: &mut Module) {
    let containers = Container::all(env);
    module.block(
        api()
            .block()
            .add_attribute(("count", own_project()))
            .add_attribute(("project", attr(index(reference("google_project.env"), 0), "project_id")))
            .add_attribute(("service", string("run.googleapis.com")))
            .add_attribute(("disable_on_destroy", boolean(false)))
            .build(),
    );
    for c in &containers {
        let net = c.plan.addresses.keys().next().and_then(|n| env.networks.get_key_value(n));
        let closed = net.filter(|(_, p)| !p.internet);
        if let Some((name, p)) = closed {
            module.commented(
                "The network without internet: a subnet of its exact range with no way out, which the service's traffic goes into.",
                ResourceRef::new("google_compute_network", "env")
                    .block()
                    .add_attribute(("name", reference("local.name")))
                    .add_attribute(("project", reference("local.project")))
                    .add_attribute(("auto_create_subnetworks", boolean(false)))
                    .build(),
            );
            module.block(
                ResourceRef::new("google_compute_subnetwork", &ident(name))
                    .block()
                    .add_attribute(("name", name_with(&format!("-{name}"))))
                    .add_attribute(("project", reference("local.project")))
                    .add_attribute(("region", reference("var.region")))
                    .add_attribute(("network", ResourceRef::new("google_compute_network", "env").attr("id")))
                    .add_attribute(("ip_cidr_range", string(p.cidr.to_string())))
                    .build(),
            );
        }
        module.block(service_block(env, c, closed.map(|(n, _)| n.as_str())));
    }
    outputs(&containers, module);
}

/// The machine's container: its image, command, environment, port and size.
fn container_block(env: &Environment, c: &Container) -> Block {
    let size = size(c.plan.resources.cpus, c.plan.size().memory_mb).unwrap_or(Size { cpus: 1, memory_mb: 512 });
    let mut container = Block::builder("containers")
        .add_attribute(("name", string(c.name)))
        .add_attribute(("image", string(pulled(c.reference))));
    if let Some(command) = &c.plan.process.command {
        container = container.add_attribute(("args", list(command.argv().into_iter().map(string))));
    }
    if let Some(dir) = &c.plan.process.working_dir {
        container = container.add_attribute(("working_dir", string(dir.as_str())));
    }
    let mut fixed = isoloom_render::constraints::machine_env(env.constraints.as_ref());
    fixed.extend(c.plan.settings.environment.iter().map(|(k, v)| (k.clone(), v.clone())));
    let fixed = fixed.into_iter().map(|(k, v)| (k, string(v)));
    let inputs = c.plan.inputs.iter().map(|i| (i.clone(), reference(&format!("var.{i}"))));
    for (k, v) in fixed.chain(inputs) {
        container = container.add_block(Block::builder("env").add_attribute(("name", string(k))).add_attribute(("value", v)).build());
    }
    let port = c.spec.ports.first().map_or(8080, |p| p.port);
    container
        .add_block(Block::builder("ports").add_attribute(("container_port", number(u64::from(port)))).build())
        .add_block(
            Block::builder("resources")
                .add_attribute((
                    "limits",
                    object([("cpu", string(size.cpus.to_string())), ("memory", string(format!("{}Mi", size.memory_mb)))]),
                ))
                .build(),
        )
        .add_block(
            Block::builder("startup_probe")
                .add_block(Block::builder("tcp_socket").add_attribute(("port", number(u64::from(port)))).build())
                .build(),
        )
        .build()
}

/// The machine's service: one instance of its container, kept running, its traffic into the
/// subnet of `closed` (a network without internet) when there is one.
fn service_block(env: &Environment, c: &Container, closed: Option<&str>) -> Block {
    let container = container_block(env, c);
    let mut template = Block::builder("template")
        .add_block(
            Block::builder("scaling")
                .add_attribute(("min_instance_count", number(1)))
                .add_attribute(("max_instance_count", number(1)))
                .build(),
        )
        .add_block(container);
    if let Some(net) = closed {
        template = template.add_block(
            Block::builder("vpc_access")
                .add_attribute(("egress", string("ALL_TRAFFIC")))
                .add_block(
                    Block::builder("network_interfaces")
                        .add_attribute(("network", ResourceRef::new("google_compute_network", "env").attr("id")))
                        .add_attribute(("subnetwork", ResourceRef::new("google_compute_subnetwork", &ident(net)).attr("id")))
                        .build(),
                )
                .build(),
        );
    }
    let ingress = if c.plan.ports.is_empty() {
        "INGRESS_TRAFFIC_INTERNAL_ONLY"
    } else {
        "INGRESS_TRAFFIC_ALL"
    };
    service(c.name)
        .block()
        .add_attribute(("name", name_with(&format!("-{}", c.name))))
        .add_attribute(("project", reference("local.project")))
        .add_attribute(("location", reference("var.region")))
        .add_attribute(("deletion_protection", boolean(false)))
        .add_attribute(("ingress", string(ingress)))
        .add_attribute(("labels", crate::cloud::instance::labels(env)))
        .add_block(template.build())
        .add_attribute(("depends_on", list([api().whole()])))
        .build()
}

/// The outputs: each machine's URL (`machines`), and where each published port answers
/// (`published`), when the machine publishes one.
fn outputs(containers: &[Container], module: &mut Module) {
    let url = |name: &str| service(name).attr("uri");
    let machines: Vec<(String, Expression)> = containers.iter().map(|c| (c.name.to_owned(), url(c.name))).collect();
    module.block(output("machines", object(machines)));
    let published: Vec<(String, Expression)> = containers
        .iter()
        .flat_map(|c| c.plan.ports.iter().map(move |p| (format!("{}/{}", c.name, p.name), url(c.name))))
        .collect();
    if !published.is_empty() {
        module.commented(
            "Published services, at the service's URL over HTTPS: send an identity token (`gcloud auth print-identity-token`).",
            output("published", object(published)),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_instance_is_the_smallest_cloud_run_size_that_holds_the_machine() {
        let s = |cpus, mb| size(cpus, mb).map(|s| (s.cpus, s.memory_mb));
        assert_eq!(s(None, 256), Some((1, 512)));
        assert_eq!(s(None, 6000), Some((2, 6000)));
        assert_eq!(s(Some(4), 1024), Some((4, 2048)));
        assert_eq!(s(Some(3), 1024), Some((4, 2048)));
        assert_eq!(s(Some(8), 32768), Some((8, 32768)));
        assert_eq!(s(Some(9), 512), None);
        assert_eq!(s(None, 32769), None);
    }

    #[test]
    fn a_docker_hub_image_has_its_registry_written_out() {
        assert_eq!(pulled("nginx:1.27-alpine"), "docker.io/library/nginx:1.27-alpine");
        assert_eq!(pulled("bkimminich/juice-shop:v17"), "docker.io/bkimminich/juice-shop:v17");
        assert_eq!(pulled("ghcr.io/acme/web:1"), "ghcr.io/acme/web:1");
        assert_eq!(pulled("localhost:5000/web"), "localhost:5000/web");
    }

    use crate::cloud::Cloud;
    use crate::cloud::container::CloudContainerModule;
    use isoloom_spec::model::Target;

    /// One machine serving HTTP, published, on a network without internet.
    const WEB: &str = "version: 1\nname: run\nnetworks:\n  lab: { cidr: 10.71.0.0/24, internet: false }\nmachines:\n  web:\n    networks: { lab: 10 }\n    ports: { web: { port: 80, protocol: http, publish: 8080 } }\n    app: { image: \"nginx:1.27-alpine\" }\n";

    fn why(yaml: &str) -> Option<String> {
        CloudContainerModule::new(Cloud::Gcp).refusal(&crate::testing::environment(yaml, Target::CloudContainer))
    }

    #[test]
    fn one_http_machine_is_a_service_whose_traffic_goes_into_its_offline_subnet() {
        let env = crate::testing::environment(WEB, Target::CloudContainer);
        let module = CloudContainerModule::new(Cloud::Gcp).render(&env).unwrap().contents;
        assert!(module.contains("resource \"google_cloud_run_v2_service\" \"web\""), "{module}");
        assert!(module.contains("image = \"docker.io/library/nginx:1.27-alpine\""), "{module}");
        assert!(module.contains("ingress             = \"INGRESS_TRAFFIC_ALL\""), "{module}");
        assert!(module.contains("egress = \"ALL_TRAFFIC\""), "{module}");
        assert!(module.contains("ip_cidr_range = \"10.71.0.0/24\""), "{module}");
        assert!(!module.contains("allowed_cidr"), "Cloud Run filters callers by identity: {module}");
    }

    #[test]
    fn what_cloud_run_cant_run_is_refused() {
        assert_eq!(why(WEB), None);
        let two = WEB.to_owned()
            + "  api:\n    networks: { lab: 11 }\n    ports: { api: { port: 8080, protocol: http } }\n    app: { image: \"nginx:1.27-alpine\" }\n";
        assert!(why(&two).is_some_and(|w| w.contains("one machine")));
        let checked = WEB.to_owned() + "checks:\n  - { name: answers, http: \"http://web/\", expect: 200 }\n";
        assert!(why(&checked).is_some_and(|w| w.contains("no exec")));
        let tcp = WEB.replace("protocol: http, ", "");
        assert!(why(&tcp).is_some_and(|w| w.contains("plain HTTP")));
        let small = WEB.replace("10.71.0.0/24", "10.71.0.0/27");
        assert!(why(&small).is_some_and(|w| w.contains("/26")));
    }
}
