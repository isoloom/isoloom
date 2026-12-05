//! The VPC, its subnets, the names, each machine's security group, and the seal.

use isoloom_plan::Environment;

use super::{env_resource, named, of_machine, published};
use crate::cloud::aws::{egress, first_zone, ingress, route_out};
use crate::cloud::container::Container;
use crate::cloud::vm::reach;
use crate::hcl_builder::{Block, Expression, Module, boolean, list, number, reference, string};
use crate::module::ResourceRef;

/// The load balancer's subnet: a block of its own outside every private range, where the
/// environment's networks are (AWS adds a block of 100.64.0.0/10 to a VPC of any private range).
pub(super) const EDGE: &str = "100.64.0.0/28";

/// The name of the load balancer's subnet among the module's resources: under Isoloom's own
/// prefix, which no network takes.
const EDGE_NAME: &str = "isoloom_edge";

/// Network `net`'s subnet.
pub(super) fn subnet(net: &str) -> ResourceRef {
    ResourceRef::new("aws_subnet", net)
}

/// The load balancer's subnet.
pub(super) fn edge_subnet() -> ResourceRef {
    ResourceRef::new("aws_subnet", EDGE_NAME)
}

/// Network `net`'s subnet's place in the route table.
pub(super) fn route_association(net: &str) -> ResourceRef {
    ResourceRef::new("aws_route_table_association", net)
}

/// A block added to the VPC: network `net`'s, or the load balancer's.
fn cidr_association(net: &str) -> ResourceRef {
    ResourceRef::new("aws_vpc_ipv4_cidr_block_association", net)
}

/// The domain the machines' names are registered under, which the VPC searches.
pub(super) fn domain(env: &Environment) -> String {
    crate::cloud::container::domain(env)
}

/// The networks: one VPC, a subnet per network with its exact range (the first network's block
/// is the VPC's, the others are added to it), the load balancer's subnet when a machine
/// publishes a port (`edge`), a route to the internet, and the names.
pub(super) fn blocks(env: &Environment, module: &mut Module, edge: bool) {
    let nets: Vec<(&String, String)> = env.networks.iter().map(|(n, p)| (n, p.cidr.to_string())).collect();
    let Some((_, first)) = nets.first() else { return };
    let vpc = env_resource("aws_vpc");
    module.commented(
        "The environment's networks: one VPC, a subnet per network with its exact range.",
        vpc.block()
            .add_attribute(("cidr_block", string(first.as_str())))
            // A private namespace answers only in a VPC that has both.
            .add_attribute(("enable_dns_support", boolean(true)))
            .add_attribute(("enable_dns_hostnames", boolean(true)))
            .add_attribute(("tags", named("")))
            .build(),
    );
    let added = nets.iter().skip(1).map(|(n, c)| (n.as_str(), c.as_str()));
    for (net, cidr) in added.chain(edge.then_some((EDGE_NAME, EDGE))) {
        module.block(
            cidr_association(net)
                .block()
                .add_attribute(("vpc_id", vpc.attr("id")))
                .add_attribute(("cidr_block", string(cidr)))
                .build(),
        );
    }
    module.block(env_resource("aws_internet_gateway").block().add_attribute(("vpc_id", vpc.attr("id"))).build());
    module.block(
        env_resource("aws_route_table")
            .block()
            .add_attribute(("vpc_id", vpc.attr("id")))
            .add_block(route_out())
            .build(),
    );
    for (i, (net, cidr)) in nets.iter().enumerate() {
        module.blocks(subnet_blocks(net, cidr, i > 0));
    }
    if edge {
        module.blocks(subnet_blocks(EDGE_NAME, EDGE, true));
    }
    names(env, module);
}

/// A subnet (after its block joins the VPC, unless it is the VPC's own) and its place in the
/// route table.
fn subnet_blocks(net: &str, cidr: &str, added: bool) -> [Block; 2] {
    let mut s = subnet(net)
        .block()
        .add_attribute(("vpc_id", env_resource("aws_vpc").attr("id")))
        .add_attribute(("cidr_block", string(cidr)))
        .add_attribute(("availability_zone", first_zone()))
        .add_attribute(("tags", named(&format!("-{net}"))));
    if added {
        s = s.add_attribute(("depends_on", list([cidr_association(net).whole()])));
    }
    [
        s.build(),
        route_association(net)
            .block()
            .add_attribute(("subnet_id", subnet(net).attr("id")))
            .add_attribute(("route_table_id", env_resource("aws_route_table").attr("id")))
            .build(),
    ]
}

/// The names: a Cloud Map private namespace each service registers its machine in, and the
/// VPC's DHCP options, which make that namespace the domain a task searches, so a machine's bare
/// name resolves.
fn names(env: &Environment, module: &mut Module) {
    let domain = domain(env);
    let vpc = env_resource("aws_vpc");
    module.commented(
        "The machines' names: registered in a private namespace, which the VPC's tasks search.",
        env_resource("aws_service_discovery_private_dns_namespace")
            .block()
            .add_attribute(("name", string(domain.as_str())))
            .add_attribute(("vpc", vpc.attr("id")))
            .build(),
    );
    module.block(
        env_resource("aws_vpc_dhcp_options")
            .block()
            .add_attribute(("domain_name", string(domain.as_str())))
            .add_attribute(("domain_name_servers", list([string("AmazonProvidedDNS")])))
            .add_attribute(("tags", named("")))
            .build(),
    );
    module.block(
        env_resource("aws_vpc_dhcp_options_association")
            .block()
            .add_attribute(("vpc_id", vpc.attr("id")))
            .add_attribute(("dhcp_options_id", env_resource("aws_vpc_dhcp_options").attr("id")))
            .build(),
    );
}

/// An `ingress` rule from the members of security group `from`, on the ports `from_port` to
/// `to_port`.
fn ingress_from_group(description: &str, port: u16, protocol: &str, from: Expression) -> Block {
    Block::builder("ingress")
        .add_attribute(("description", string(description)))
        .add_attribute(("from_port", number(u64::from(port))))
        .add_attribute(("to_port", number(u64::from(port))))
        .add_attribute(("protocol", string(protocol)))
        .add_attribute(("security_groups", list([from])))
        .build()
}

/// Who may reach a machine: its own network, the networks `reach` opens to it (on their ports,
/// TCP and UDP), and the load balancer on what it publishes (and on the port its health is
/// checked on).
pub(super) fn security_group(env: &Environment, c: &Container) -> Block {
    let mut b = of_machine("aws_security_group", c.name)
        .block()
        .add_attribute(("name", crate::cloud::instance::name_with(&format!("-{}", c.name))))
        .add_attribute(("vpc_id", env_resource("aws_vpc").attr("id")));
    for (n, p) in reach::own(env, c.spec) {
        b = b.add_block(ingress(&format!("its network ({n})"), (0, 0), "-1", list([string(p.cidr.to_string())])));
    }
    b = crate::cloud::aws::reached(env, c.spec, b);
    let edge = || published::edge_group().attr("id");
    for p in &c.plan.ports {
        b = b.add_block(ingress_from_group("published", p.port, p.protocol.id(), edge()));
    }
    if let Some(port) = published::health_port_beside(c) {
        b = b.add_block(ingress_from_group("health check of the load balancer", port, "tcp", edge()));
    }
    b.add_block(egress()).build()
}

/// Whether network `net` has no internet.
fn closed(env: &Environment, net: &str) -> bool {
    env.networks.get(net).is_some_and(|p| !p.internet)
}

/// The seal, when a network with a machine has no internet: a network ACL on those networks'
/// subnets, made once every service is steady, letting traffic in from and out to the
/// environment's networks, the load balancer's subnet and `allowed_cidr` alone (an ACL is
/// stateless: published UDP comes from the caller's own address, and its replies go back there;
/// each machine's security group still decides what comes in). Until it is made, the subnets
/// have the VPC's default ACL, open both ways: each task pulls its image through it. A task
/// that restarts after the seal can't pull its image again. The VPC's resolver isn't filtered
/// by an ACL. `more` is what else must be there first (the checks' own task, their endpoint).
pub(super) fn sealed(env: &Environment, containers: &[Container], more: Vec<Expression>) -> Option<Block> {
    let used = |net: &&String| containers.iter().any(|c| c.plan.addresses.contains_key(net.as_str()));
    let closed: Vec<&String> = env.networks.keys().filter(|n| closed(env, n)).filter(used).collect();
    if closed.is_empty() {
        return None;
    }
    let mut peers: Vec<Expression> = env.networks.values().map(|p| string(p.cidr.to_string())).collect();
    if published::any(containers) {
        peers.push(string(EDGE));
        peers.push(reference("var.allowed_cidr"));
    }
    let mut b = ResourceRef::new("aws_network_acl", "sealed")
        .block()
        .add_attribute(("vpc_id", env_resource("aws_vpc").attr("id")))
        .add_attribute(("subnet_ids", list(closed.iter().map(|n| subnet(n).attr("id")))));
    b = crate::cloud::aws::between(b, &peers);
    let services = containers.iter().map(|c| of_machine("aws_ecs_service", c.name).whole()).chain(more);
    Some(
        b.add_attribute(("tags", named("-sealed")))
            .add_attribute(("depends_on", list(services)))
            .build(),
    )
}
