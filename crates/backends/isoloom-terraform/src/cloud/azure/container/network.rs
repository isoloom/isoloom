//! The resource group, the network, the Container Apps environment on it, and the seal.

use isoloom_plan::Environment;

use super::app;
use crate::cloud::container::Container;
use crate::hcl_builder::{Block, Expression, Module, boolean, list, number, reference, string};
use crate::module::{ResourceRef, ident};

/// The environment the apps run in.
pub(super) fn environment() -> ResourceRef {
    ResourceRef::new("azurerm_container_app_environment", "env")
}

/// The network's subnet.
fn subnet(net: &str) -> ResourceRef {
    ResourceRef::new("azurerm_subnet", &ident(net))
}

/// A resource in the resource group, at the region, with the tags.
fn placed(kind: &'static str, name: &str, cloud_name: Expression) -> crate::hcl_builder::BlockBuilder {
    ResourceRef::new(kind, name)
        .block()
        .add_attribute(("name", cloud_name))
        .add_attribute(("resource_group_name", reference("azurerm_resource_group.env.name")))
        .add_attribute(("location", reference("var.region")))
        .add_attribute(("tags", reference("local.tags")))
}

/// The resource group, the network (one: [`super::limits`] refuses more) as a virtual network
/// and a subnet with its exact range, given to Container Apps, and the environment on it:
/// reached outside when a machine publishes a port (`published`), else on the network only.
pub(super) fn blocks(env: &Environment, module: &mut Module, published: bool) {
    module.block(
        ResourceRef::new("azurerm_resource_group", "env")
            .block()
            .add_attribute(("name", reference("local.name")))
            .add_attribute(("location", reference("var.region")))
            .add_attribute(("tags", reference("local.tags")))
            .build(),
    );
    let Some((net, p)) = env.networks.iter().next() else { return };
    let cidr = p.cidr.to_string();
    module.commented(
        "The environment's network: a virtual network and a subnet with its exact range, given to Container Apps.",
        placed("azurerm_virtual_network", "env", reference("local.name"))
            .add_attribute(("address_space", list([string(cidr.as_str())])))
            .build(),
    );
    let delegation = Block::builder("delegation")
        .add_attribute(("name", string("container-apps")))
        .add_block(
            Block::builder("service_delegation")
                .add_attribute(("name", string("Microsoft.App/environments")))
                .add_attribute(("actions", list([string("Microsoft.Network/virtualNetworks/subnets/join/action")])))
                .build(),
        )
        .build();
    module.block(
        subnet(net)
            .block()
            .add_attribute(("name", string(net.as_str())))
            .add_attribute(("resource_group_name", reference("azurerm_resource_group.env.name")))
            .add_attribute(("virtual_network_name", reference("azurerm_virtual_network.env.name")))
            .add_attribute(("address_prefixes", list([string(cidr.as_str())])))
            .add_block(delegation)
            .build(),
    );
    module.commented(
        "The Container Apps environment on the subnet: the apps reach each other by name through its ingress.",
        placed("azurerm_container_app_environment", "env", reference("local.name"))
            .add_attribute(("infrastructure_subnet_id", subnet(net).attr("id")))
            .add_attribute(("internal_load_balancer_enabled", boolean(!published)))
            .add_block(
                Block::builder("workload_profile")
                    .add_attribute(("name", string(app::PROFILE)))
                    .add_attribute(("workload_profile_type", string(app::PROFILE)))
                    .build(),
            )
            .build(),
    );
}

/// A security rule: `way` is its direction and its access, `to` its ports and where they go.
fn rule(name: &str, priority: u64, way: (&str, &str), to: (&str, Expression), from: Expression) -> Block {
    let (direction, access) = way;
    let (ports, destination) = to;
    Block::builder("security_rule")
        .add_attribute(("name", string(name)))
        .add_attribute(("priority", number(priority)))
        .add_attribute(("direction", string(direction)))
        .add_attribute(("access", string(access)))
        .add_attribute(("protocol", string(if ports == "*" { "*" } else { "Tcp" })))
        .add_attribute(("source_port_range", string("*")))
        .add_attribute(("destination_port_range", string(ports)))
        .add_attribute(("source_address_prefix", from))
        .add_attribute(("destination_address_prefix", destination))
        .build()
}

/// The seal, when the network has no internet: a security group on its subnet, associated once
/// every app is made (each pulled its images first), denying the internet out. What Container
/// Apps itself needs stays open (its registry and its front door, on HTTPS), and the published
/// ports from `allowed_cidr`. An app that restarts after the seal can't pull its image again.
/// `more` is what else must be there first (the checks' own app).
pub(super) fn sealed(env: &Environment, containers: &[Container], more: Vec<Expression>) -> Vec<Block> {
    let Some((net, p)) = env.networks.iter().next() else { return Vec::new() };
    if p.internet || containers.is_empty() {
        return Vec::new();
    }
    let any = || string("*");
    let mut group = placed("azurerm_network_security_group", "sealed", crate::cloud::instance::name_with("-sealed"))
        .add_block(rule(
            "network",
            100,
            ("Outbound", "Allow"),
            ("*", string("VirtualNetwork")),
            string("VirtualNetwork"),
        ))
        .add_block(rule(
            "registry",
            110,
            ("Outbound", "Allow"),
            ("443", string("MicrosoftContainerRegistry")),
            string("VirtualNetwork"),
        ))
        .add_block(rule(
            "front-door",
            120,
            ("Outbound", "Allow"),
            ("443", string("AzureFrontDoor.FirstParty")),
            string("VirtualNetwork"),
        ))
        .add_block(rule("no-internet", 4000, ("Outbound", "Deny"), ("*", string("Internet")), any()));
    let published: Vec<u16> = containers.iter().flat_map(|c| c.plan.ports.iter().map(|published| published.port)).collect();
    for (i, port) in published.iter().enumerate() {
        let priority = 200 + u64::try_from(i).unwrap_or(0);
        let name = format!("published-{port}");
        group = group.add_block(rule(
            &name,
            priority,
            ("Inbound", "Allow"),
            (&port.to_string(), string("VirtualNetwork")),
            reference("var.allowed_cidr"),
        ));
    }
    let after = containers.iter().map(|c| app::of(c.name).whole()).chain(more);
    vec![
        group.build(),
        ResourceRef::new("azurerm_subnet_network_security_group_association", "sealed")
            .block()
            .add_attribute(("subnet_id", subnet(net).attr("id")))
            .add_attribute((
                "network_security_group_id",
                ResourceRef::new("azurerm_network_security_group", "sealed").attr("id"),
            ))
            .add_attribute(("depends_on", list(after)))
            .build(),
    ]
}
