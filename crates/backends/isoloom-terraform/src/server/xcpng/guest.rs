//! A VM of the environment (a machine, the router or the controller): its disk and its seed's (a
//! `xenserver_vdi` each), the host filling them (`host::fill`), the `xenserver_vm` with an
//! interface per network at a fixed MAC, then the host starting it (`host::start`), or, for the
//! router, the provider starting it and waiting for the uplink address it reports.
//!
//! Its seed is cloud-init's `NoCloud`: its name (`meta-data`), its network configuration (version
//! 2, each interface matched by its MAC: `network-config`) and its set-up (`user-data`).

use crate::hcl_builder::{Block, Expression, Module, boolean, call, list, number, object, reference, string};

use super::host;
use crate::module::resource;
use crate::server::slotted;

/// One network interface.
#[derive(Debug, Clone)]
pub(super) struct Nic {
    /// The network's UUID.
    pub(super) network: Expression,
    /// Its addresses with their prefix length (`10.0.0.10/24`), or DHCP when there is none.
    pub(super) addresses: Vec<String>,
    /// The default route through this interface.
    pub(super) gateway: Option<String>,
    /// The network's MTU, when it sets one.
    pub(super) mtu: Option<u16>,
    /// With DHCP: whether the LAN's routes are taken (its default route among them).
    pub(super) dhcp_routes: bool,
}

impl Nic {
    /// An interface on `network` at `address` (DHCP when `None`), with no route of its own and
    /// the default MTU.
    pub(super) fn at(network: Expression, address: Option<String>) -> Nic {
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
pub(super) struct GuestDns {
    /// The resolvers it asks.
    pub(super) servers: Vec<String>,
    /// Its search domain, when it has one.
    pub(super) search: Option<String>,
}

/// A VM, as the module writes it.
#[derive(Debug, Clone)]
pub(super) struct Guest {
    /// Its resource name.
    pub(super) id: String,
    /// Its name on the host, after `iso<slot>-`, and its host name.
    pub(super) name: String,
    /// Its position among the environment's VMs: the fifth byte of its MACs.
    pub(super) index: u64,
    /// Its OS (the key of its image in `images`).
    pub(super) os: String,
    /// Its CPUs, memory and disk.
    pub(super) size: isoloom_spec::MachineSize,
    /// Its interfaces, in order.
    pub(super) nics: Vec<Nic>,
    /// Its resolvers and search domain, on its first interface.
    pub(super) dns: GuestDns,
    /// Its user data: a `#cloud-config` document.
    pub(super) user_data: Expression,
    /// How long the provider waits for the address it reports (the router's), when it should:
    /// the provider starts it then. Else the host starts it.
    pub(super) wait_for_address: Option<u64>,
    /// What it waits for.
    pub(super) depends_on: Vec<Expression>,
    /// Its firmware (`bios` or `uefi`), when the machine sets it.
    pub(super) firmware: Option<&'static str>,
}

/// A MiB, in bytes.
const MIB: u64 = 1024 * 1024;

/// The seed disk's size: a few files on a small ISO 9660 image.
const SEED_MIB: u64 = 4;

/// The MAC of interface `nic` of VM `index`: a locally administered address, unique per slot.
fn mac(index: u64, nic: u64) -> Expression {
    call("format", [string("02:15:3e:%02x:%02x:%02x"), reference("var.slot"), number(index), number(nic)])
}

impl Guest {
    /// Its blocks: its disk and seed, the host filling them, its VM, and the host starting it
    /// (but the router's).
    pub(super) fn blocks(self, env_name: &str, comment: &str, module: &mut Module) {
        let id = self.id.as_str();
        let isoloom_spec::MachineSize {
            cpus,
            memory_mb: memory,
            disk_gb: disk,
        } = self.size;
        let seed = self.seed();
        module.commented(comment, host::seed(id, &seed));
        module.block(vdi(id, &format!("{id}_disk"), &format!("-{}", self.name), u64::from(disk) * 1024 * MIB));
        module.block(vdi(id, &format!("{id}_seed"), &format!("-{}-seed", self.name), SEED_MIB * MIB));
        module.block(host::fill(id, &self.os, &seed));
        let mut b = resource("xenserver_vm", id)
            .add_attribute(("name_label", slotted(&format!("-{}", self.name))))
            .add_attribute(("name_description", string(format!("isoloom: {env_name}"))))
            .add_attribute(("template_name", string(host::TEMPLATE)))
            .add_attribute(("static_mem_max", number(u64::from(memory) * MIB)))
            .add_attribute(("vcpus", number(cpus.into())))
            .add_attribute(("boot_order", string("c")))
            .add_attribute((
                "hard_drive",
                list([
                    drive(&format!("xenserver_vdi.{id}_disk.uuid"), true),
                    drive(&format!("xenserver_vdi.{id}_seed.uuid"), false),
                ]),
            ))
            .add_attribute((
                "network_interface",
                list((0..).zip(&self.nics).map(|(i, nic)| {
                    object([
                        ("device", string(i.to_string())),
                        ("network_uuid", nic.network.clone()),
                        ("mac", mac(self.index, i)),
                    ])
                })),
            ));
        if let Some(f) = self.firmware {
            b = b.add_attribute(("boot_mode", string(f)));
        }
        if let Some(secs) = self.wait_for_address {
            b = b.add_attribute(("check_ip_timeout", number(secs)));
        }
        let mut after = self.depends_on.clone();
        after.push(reference(&format!("terraform_data.{id}_fill")));
        b = b.add_block(replaced_with_seed(id));
        module.block(b.add_attribute(("depends_on", list(after))).build());
        if self.wait_for_address.is_none() {
            module.block(host::start(id));
        }
    }

    /// Its seed's files, by name.
    fn seed(&self) -> Vec<(&'static str, Expression)> {
        let meta = object([
            ("instance-id", slotted(&format!("-{}", self.name))),
            ("local-hostname", string(self.name.as_str())),
        ]);
        let ethernets = (0..).zip(&self.nics).map(|(i, nic)| (format!("nic{i}"), self.ethernet(i, nic)));
        let network = object([("version", number(2)), ("ethernets", object(ethernets))]);
        vec![
            ("meta-data", call("yamlencode", [meta])),
            ("network-config", call("yamlencode", [network])),
            ("user-data", self.user_data.clone()),
        ]
    }

    /// Interface `i`'s network configuration: its addresses (or DHCP), its default route, its MTU,
    /// and the resolvers on the first.
    fn ethernet(&self, i: u64, nic: &Nic) -> Expression {
        let mut items = vec![("match", object([("macaddress", mac(self.index, i))])), ("set-name", string(format!("eth{i}")))];
        if nic.addresses.is_empty() {
            items.push(("dhcp4", boolean(true)));
            if !nic.dhcp_routes {
                items.push(("dhcp4-overrides", object([("use-routes", boolean(false))])));
            }
        } else {
            items.push(("addresses", list(nic.addresses.iter().map(|a| string(a.as_str())))));
        }
        if let Some(g) = &nic.gateway {
            let route = object([("to", string("0.0.0.0/0")), ("via", string(g.as_str()))]);
            items.push(("routes", list([route])));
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

/// Disk `name` of VM `vm`, of `bytes`, on the module's storage repository, named
/// `iso<slot><suffix>`: made again with the VM's seed.
fn vdi(vm: &str, name: &str, suffix: &str, bytes: u64) -> Block {
    resource("xenserver_vdi", name)
        .add_attribute(("name_label", slotted(suffix)))
        .add_attribute(("sr_uuid", reference("local.sr")))
        .add_attribute(("virtual_size", number(bytes)))
        .add_block(replaced_with_seed(vm))
        .build()
}

/// The `lifecycle` block making a resource again when VM `vm`'s seed changes.
fn replaced_with_seed(vm: &str) -> Block {
    Block::builder("lifecycle")
        .add_attribute(("replace_triggered_by", list([reference(&format!("terraform_data.{vm}_seed"))])))
        .build()
}

/// A VM's drive: the disk at `uuid`, read-write, bootable or not.
fn drive(uuid: &str, bootable: bool) -> Expression {
    object([("vdi_uuid", reference(uuid)), ("bootable", boolean(bootable)), ("mode", string("RW"))])
}
