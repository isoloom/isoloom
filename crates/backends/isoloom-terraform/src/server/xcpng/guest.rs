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
use crate::server::guest::Guest;
use crate::server::slotted;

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
        let network = self.network(|i, nic| {
            let found = vec![("match", object([("macaddress", mac(self.index, i))])), ("set-name", string(format!("eth{i}")))];
            self.ethernet(i, nic, found, false)
        });
        vec![
            ("meta-data", call("yamlencode", [meta])),
            ("network-config", call("yamlencode", [network])),
            ("user-data", self.user_data.clone()),
        ]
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
