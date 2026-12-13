//! The router, as on Proxmox: an Ubuntu VM on the host's port group (DHCP) and on every network
//! at its router address, forwarding between networks with the `reach` rules and to the
//! internet (the same ruleset), and keeping the sealed one beside it from its first boot. VMware
//! Tools reports its uplink address: the published ports are reached there, and Terraform and the
//! runner reach the machines through it. Once the machines are set up, the module's seal
//! applies the sealed ruleset over SSH, which closes the internet to the `internet: false`
//! networks (`crate::server::router`).

use crate::hcl_builder::{BinaryOperator, Block, Module, Template, binary, call, list, not, reference, string};
use isoloom_plan::Environment;
use isoloom_spec::model::Target;

use super::SERVICE_OS;
use super::guest::Guest;
use super::machines::port_group;
use crate::module::ident;
use crate::server::guest::{Guest as HostVm, router_nics};
use crate::server::router::Platform;

/// How long the provider waits for the router's uplink address.
const ADDRESS_WAIT_SECS: u64 = 600;

/// The router's VM.
pub(super) fn blocks(env: &Environment, module: &mut Module) {
    let config = crate::server::router::cloud_config(env, Platform::default());
    let nics = router_nics(env, reference("var.uplink_port_group"), port_group);
    let port_groups = env.networks.keys().map(|n| reference(&format!("esxi_portgroup.{}", ident(n)))).collect();
    let guest = Guest {
        vm: HostVm::router(SERVICE_OS, nics, config.document(), ADDRESS_WAIT_SECS, port_groups),
        guestos: None,
        disks: Vec::new(),
        windows: false,
        lifecycle: Some(uplink_checked(env)),
    };
    let sealed = if crate::seal::any(env) {
        " The module's seal (isoloom_seal) closes the internet to the internet: false networks once the machines are set up."
    } else {
        ""
    };
    module.commented(
        &format!("The router: forwards between networks with the reach rules, and to the internet.{sealed} VMware Tools reports its uplink address."),
        guest.block(&env.name),
    );
}

/// The `lifecycle` block failing the apply when the router reports no uplink address: with no
/// DHCP on the uplink port group, VMware Tools reports one of its environment addresses instead.
fn uplink_checked(env: &Environment) -> Block {
    let own = list(env.networks.keys().map(|n| string(env.block(n).router().to_string())));
    let ip = || reference("self.ip_address");
    let condition = binary(
        binary(ip(), BinaryOperator::NotEq, string("")),
        BinaryOperator::And,
        not(call("contains", [own, ip()])),
    );
    let message = Template::text("The router got no address on its uplink port group `")
        .with_expr(reference("var.uplink_port_group"))
        .with_text("`: it has no DHCP (VMware Tools then reports one of the environment's addresses). Give it an uplink with DHCP and internet (`uplink_port_group`; on a nested ESXi, promiscuous mode on).");
    crate::server::router::postcondition(condition, message)
}

/// The outputs: the server router's, from its uplink address.
pub(super) fn outputs(env: &Environment, module: &mut Module) {
    module.block(
        Block::builder("locals")
            .add_attribute(("router_address", reference("esxi_guest.isoloom_router.ip_address")))
            .build(),
    );
    crate::server::router::outputs(env, Target::Esxi, module);
}
