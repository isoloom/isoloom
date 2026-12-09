//! The machines and the controller: each a VM on its networks, the router its gateway, set up by
//! Terraform over SSH through the router with the VM core's transports (its steps from the
//! plan) once the host has started it; the controller runs the playbooks once every machine is
//! set up.

use crate::hcl_builder::{Expression, Module, reference, string};
use isoloom_plan::{Environment, Join, MachinePlan, OutsideAddress, Vm};

use super::SERVICE_OS;
use super::guest::{Guest, GuestDns, Nic};
use crate::machine::Remote;
use crate::machine::cloud_init::CloudConfig;
use crate::machine::controller::{self, Ssh};
use crate::machine::linux;
use crate::module::ident;
use crate::server::router::is_default_gateway;

/// The controller's place among the VMs (after the router; the machines follow).
const CONTROLLER_INDEX: u64 = 1;

/// What Terraform's connections go through: the router's uplink address.
fn bastion() -> Expression {
    reference("local.router_address")
}

/// The prefix length of a network's range.
fn len(env: &Environment, net: &str) -> u8 {
    env.block(net).prefix()
}

/// An interface on network `net` at `address`: its MTU, and the default route through the
/// router at `gateway`.
pub(super) fn nic(env: &Environment, net: &str, address: String, gateway: bool) -> Nic {
    let mut nic = Nic::at(super::networks::uuid(net), Some(address));
    nic.gateway = gateway.then(|| env.block(net).router().to_string());
    nic.mtu = env.networks.get(net).and_then(|n| n.mtu);
    nic
}

/// The machine's interfaces: one per network (the router its default route on the first), then
/// one per outside network (an existing network of the host).
fn nics(env: &Environment, mp: &MachinePlan) -> Vec<Nic> {
    let routed = is_default_gateway(env, mp);
    let mut out: Vec<Nic> = mp
        .addresses
        .iter()
        .enumerate()
        .map(|(n, (net, addr))| nic(env, net, format!("{addr}/{}", len(env, net)), n == 0 && routed))
        .collect();
    out.extend(mp.outside.iter().filter_map(|(net, address)| {
        let n = env.outside.get(net)?;
        let Join::Existing(_) = &n.join else { return None };
        let address = match address {
            OutsideAddress::Fixed(ip) => Some(format!("{ip}/{}", n.cidr.prefix())),
            OutsideAddress::Dhcp => None,
        };
        let mut nic = Nic::at(super::networks::uuid(net), address);
        nic.dhcp_routes = false;
        Some(nic)
    }));
    out
}

/// The machines, each set up through the router, then the controller, then the seal.
pub(super) fn guests(env: &Environment, module: &mut Module) {
    for (i, vm) in (0..).zip(env.vms()) {
        machine(env, vm, i, module);
    }
    if controller::needed(env) {
        controller(env, module);
    }
    // Terraform sets each machine and the controller up itself: the seal comes after.
    let mut set_up: Vec<Expression> = env.vms().map(|vm| reference(&format!("terraform_data.{}", ident(vm.name)))).collect();
    if controller::needed(env) {
        set_up.push(reference("terraform_data.isoloom_controller"));
    }
    module.blocks(crate::server::router::seal(env, reference("xenserver_vm.isoloom_router.uuid"), set_up, false));
}

/// Machine `name` (the `i`th VM): its disks, its VM, its start and its set-up.
fn machine(env: &Environment, Vm { name, plan: mp, os }: Vm<'_>, i: u64, module: &mut Module) {
    let id = ident(name);
    let dns = crate::server::dns_of(env, name);
    let mut config = CloudConfig::new(name, reference("local.users"));
    // The secrets' values, root's alone, for the set-up over SSH to put in place.
    if let Some(content) = crate::module::inputs::secrets_file(mp) {
        config.files.push(crate::machine::cloud_init::file(
            crate::machine::cloud_init::WRITTEN_SECRETS,
            Some("0600"),
            content,
        ));
    }
    let guest = Guest {
        id: id.clone(),
        name: name.to_owned(),
        index: CONTROLLER_INDEX + 1 + i,
        os: os.to_owned(),
        size: mp.size(),
        nics: nics(env, mp),
        // Its own domain, else the private zone's (`dns.private`), whose names its hosts file
        // carries: XCP-ng has no DNS of its own to serve them.
        dns: GuestDns {
            servers: crate::server::resolvers(env, Some(name)),
            search: dns
                .and_then(|d| d.domain.clone())
                .or_else(|| env.private_dns.as_ref().map(|z| z.domain.clone())),
        },
        user_data: config.document(),
        wait_for_address: None,
        depends_on: vec![reference("xenserver_vm.isoloom_router")],
        firmware: super::boot::firmware(mp),
    };
    guest.blocks(&env.name, &format!("Machine `{name}`."), module);
    let Some(address) = mp.addresses.values().next() else {
        return;
    };
    let mut setup = linux::provisioner(linux::Machine {
        remote: Remote {
            env,
            name,
            plan: mp,
            replace_on: reference(&format!("xenserver_vm.{id}.uuid")),
            host: string(address.to_string()),
        },
        user: crate::machine::USER.to_owned(),
    });
    setup.depends_on.push(reference(&format!("terraform_data.{id}_start")));
    module.commented(
        "Its set-up: its steps from the plan, over SSH through the router.",
        setup.via(bastion()).block(),
    );
}

/// The controller: on every network at the controller address, then its playbooks over SSH
/// through the router once every machine is set up.
fn controller(env: &Environment, module: &mut Module) {
    let nics: Vec<Nic> = controller::addresses(env)
        .iter()
        .enumerate()
        .map(|(n, (net, at))| nic(env, net, format!("{at}/{}", len(env, net)), n == 0))
        .collect();
    let Some(host) = nics.first().and_then(|n| n.addresses.first()?.split('/').next().map(str::to_owned)) else {
        return;
    };
    let guest = Guest {
        id: "isoloom_controller".to_owned(),
        name: controller::NAME.to_owned(),
        index: CONTROLLER_INDEX,
        os: SERVICE_OS.to_owned(),
        size: controller::size(env),
        nics,
        dns: GuestDns {
            servers: crate::server::resolvers(env, None),
            search: None,
        },
        user_data: CloudConfig::new(controller::NAME, reference("local.users")).document(),
        wait_for_address: None,
        depends_on: vec![reference("xenserver_vm.isoloom_router")],
        firmware: None,
    };
    guest.blocks(
        &env.name,
        "The controller: runs the environment's playbooks once every machine is set up.",
        module,
    );
    let ssh = Ssh {
        env,
        replace_on: reference("xenserver_vm.isoloom_controller.uuid"),
        host: string(host),
        user: crate::machine::USER.to_owned(),
        at_boot: Vec::new(),
        inventory: controller::inventory_template(env, controller::server_access),
    };
    let mut setup = controller::provisioner_waiting(ssh, &controller::windows_waits(env));
    setup.depends_on = env.vms().map(|Vm { name: n, .. }| reference(&format!("terraform_data.{}", ident(n)))).collect();
    setup.depends_on.push(reference("terraform_data.isoloom_controller_start"));
    module.block(setup.via(bastion()).block());
}
