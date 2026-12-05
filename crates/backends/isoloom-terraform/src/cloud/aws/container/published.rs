//! The published ports: one Network Load Balancer in a subnet of its own, a listener and a
//! target group per port, open to `allowed_cidr` alone.

use isoloom_plan::PublishedPort;
use isoloom_spec::model::Protocol;

use super::{env_resource, named, network, port_ident};
use crate::cloud::aws::{egress, ingress};
use crate::cloud::container::Container;
use crate::hcl_builder::{Block, list, number, reference, string};
use crate::module::ResourceRef;

/// Whether a machine publishes a port.
pub(super) fn any(containers: &[Container]) -> bool {
    containers.iter().any(|c| !c.plan.ports.is_empty())
}

/// The load balancer's security group.
pub(super) fn edge_group() -> ResourceRef {
    ResourceRef::new("aws_security_group", "isoloom_edge")
}

/// The target group of machine `name`'s published port `p`.
pub(super) fn target_group(name: &str, p: &PublishedPort) -> ResourceRef {
    ResourceRef::new("aws_lb_target_group", &port_ident(name, &p.name))
}

/// The listener of machine `name`'s published port `p`.
pub(super) fn listener(name: &str, p: &PublishedPort) -> ResourceRef {
    ResourceRef::new("aws_lb_listener", &port_ident(name, &p.name))
}

/// The TCP port a machine's health is checked on by the load balancer, for a published port
/// that isn't TCP: a load balancer has no UDP health check, so it asks the machine's first TCP
/// port. `None` when the machine has none ([`super::limits`] refuses it).
pub(super) fn health_port(c: &Container) -> Option<u16> {
    c.spec.ports.iter().find(|p| p.protocol.is_tcp()).map(|p| p.port)
}

/// [`health_port`], when the machine publishes a UDP port and doesn't publish that TCP port
/// too: the one port its security group opens to the load balancer besides the published ones.
pub(super) fn health_port_beside(c: &Container) -> Option<u16> {
    let udp = c.plan.ports.iter().any(|p| p.protocol == Protocol::Udp);
    let port = health_port(c).filter(|_| udp)?;
    let published = c.plan.ports.iter().any(|p| p.protocol.is_tcp() && p.port == port);
    (!published).then_some(port)
}

/// A machine's target groups and listeners, one of each per published port: the listener on the
/// port asked for, the group on the machine's own.
pub(super) fn of_machine(c: &Container) -> Vec<Block> {
    let mut out = Vec::new();
    for p in &c.plan.ports {
        let protocol = p.protocol.id().to_uppercase();
        let mut health = Block::builder("health_check").add_attribute(("protocol", string("TCP")));
        if p.protocol == Protocol::Udp
            && let Some(port) = health_port(c)
        {
            health = health.add_attribute(("port", string(port.to_string())));
        }
        out.push(
            target_group(c.name, p)
                .block()
                .add_attribute(("port", number(u64::from(p.port))))
                .add_attribute(("protocol", string(protocol.as_str())))
                // A task is reached at its address: it has no instance to register.
                .add_attribute(("target_type", string("ip")))
                .add_attribute(("vpc_id", env_resource("aws_vpc").attr("id")))
                .add_attribute(("deregistration_delay", number(0)))
                .add_block(health.build())
                .build(),
        );
        out.push(
            listener(c.name, p)
                .block()
                .add_attribute(("load_balancer_arn", env_resource("aws_lb").attr("arn")))
                .add_attribute(("port", number(u64::from(p.publish))))
                .add_attribute(("protocol", string(protocol.as_str())))
                .add_block(
                    Block::builder("default_action")
                        .add_attribute(("type", string("forward")))
                        .add_attribute(("target_group_arn", target_group(c.name, p).attr("arn")))
                        .build(),
                )
                .build(),
        );
    }
    out
}

/// The load balancer and its security group, when a machine publishes a port: every published
/// port from `allowed_cidr`, everything out (to the tasks).
pub(super) fn load_balancer(containers: &[Container]) -> Vec<Block> {
    if !any(containers) {
        return Vec::new();
    }
    let mut group = edge_group()
        .block()
        .add_attribute(("name", crate::cloud::instance::name_with("-published")))
        .add_attribute(("vpc_id", env_resource("aws_vpc").attr("id")));
    for c in containers {
        for p in &c.plan.ports {
            let what = format!("published {}/{}", c.name, p.name);
            group = group.add_block(ingress(&what, (p.publish, p.publish), p.protocol.id(), list([reference("var.allowed_cidr")])));
        }
    }
    vec![
        group.add_block(egress()).build(),
        env_resource("aws_lb")
            .block()
            .add_attribute(("load_balancer_type", string("network")))
            .add_attribute(("subnets", list([network::edge_subnet().attr("id")])))
            .add_attribute(("security_groups", list([edge_group().attr("id")])))
            .add_attribute(("tags", named("")))
            .add_attribute(("depends_on", list([env_resource("aws_internet_gateway").whole()])))
            .build(),
    ]
}
