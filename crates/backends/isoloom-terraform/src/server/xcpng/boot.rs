//! A machine's own boot on XCP-ng (`vm.boot`): its firmware, a BIOS or UEFI (`boot_mode`). XCP-ng
//! boots the VM's disk through that firmware and nothing else: a kernel, a firmware file, a boot
//! order or a network boot of the machine's own are refused, with why.

use isoloom_plan::{Environment, MachinePlan};

use crate::server::boot;

/// Why XCP-ng can't boot a machine its own way, if it can't: the first field it has no setting
/// for.
pub(super) fn refusal(env: &Environment) -> Option<String> {
    boot::firmware_only(env, "XCP-ng", "boot_mode")
}

/// The VM's `boot_mode`, when the machine sets its firmware.
pub(super) fn firmware(mp: &MachinePlan) -> Option<&'static str> {
    boot::firmware(mp, "uefi")
}
