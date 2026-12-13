//! A VM of the environment (a machine, the router or the controller) as an `esxi_guest`: its
//! OVA, its size, its firmware and guest OS type when set, a network interface per port group
//! with a fixed MAC, its data disks by slot, and the guest's documents in `guestinfo`.
//! cloud-init's VMware data source reads them on Linux, cloudbase-init's VMware guestinfo
//! service on Windows: the metadata holds the VM's name and its network configuration (each
//! interface found by its MAC), the user data its set-up.

use crate::hcl_builder::{Block, Expression, call, entry, list, number, object, reference, string};

use crate::module::resource;
use crate::server::guest::Guest as Vm;
use crate::server::slotted;

/// A VM, as the module writes it: its OVA the key of its OS in `images`, VMware Tools reporting
/// the address the provider waits for, its firmware (`bios` or `efi`) its OVA's unless the
/// machine sets it.
#[derive(Debug, Clone)]
pub(super) struct Guest {
    /// What every VM of a host has.
    pub(super) vm: Vm,
    /// Its guest OS type, when its OVA's isn't kept (Windows).
    pub(super) guestos: Option<&'static str>,
    /// Its data disks' `esxi_virtual_disk` ids, attached in order from slot 0:1.
    pub(super) disks: Vec<Expression>,
    /// Whether it runs Windows: cloudbase-init reads its network configuration.
    pub(super) windows: bool,
    /// Its `lifecycle` block, when the apply checks what it reports (the router's uplink).
    pub(super) lifecycle: Option<Block>,
}

/// The SCSI slots a data disk can take: 0:1 to 0:15 but 0:7, the controller's own.
fn slots() -> impl Iterator<Item = String> {
    (1..=15).filter(|i| *i != 7).map(|i| format!("0:{i}"))
}

/// The most data disks a VM takes: one per free slot.
pub(super) const MAX_DISKS: usize = 14;

/// The MAC of interface `nic` of VM `index`: VMware's range for addresses set by hand, unique
/// per slot.
fn mac(index: u64, nic: u64) -> Expression {
    call("format", [string("00:50:56:%02x:%02x:%02x"), reference("var.slot"), number(index), number(nic)])
}

impl Guest {
    /// The `esxi_guest` block.
    pub(super) fn block(self, env_name: &str) -> Block {
        let isoloom_spec::MachineSize {
            cpus,
            memory_mb: memory,
            disk_gb: disk,
        } = self.vm.size;
        let encoded = |e: Expression| call("base64encode", [e]);
        let guestinfo = object([
            ("metadata", encoded(call("yamlencode", [self.metadata()]))),
            ("metadata.encoding", string("base64")),
            ("userdata", encoded(self.vm.user_data.clone())),
            ("userdata.encoding", string("base64")),
        ]);
        let mut b = resource("esxi_guest", &self.vm.id)
            .add_attribute(("guest_name", slotted(&format!("-{}", self.vm.name))))
            .add_attribute(("notes", string(format!("isoloom: {env_name}"))))
            .add_attribute(("disk_store", reference("var.disk_store")))
            .add_attribute(("ovf_source", entry(reference("var.images"), self.vm.os.as_str())))
            .add_attribute(("numvcpus", string(cpus.to_string())))
            .add_attribute(("memsize", string(memory.to_string())))
            .add_attribute(("boot_disk_size", string(disk.to_string())))
            .add_attribute(("power", string("on")));
        if let Some(f) = self.vm.firmware {
            b = b.add_attribute(("boot_firmware", string(f)));
        }
        if let Some(g) = self.guestos {
            b = b.add_attribute(("guestos", string(g)));
        }
        if let Some(secs) = self.vm.wait_for_address {
            b = b.add_attribute(("guest_startup_timeout", number(secs)));
        }
        for (i, nic) in (0..).zip(&self.vm.nics) {
            b = b.add_block(
                Block::builder("network_interfaces")
                    .add_attribute(("virtual_network", nic.network.clone()))
                    .add_attribute(("mac_address", mac(self.vm.index, i)))
                    .add_attribute(("nic_type", string("vmxnet3")))
                    .build(),
            );
        }
        for (id, slot) in self.disks.iter().zip(slots()) {
            b = b.add_block(
                Block::builder("virtual_disks")
                    .add_attribute(("virtual_disk_id", id.clone()))
                    .add_attribute(("slot", string(slot)))
                    .build(),
            );
        }
        b = b.add_attribute(("guestinfo", guestinfo));
        if let Some(lifecycle) = self.lifecycle {
            b = b.add_block(lifecycle);
        }
        b.add_attribute(("depends_on", list(self.vm.depends_on))).build()
    }

    /// The metadata: its instance id and host name, and its network configuration (version 2),
    /// each interface matched by its MAC.
    fn metadata(&self) -> Expression {
        let vm = &self.vm;
        let network = vm.network(|i, nic| vm.ethernet(i, nic, vec![("match", object([("macaddress", mac(vm.index, i))]))], self.windows));
        object([
            ("instance-id", slotted(&format!("-{}", vm.name))),
            ("local-hostname", string(vm.name.as_str())),
            ("network", network),
        ])
    }
}
