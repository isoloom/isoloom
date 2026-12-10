//! A machine's own boot on XCP-ng (`vm.boot`): its firmware, a BIOS or UEFI (`boot_mode`). XCP-ng
//! boots the VM's disk through that firmware and nothing else: a kernel, a firmware file, a boot
//! order or a network boot of the machine's own are refused, with why.

use isoloom_plan::{Environment, MachinePlan, Vm};
use isoloom_spec::model::Firmware;

use crate::server::boot::{Field, HOST_FILES, first_set};

/// Why XCP-ng can't boot a machine its own way, if it can't: the first field it has no setting
/// for.
pub(super) fn refusal(env: &Environment) -> Option<String> {
    env.vms().find_map(|Vm { name, plan: mp, .. }| {
        let b = mp.boot.as_ref()?;
        let field = first_set(b, HOST_FILES.into_iter().chain([Field::FirmwareFormat, Field::Order, Field::Network]))?;
        Some(format!(
            "machine `{name}` sets `hardware.boot.{field}`: XCP-ng boots the VM's disk through its own firmware (`firmware` applies, as `boot_mode`); Vagrant's libvirt provider boots it"
        ))
    })
}

/// The VM's `boot_mode`, when the machine sets its firmware.
pub(super) fn firmware(mp: &MachinePlan) -> Option<&'static str> {
    Some(match mp.boot.as_ref()?.firmware? {
        Firmware::Bios => "bios",
        Firmware::Uefi => "uefi",
    })
}
