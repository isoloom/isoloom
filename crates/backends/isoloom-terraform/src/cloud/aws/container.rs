//! AWS's `cloud-container` module, `.isoloom/cloud-container/aws/main.tf`: the containers on
//! ECS Fargate, each machine a service of one task.
//!
//! - One VPC holding every network as a subnet with its exact range. A task's address is
//!   Fargate's to pick, so the spec's addresses aren't kept: the machines find each other by
//!   name, registered in a Cloud Map private namespace the VPC searches (its DHCP options), so
//!   `web` resolves as on every other target.
//! - Security groups do what the router does on other targets ([`network`]): a network's
//!   machines reach each other, `reach` rules open one network to another, the rest is closed.
//! - Published ports answer on one Network Load Balancer, from `allowed_cidr`
//!   ([`published`]): a task's own public address changes when it restarts, the load balancer's
//!   name doesn't.
//! - A machine's files and secrets are placed by a container that runs before it ([`task`]),
//!   since a task mounts nothing from a host.
//! - A machine's `setup` scripts run in its task once it answers, with the project's files,
//!   which the module puts in a bucket of the environment ([`project`]).
//! - A network without internet is sealed once every service is steady ([`network::sealed`]):
//!   the tasks pulled their images first.

mod checks;
mod limits;
mod network;
mod project;
mod published;
mod task;

use isoloom_plan::Environment;

use crate::cloud::container::checks::Stand;
use crate::cloud::container::{Container, ContainerDriver};
use crate::hcl_builder::{Block, BlockBuilder, Expression, Module, boolean, call, list, number, object, reference, string};
use crate::module::{ResourceRef, Usage, ident, output, providers, published_output_entries};

/// Its `cloud-container` driver.
pub(crate) const DRIVER: ContainerDriver = ContainerDriver {
    base: super::BASE,
    usage: |folder| Usage {
        folder,
        before: "",
        apply: APPLY,
        key: None,
        after: "",
    },
    requires: &[providers::AWS],
    write,
    refusal: limits::refusal,
    allowed_cidr: true,
};

/// What `apply` takes: who may reach the published ports.
const APPLY: &str = " -var allowed_cidr=<your IP>/32";

/// `resource "<kind>" "env"`: one of the environment's own resources.
fn env_resource(kind: &'static str) -> ResourceRef {
    ResourceRef::new(kind, "env")
}

/// Machine `name`'s resource of `kind`.
fn of_machine(kind: &'static str, name: &str) -> ResourceRef {
    ResourceRef::new(kind, name)
}

/// Its name tag: the environment's instance, with `suffix`.
fn named(suffix: &str) -> Expression {
    object([("Name", crate::cloud::instance::name_with(suffix))])
}

/// The module's blocks after its head: the networks, the cluster and what its tasks share, each
/// machine's task and service, the load balancer of the published ports, the seal, the outputs.
fn write(env: &Environment, module: &mut Module) {
    let containers = Container::all(env);
    let stands = crate::cloud::container::checks::stands(env);
    module.block(super::zones());
    network::blocks(env, module, published::any(&containers));
    cluster(module);
    module.blocks(project::blocks(&containers, &stands));
    module.blocks(task_role_blocks(project::read(&containers, &stands), checks::any(&stands)));
    for c in &containers {
        module.block(network::security_group(env, c));
        module.block(task::definition(env, c, &stands));
        module.block(discovery(c));
        module.blocks(published::of_machine(c));
        module.block(service(env, c, &stands));
    }
    module.blocks(published::load_balancer(&containers));
    module.blocks(checks::own_blocks(env, &stands));
    module.blocks(checks::endpoint(env, &stands));
    if let Some(acl) = network::sealed(env, &containers, checks::before_seal(env, &stands)) {
        module.commented(
            "The seal: once every service is steady (its image pulled), the networks without internet go out to the environment's networks and the load balancer alone, at the network.",
            acl,
        );
    }
    outputs(env, &containers, module);
    module.blocks(checks::output_block(&containers, &stands));
}

/// The role the tasks' own containers act with.
fn task_role() -> ResourceRef {
    ResourceRef::new("aws_iam_role", "task")
}

/// Whether machine `c`'s task acts with the task role: it reads the project, or checks stand
/// on it.
fn acts(c: &Container, stands: &[Stand]) -> bool {
    project::read_by(c, stands) || checks::on(stands, c.name).is_some()
}

/// The task role and what it may do, when a task needs it: read the project's bucket
/// (`reads`), open the sessions ECS Exec runs the checks through (`sessions`).
fn task_role_blocks(reads: bool, sessions: bool) -> Vec<Block> {
    if !reads && !sessions {
        return Vec::new();
    }
    let assume = super::assumed_by("ecs-tasks.amazonaws.com");
    let mut statements = Vec::new();
    if reads {
        let objects = crate::hcl_builder::Template::new()
            .with_expr(project::bucket().attr("arn"))
            .with_text("/*")
            .into_expression();
        statements.push(object([
            ("Effect", string("Allow")),
            ("Action", list([string("s3:GetObject"), string("s3:ListBucket")])),
            ("Resource", list([project::bucket().attr("arn"), objects])),
        ]));
    }
    if sessions {
        let actions = ["CreateControlChannel", "CreateDataChannel", "OpenControlChannel", "OpenDataChannel"];
        statements.push(object([
            ("Effect", string("Allow")),
            ("Action", list(actions.map(|a| string(format!("ssmmessages:{a}"))))),
            ("Resource", string("*")),
        ]));
    }
    let policy = object([("Version", string("2012-10-17")), ("Statement", list(statements))]);
    vec![
        task_role()
            .block()
            .add_attribute(("name", crate::cloud::instance::name_with("-task")))
            .add_attribute(("assume_role_policy", assume))
            .build(),
        ResourceRef::new("aws_iam_role_policy", "task")
            .block()
            .add_attribute(("name", string("isoloom")))
            .add_attribute(("role", task_role().attr("id")))
            .add_attribute(("policy", call("jsonencode", [policy])))
            .build(),
    ]
}

/// The cluster, the log group every container writes to, and the role a task pulls its image
/// and writes its logs with. ECS Exec keeps no log of its sessions: by default it copies each
/// one to the container's log group, which a sealed network can't reach, and the session then
/// hangs.
fn cluster(module: &mut Module) {
    let exec = Block::builder("execute_command_configuration")
        .add_attribute(("logging", string("NONE")))
        .build();
    module.block(
        env_resource("aws_ecs_cluster")
            .block()
            .add_attribute(("name", reference("local.name")))
            .add_block(Block::builder("configuration").add_block(exec).build())
            .build(),
    );
    module.block(
        env_resource("aws_cloudwatch_log_group")
            .block()
            .add_attribute((
                "name",
                crate::hcl_builder::Template::text("/isoloom/")
                    .with_expr(reference("local.name"))
                    .into_expression(),
            ))
            .add_attribute(("retention_in_days", number(7)))
            .build(),
    );
    let assume = super::assumed_by("ecs-tasks.amazonaws.com");
    module.block(
        ResourceRef::new("aws_iam_role", "execution")
            .block()
            .add_attribute(("name", crate::cloud::instance::name_with("-execution")))
            .add_attribute(("assume_role_policy", assume))
            .build(),
    );
    module.block(
        ResourceRef::new("aws_iam_role_policy_attachment", "execution")
            .block()
            .add_attribute(("role", ResourceRef::new("aws_iam_role", "execution").attr("name")))
            .add_attribute(("policy_arn", string("arn:aws:iam::aws:policy/service-role/AmazonECSTaskExecutionRolePolicy")))
            .build(),
    );
}

/// The machine's name in the namespace: an A record Cloud Map keeps at its task's address.
fn discovery(c: &Container) -> Block {
    of_machine("aws_service_discovery_service", c.name)
        .block()
        .add_attribute(("name", string(c.name)))
        .add_block(
            Block::builder("dns_config")
                .add_attribute(("namespace_id", env_resource("aws_service_discovery_private_dns_namespace").attr("id")))
                .add_attribute(("routing_policy", string("MULTIVALUE")))
                .add_block(
                    Block::builder("dns_records")
                        .add_attribute(("ttl", number(5)))
                        .add_attribute(("type", string("A")))
                        .build(),
                )
                .build(),
        )
        .build()
}

/// The machine's service: one task of its definition on its network, registered under its
/// name, behind the load balancer for what it publishes. `apply` waits until it is steady (its
/// task running, healthy when it has a healthcheck), after the machines it depends on.
fn service(env: &Environment, c: &Container, stands: &[Stand]) -> Block {
    let network = c.plan.addresses.keys().next().map_or("", String::as_str);
    let mut b: BlockBuilder = of_machine("aws_ecs_service", c.name)
        .block()
        .add_attribute(("name", string(c.name)))
        .add_attribute(("cluster", env_resource("aws_ecs_cluster").attr("id")))
        .add_attribute(("task_definition", of_machine("aws_ecs_task_definition", c.name).attr("arn")))
        .add_attribute(("desired_count", number(1)))
        .add_attribute(("launch_type", string("FARGATE")))
        // One task at a time: what it wrote lives in the task, so a second one beside it would
        // start empty.
        .add_attribute(("deployment_minimum_healthy_percent", number(0)))
        .add_attribute(("deployment_maximum_percent", number(100)))
        // The checks that stand on it are run through ECS Exec.
        .add_attribute(("enable_execute_command", boolean(checks::on(stands, c.name).is_some())))
        .add_attribute(("wait_for_steady_state", boolean(true)))
        .add_block(
            Block::builder("network_configuration")
                .add_attribute(("subnets", list([network::subnet(network).attr("id")])))
                .add_attribute(("security_groups", list([of_machine("aws_security_group", c.name).attr("id")])))
                // A task in a public subnet pulls its image through its own public address.
                .add_attribute(("assign_public_ip", boolean(true)))
                .build(),
        )
        .add_block(
            Block::builder("service_registries")
                .add_attribute(("registry_arn", of_machine("aws_service_discovery_service", c.name).attr("arn")))
                .build(),
        );
    for p in &c.plan.ports {
        b = b.add_block(
            Block::builder("load_balancer")
                .add_attribute(("target_group_arn", published::target_group(c.name, p).attr("arn")))
                .add_attribute(("container_name", string(c.name)))
                .add_attribute(("container_port", number(u64::from(p.port))))
                .build(),
        );
    }
    let mut after = vec![
        network::route_association(network).whole(),
        env_resource("aws_vpc_dhcp_options_association").whole(),
        ResourceRef::new("aws_iam_role_policy_attachment", "execution").whole(),
    ];
    after.extend(c.plan.ports.iter().map(|p| published::listener(c.name, p).whole()));
    if project::read_by(c, stands) {
        after.push(project::files().whole());
    }
    if acts(c, stands) {
        after.push(ResourceRef::new("aws_iam_role_policy", "task").whole());
    }
    let known = |dep: &&String| env.machines.contains_key(dep.as_str());
    after.extend(c.plan.depends_on.iter().filter(known).map(|dep| of_machine("aws_ecs_service", dep).whole()));
    b.add_attribute(("depends_on", list(after))).build()
}

/// The outputs but `checks` ([`checks::output_block`]): the load balancer's name (`address`) and where each published port answers
/// (`published`), when a machine publishes one; each machine's name in the environment
/// (`machines`).
fn outputs(env: &Environment, containers: &[Container], module: &mut Module) {
    let domain = network::domain(env);
    let machines: Vec<(String, Expression)> = containers.iter().map(|c| (c.name.to_owned(), string(format!("{}.{domain}", c.name)))).collect();
    module.block(output("machines", object(machines)));
    if !published::any(containers) {
        return;
    }
    let address = || env_resource("aws_lb").attr("dns_name");
    module.block(output("address", address()));
    let entries = published_output_entries(containers.iter().map(|c| (c.name, c.plan)), |_| address());
    module.commented("Published services, on the load balancer.", output("published", object(entries)));
}

/// A Terraform identifier for machine `name`'s port `port`.
fn port_ident(name: &str, port: &str) -> String {
    format!("{}_{}", ident(name), ident(port))
}
