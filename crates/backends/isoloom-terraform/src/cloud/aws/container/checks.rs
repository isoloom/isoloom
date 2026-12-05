//! Where the checks stand on Fargate, and how they are run.
//!
//! - A position's runner runs in a container of its own, `isoloom-check`, which starts with the
//!   environment and stays idle: in the task of the machine the checks stand on (its network
//!   interface, so they see what it sees), or, for checks from the networks themselves, in a
//!   task of its own on the network. It is there before a network without internet is sealed,
//!   which a task started later, with an image to pull, wouldn't be.
//! - A position's `exec` checks run inside the machine itself, from a runner Isoloom's busybox
//!   volume carries.
//! - Both are run through ECS Exec (the `checks` output gives each command): the AWS command
//!   line with its Session Manager plugin, from where the operator stands. A task on a sealed
//!   network reaches that service through a private endpoint of the VPC ([`endpoint`]).

use isoloom_plan::Environment;
use isoloom_plan::checks::Position;
use isoloom_render::container::{CHECK_IMAGE, PROBE_DIR};
use isoloom_spec::linux::PROJECT_DIR;

use super::{env_resource, named, network, task};
use crate::cloud::aws::{egress, ingress};
use crate::cloud::container::Container;
use crate::cloud::container::checks::Stand;
use crate::hcl_builder::{Block, Expression, Template, boolean, call, list, number, object, reference, string};
use crate::module::{ResourceRef, output};

/// The container a position's runner runs in.
pub(super) const CHECK_CONTAINER: &str = "isoloom-check";
/// The service of the checks that stand on the networks themselves.
const OWN: &str = "isoloom-check";
/// Where the check container keeps its runner.
const RUNNER: &str = "/tmp/isoloom-run.sh";
/// The file of a machine's `exec` runner, in Isoloom's busybox volume.
pub(super) const EXEC_FILE: &str = "isoloom-exec.sh";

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

/// The stand on the networks themselves, with a runner.
fn own(stands: &[Stand]) -> Option<&Stand> {
    stands.iter().find(|s| s.position == Position::Networks && s.runner.is_some())
}

/// Whether the environment's tasks are reached through ECS Exec: it has checks.
pub(super) fn any(stands: &[Stand]) -> bool {
    !stands.is_empty()
}

/// The check container of `stand`'s runner: the check image kept idle, its runner written at
/// its start. `essential` in a task of its own, not beside a machine.
pub(super) fn container(stand: &Stand, logs: Expression, essential: bool) -> Option<Expression> {
    let runner = stand.runner.as_deref()?;
    let start = format!("printf %s \"$ISOLOOM_RUNNER\" | base64 -d > {RUNNER}; exec sleep infinity");
    let mut fields = vec![
        ("name", string(CHECK_CONTAINER)),
        ("image", string(CHECK_IMAGE)),
        ("essential", boolean(essential)),
        ("entryPoint", list([string("/bin/sh"), string("-c")])),
        ("command", list([string(start)])),
        ("environment", list([object([("name", string("ISOLOOM_RUNNER")), ("value", read(runner))])])),
        // An init process reaps what a session leaves behind.
        ("linuxParameters", object([("initProcessEnabled", boolean(true))])),
        ("logConfiguration", logs),
    ];
    if stand.scripts {
        fields.push(("mountPoints", list([task::mount(task::PROJECT_VOLUME, PROJECT_DIR, true)])));
        fields.push(("dependsOn", list([task::after(task::PROJECT_CONTAINER)])));
    }
    Some(object(fields))
}

/// The security group of the checks' own task: it calls, nothing calls it.
fn own_group() -> ResourceRef {
    ResourceRef::new("aws_security_group", "isoloom_check")
}

/// The checks' own service.
fn own_service() -> ResourceRef {
    ResourceRef::new("aws_ecs_service", "isoloom_check")
}

/// The task and service of the checks that stand on the networks themselves: on the
/// environment's network (one: [`super::limits`] refuses more), reached as a machine there is.
pub(super) fn own_blocks(env: &Environment, stands: &[Stand]) -> Vec<Block> {
    let (Some(stand), Some(net)) = (own(stands), env.networks.keys().next()) else {
        return Vec::new();
    };
    let Some(check) = container(stand, task::logs(OWN), true) else {
        return Vec::new();
    };
    let mut containers = Vec::new();
    let definition = ResourceRef::new("aws_ecs_task_definition", "isoloom_check");
    let mut d = definition
        .block()
        .add_attribute(("family", crate::cloud::instance::name_with("-check")))
        .add_attribute(("requires_compatibilities", list([string("FARGATE")])))
        .add_attribute(("network_mode", string("awsvpc")))
        .add_attribute(("cpu", string("256")))
        .add_attribute(("memory", string("512")))
        .add_attribute(("execution_role_arn", ResourceRef::new("aws_iam_role", "execution").attr("arn")))
        .add_attribute(("task_role_arn", super::task_role().attr("arn")));
    if stand.scripts {
        containers.push(task::project_container(OWN));
        d = d.add_block(Block::builder("volume").add_attribute(("name", string(task::PROJECT_VOLUME))).build());
    }
    containers.push(check);
    let mut after = vec![
        network::route_association(net).whole(),
        ResourceRef::new("aws_iam_role_policy_attachment", "execution").whole(),
        ResourceRef::new("aws_iam_role_policy", "task").whole(),
    ];
    if stand.scripts {
        after.push(super::project::files().whole());
    }
    vec![
        own_group()
            .block()
            .add_attribute(("name", crate::cloud::instance::name_with("-check")))
            .add_attribute(("vpc_id", env_resource("aws_vpc").attr("id")))
            .add_block(egress())
            .build(),
        d.add_attribute(("container_definitions", call("jsonencode", [list(containers)]))).build(),
        own_service()
            .block()
            .add_attribute(("name", string(OWN)))
            .add_attribute(("cluster", env_resource("aws_ecs_cluster").attr("id")))
            .add_attribute(("task_definition", definition.attr("arn")))
            .add_attribute(("desired_count", number(1)))
            .add_attribute(("launch_type", string("FARGATE")))
            .add_attribute(("enable_execute_command", boolean(true)))
            .add_attribute(("wait_for_steady_state", boolean(true)))
            .add_block(
                Block::builder("network_configuration")
                    .add_attribute(("subnets", list([network::subnet(net).attr("id")])))
                    .add_attribute(("security_groups", list([own_group().attr("id")])))
                    .add_attribute(("assign_public_ip", boolean(true)))
                    .build(),
            )
            .add_attribute(("depends_on", list(after)))
            .build(),
    ]
}

/// The network a stand's task is on.
fn network_of<'a>(env: &'a Environment, stand: &Stand) -> Option<&'a str> {
    match &stand.position {
        Position::Machine(m) => env.machines.get(m).and_then(|m| m.addresses.keys().next()).map(String::as_str),
        Position::Networks => env.networks.keys().next().map(String::as_str),
    }
}

/// The private endpoint of the service ECS Exec talks through, when checks stand on a network
/// without internet: in that network's subnet, open to the environment's networks on HTTPS. Its
/// name resolves to it in the whole VPC, so every task talks through it.
pub(super) fn endpoint(env: &Environment, stands: &[Stand]) -> Vec<Block> {
    let offline = |net: &&str| env.networks.get(*net).is_some_and(|n| !n.internet);
    let Some(net) = stands.iter().filter_map(|s| network_of(env, s)).find(offline) else {
        return Vec::new();
    };
    let group = ResourceRef::new("aws_security_group", "isoloom_exec");
    let peers = list(env.networks.values().map(|p| string(p.cidr.to_string())));
    let service = Template::text("com.amazonaws.").with_expr(reference("var.region")).with_text(".ssmmessages");
    vec![
        group
            .block()
            .add_attribute(("name", crate::cloud::instance::name_with("-exec")))
            .add_attribute(("vpc_id", env_resource("aws_vpc").attr("id")))
            .add_block(ingress("sessions of the checks", (443, 443), "tcp", peers))
            .build(),
        exec_endpoint()
            .block()
            .add_attribute(("vpc_id", env_resource("aws_vpc").attr("id")))
            .add_attribute(("service_name", service.into_expression()))
            .add_attribute(("vpc_endpoint_type", string("Interface")))
            .add_attribute(("subnet_ids", list([network::subnet(net).attr("id")])))
            .add_attribute(("security_group_ids", list([group.attr("id")])))
            .add_attribute(("private_dns_enabled", boolean(true)))
            .add_attribute(("tags", named("-exec")))
            .build(),
    ]
}

/// The endpoint of [`endpoint`].
fn exec_endpoint() -> ResourceRef {
    ResourceRef::new("aws_vpc_endpoint", "isoloom_exec")
}

/// What the seal waits for besides the machines' services: the checks' own task (its image
/// pulled) and the endpoint.
pub(super) fn before_seal(env: &Environment, stands: &[Stand]) -> Vec<Expression> {
    let mut out = Vec::new();
    if own(stands).is_some() {
        out.push(own_service().whole());
    }
    if !endpoint(env, stands).is_empty() {
        out.push(exec_endpoint().whole());
    }
    out
}

/// The command that runs `inside` in `container` of `service`'s task, through ECS Exec.
fn command(service: &str, container: &str, inside: &str) -> Expression {
    let cluster = || env_resource("aws_ecs_cluster").attr("name");
    Template::text("aws ecs execute-command --region ")
        .with_expr(reference("var.region"))
        .with_text(" --cluster ")
        .with_expr(cluster())
        .with_text(" --task \"$(aws ecs list-tasks --region ")
        .with_expr(reference("var.region"))
        .with_text(" --cluster ")
        .with_expr(cluster())
        .with_text(format!(
            " --service-name {service} --query 'taskArns[0]' --output text)\" --container {container} --interactive --command \"{inside}\""
        ))
        .into_expression()
}

/// The `checks` output: each runner with the container it runs in and the command that runs it
/// (the AWS command line with its Session Manager plugin). `None` without checks.
pub(super) fn output_block(containers: &[Container], stands: &[Stand]) -> Option<Block> {
    let mut entries = Vec::new();
    for stand in stands {
        let machine = containers.iter().find(|c| stand.on(c.name)).map(|c| c.name);
        let service = machine.unwrap_or(OWN);
        let entry = |container: &str, script: &str, inside: &str| {
            object([
                ("position", string(stand.position.id())),
                ("service", string(service)),
                ("container", string(container)),
                ("script", string(script)),
                ("command", command(service, container, inside)),
            ])
        };
        if let Some(runner) = &stand.runner {
            entries.push(entry(CHECK_CONTAINER, runner, &format!("sh {RUNNER}")));
        }
        if let (Some(exec), Some(machine)) = (&stand.exec, machine) {
            entries.push(entry(machine, exec, &format!("{PROBE_DIR}/busybox sh {PROBE_DIR}/{EXEC_FILE}")));
        }
    }
    (!entries.is_empty()).then(|| output("checks", list(entries)))
}
