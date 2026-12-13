//! What the VMs of the ESXi and XCP-ng targets share, before each host writes its own: their
//! interfaces, each at a fixed MAC, and their resolvers; the router's, the controller's and each
//! machine's VM; the network configuration cloud-init reads (version 2, each interface matched
//! by its MAC); and the machines' and the controller's set-up over SSH through the router.

use crate::hcl_builder::{Expression, Module, boolean, list, number, object, reference, string};
use isoloom_plan::{Environment, MachinePlan, OutsideAddress, OutsideNetwork, Vm};
use isoloom_spec::net::IPV6_PREFIX;

use crate::machine::cloud_init::CloudConfig;
use crate::machine::controller::{self, Ssh};
use crate::machine::provisioner::Provisioner;
use crate::machine::{Remote, linux};
use crate::module::ident;
use crate::server::router::{self, NAME, is_default_gateway};

/// The router's place among the VMs (the controller is next, then the machines).
pub(crate) const ROUTER_INDEX: u64 = 0;

/// The controller's place among the VMs (after the router; the machines follow).
pub(crate) const CONTROLLER_INDEX: u64 = 1;

/// One network interface.
#[derive(Debug, Clone)]
pub(crate) struct Nic {
    /// The host's network it is on (a port group's name, a network's UUID).
    pub(crate) network: Expression,
    /// Its addresses with their prefix length (`10.0.0.10/24`), or DHCP when there is none.
    pub(crate) addresses: Vec<String>,
    /// The default route through this interface.
    pub(crate) gateway: Option<String>,
    /// The network's MTU, when it sets one.
    pub(crate) mtu: Option<u16>,
    /// With DHCP: whether the LAN's routes are taken (its default route among them).
    pub(crate) dhcp_routes: bool,
}

impl Nic {
    /// An interface on `network` at `address` (DHCP when `None`), with no route of its own and
    /// the default MTU.
    pub(crate) fn at(network: Expression, address: Option<String>) -> Nic {
        Nic {
            network,
            addresses: address.into_iter().collect(),
            gateway: None,
            mtu: None,
            dhcp_routes: true,
        }
    }
}

/// A guest's resolvers and search domain, on its first interface.
#[derive(Debug, Clone, Default)]
pub(crate) struct GuestDns {
    /// The resolvers it asks.
    pub(crate) servers: Vec<String>,
    /// Its search domain, when it has one.
    pub(crate) search: Option<String>,
}

/// A VM, as both hosts write it.
#[derive(Debug, Clone)]
pub(crate) struct Guest {
    /// Its resource name.
    pub(crate) id: String,
    /// Its name on the host, after `iso<slot>-`, and its host name.
    pub(crate) name: String,
    /// Its position among the environment's VMs: the fifth byte of its MACs.
    pub(crate) index: u64,
    /// Its OS (the key of its image in `images`).
    pub(crate) os: String,
    /// Its CPUs, memory and disk.
    pub(crate) size: isoloom_spec::MachineSize,
    /// Its interfaces, in order.
    pub(crate) nics: Vec<Nic>,
    /// Its resolvers and search domain, on its first interface.
    pub(crate) dns: GuestDns,
    /// Its user data: a `#cloud-config` document, or a cloudbase-init script on Windows.
    pub(crate) user_data: Expression,
    /// How long the provider waits for the address it reports (the router's), when it should.
    pub(crate) wait_for_address: Option<u64>,
    /// What it waits for.
    pub(crate) depends_on: Vec<Expression>,
    /// Its firmware, in the host's words, when the machine sets it.
    pub(crate) firmware: Option<&'static str>,
}

/// What Terraform's connections go through: the router's uplink address.
pub(crate) fn bastion() -> Expression {
    reference("local.router_address")
}

/// The prefix length of a network's range.
fn len(env: &Environment, net: &str) -> u8 {
    env.block(net).prefix()
}

/// An interface on network `net` (`network`, the host's) at `address`: its MTU, and the default
/// route through the router at `gateway`.
fn nic(env: &Environment, net: &str, network: Expression, address: String, gateway: bool) -> Nic {
    let mut nic = Nic::at(network, Some(address));
    nic.gateway = gateway.then(|| env.block(net).router().to_string());
    nic.mtu = env.networks.get(net).and_then(|n| n.mtu);
    nic
}

/// A machine's interfaces on the environment's networks (`network` the host's for each): one per
/// network, the router its default route on the first unless a bridged LAN's DHCP gives it.
pub(crate) fn nics(env: &Environment, mp: &MachinePlan, network: fn(&str) -> Expression) -> Vec<Nic> {
    let routed = is_default_gateway(env, mp);
    mp.addresses
        .iter()
        .enumerate()
        .map(|(n, (net, addr))| nic(env, net, network(net), format!("{addr}/{}", len(env, net)), n == 0 && routed))
        .collect()
}

/// An interface's address on outside network `n`: `address` with the network's prefix length, or
/// DHCP (`None`).
pub(crate) fn outside_address(n: &OutsideNetwork, address: OutsideAddress) -> Option<String> {
    match address {
        OutsideAddress::Fixed(ip) => Some(format!("{ip}/{}", n.cidr.prefix())),
        OutsideAddress::Dhcp => None,
    }
}

/// The router's interfaces: on the host's own network (`uplink`, DHCP), then on every network
/// (`network` the host's for each) at its router address.
pub(crate) fn router_nics(env: &Environment, uplink: Expression, network: fn(&str) -> Expression) -> Vec<Nic> {
    let mut nics = vec![Nic::at(uplink, None)];
    nics.extend(env.networks.iter().map(|(net, plan)| {
        let len = plan.cidr.prefix();
        let mut nic = nic(env, net, network(net), format!("{}/{len}", env.block(net).router()), false);
        // An IPv6 network's router address too: the machines' IPv6 routes go through it.
        nic.addresses.extend(env.router6_on(net).map(|a| format!("{a}/{IPV6_PREFIX}")));
        nic
    }));
    nics
}

/// The controller's interfaces, on every network (`network` the host's for each) at the controller
/// address, the router its default route on the first; and the address Terraform reaches it at.
pub(crate) fn controller_nics(env: &Environment, network: fn(&str) -> Expression) -> Option<(Vec<Nic>, String)> {
    let nics: Vec<Nic> = controller::addresses(env)
        .iter()
        .enumerate()
        .map(|(n, (net, at))| nic(env, net, network(net), format!("{at}/{}", len(env, net)), n == 0))
        .collect();
    let host = nics.first().and_then(|n| n.addresses.first()?.split('/').next().map(str::to_owned))?;
    Some((nics, host))
}

/// A Linux machine's user data: its `#cloud-config`, with the `isoloom` user and its secrets'
/// values.
pub(crate) fn linux_user_data(name: &str, mp: &MachinePlan) -> Expression {
    let mut config = CloudConfig::new(name, reference("local.users"));
    // The secrets' values, root's alone, for the set-up over SSH to put in place.
    if let Some(content) = crate::module::inputs::secrets_file(mp) {
        config.files.push(crate::machine::cloud_init::file(
            crate::machine::cloud_init::WRITTEN_SECRETS,
            Some("0600"),
            content,
        ));
    }
    config.document()
}

impl Guest {
    /// The router's VM, of `os`, on `nics`: set up by `user_data`, the provider waiting `wait`
    /// seconds for the uplink address it reports, after `depends_on`.
    pub(crate) fn router(os: &str, nics: Vec<Nic>, user_data: Expression, wait: u64, depends_on: Vec<Expression>) -> Guest {
        Guest {
            id: "isoloom_router".to_owned(),
            name: NAME.to_owned(),
            index: ROUTER_INDEX,
            os: os.to_owned(),
            size: isoloom_spec::MachineSize {
                cpus: 1,
                memory_mb: 512,
                disk_gb: 10,
            },
            nics,
            dns: GuestDns::default(),
            user_data,
            wait_for_address: Some(wait),
            depends_on,
            firmware: None,
        }
    }

    /// The controller's VM, of `os`, on `nics`, after the router's (`router`).
    pub(crate) fn controller(env: &Environment, os: &str, nics: Vec<Nic>, router: Expression) -> Guest {
        Guest {
            id: "isoloom_controller".to_owned(),
            name: controller::NAME.to_owned(),
            index: CONTROLLER_INDEX,
            os: os.to_owned(),
            size: controller::size(env),
            nics,
            dns: GuestDns {
                servers: crate::server::resolvers(env, None),
                search: None,
            },
            user_data: CloudConfig::new(controller::NAME, reference("local.users")).document(),
            wait_for_address: None,
            depends_on: vec![router],
            firmware: None,
        }
    }

    /// Machine `vm`'s VM (the `i`th), on `nics`: set up by `user_data`, waiting for nothing, with
    /// its host's firmware.
    pub(crate) fn machine(env: &Environment, vm: Vm<'_>, i: u64, nics: Vec<Nic>, user_data: Expression) -> Guest {
        let Vm { name, plan: mp, os } = vm;
        let dns = crate::server::dns_of(env, name);
        Guest {
            id: ident(name),
            name: name.to_owned(),
            index: CONTROLLER_INDEX + 1 + i,
            os: os.to_owned(),
            size: mp.size(),
            nics,
            // Its own domain, else the private zone's (`dns.private`), whose names its hosts file
            // carries: the host has no DNS of its own to serve them.
            dns: GuestDns {
                servers: crate::server::resolvers(env, Some(name)),
                search: dns
                    .and_then(|d| d.domain.clone())
                    .or_else(|| env.private_dns.as_ref().map(|z| z.domain.clone())),
            },
            user_data,
            wait_for_address: None,
            depends_on: Vec::new(),
            firmware: None,
        }
    }

    /// Its network configuration (version 2): each interface's (`ethernet`), as `nic<i>`.
    pub(crate) fn network(&self, ethernet: impl Fn(u64, &Nic) -> Expression) -> Expression {
        let ethernets = (0..).zip(&self.nics).map(|(i, nic)| (format!("nic{i}"), ethernet(i, nic)));
        object([("version", number(2)), ("ethernets", object(ethernets))])
    }

    /// Interface `i`'s network configuration, after how it is found (`found`): its addresses (or
    /// DHCP), its default route (as `gateway4` when `gateway4`, the form cloudbase-init reads),
    /// its MTU, and the resolvers on the first.
    pub(crate) fn ethernet(&self, i: u64, nic: &Nic, found: Vec<(&'static str, Expression)>, gateway4: bool) -> Expression {
        let mut items = found;
        if nic.addresses.is_empty() {
            items.push(("dhcp4", boolean(true)));
            if !nic.dhcp_routes {
                items.push(("dhcp4-overrides", object([("use-routes", boolean(false))])));
            }
        } else {
            items.push(("addresses", list(nic.addresses.iter().map(|a| string(a.as_str())))));
        }
        match (&nic.gateway, gateway4) {
            (Some(g), true) => items.push(("gateway4", string(g.as_str()))),
            (Some(g), false) => {
                let route = object([("to", string("0.0.0.0/0")), ("via", string(g.as_str()))]);
                items.push(("routes", list([route])));
            }
            (None, _) => {}
        }
        if let Some(mtu) = nic.mtu {
            items.push(("mtu", number(mtu.into())));
        }
        if i == 0 && !self.dns.servers.is_empty() {
            let mut ns = vec![("addresses", list(self.dns.servers.iter().map(|s| string(s.as_str()))))];
            ns.extend(self.dns.search.as_ref().map(|d| ("search", list([string(d.as_str())]))));
            items.push(("nameservers", object(ns)));
        }
        object(items)
    }
}

/// The machines (`machine`, each the `i`th VM), then the controller (`controller`) when the
/// environment has one, then the seal at the router's VM (`router`) once Terraform has set each
/// Linux machine and the controller up.
pub(crate) fn guests(
    env: &Environment,
    module: &mut Module,
    machine: fn(&Environment, Vm<'_>, u64, &mut Module),
    controller: fn(&Environment, &mut Module),
    router: Expression,
) {
    for (i, vm) in (0..).zip(env.vms()) {
        machine(env, vm, i, module);
    }
    if controller::needed(env) {
        controller(env, module);
    }
    // Terraform sets each Linux machine and the controller up itself: the seal comes after.
    let mut set_up: Vec<Expression> = env
        .vms()
        .filter(|vm| !vm.plan.is_windows())
        .map(|vm| reference(&format!("terraform_data.{}", ident(vm.name))))
        .collect();
    if controller::needed(env) {
        set_up.push(reference("terraform_data.isoloom_controller"));
    }
    module.blocks(router::seal(env, router, set_up, false));
}

/// Linux machine `name`'s set-up over SSH at `address`, made again with its VM (`replace_on`): its
/// steps from the plan.
pub(crate) fn setup(env: &Environment, name: &str, mp: &MachinePlan, replace_on: Expression, address: String) -> Provisioner {
    linux::provisioner(linux::Machine {
        remote: Remote {
            env,
            name,
            plan: mp,
            replace_on,
            host: string(address),
        },
        user: crate::machine::USER.to_owned(),
    })
}

/// The controller's set-up over SSH at `host`, made again with its VM (`replace_on`): its
/// playbooks, once every Windows machine answers WinRM with its ready marker.
pub(crate) fn controller_setup(env: &Environment, replace_on: Expression, host: String) -> Provisioner {
    let ssh = Ssh {
        env,
        replace_on,
        host: string(host),
        user: crate::machine::USER.to_owned(),
        at_boot: Vec::new(),
        inventory: controller::inventory_template(env, controller::server_access),
    };
    controller::provisioner_waiting(ssh, &controller::windows_waits(env))
}
