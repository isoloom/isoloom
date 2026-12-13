//! A machine's own boot on ESXi (`vm.boot`): its firmware, a BIOS or EFI (`boot_firmware`).
//! ESXi boots the VM's disk through that firmware and nothing else: a kernel, a firmware file,
//! a boot order or a network boot of the machine's own are refused, with why.

use isoloom_plan::{Environment, MachinePlan};

use crate::server::boot;

/// Why ESXi can't boot a machine its own way, if it can't: the first field it has no setting
/// for.
pub(super) fn refusal(env: &Environment) -> Option<String> {
    boot::firmware_only(env, "ESXi", "boot_firmware")
}

/// The VM's `boot_firmware`, when the machine sets its firmware.
pub(super) fn firmware(mp: &MachinePlan) -> Option<&'static str> {
    boot::firmware(mp, "efi")
}
