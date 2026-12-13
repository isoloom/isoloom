//! The machines and the controller: each a VM on its networks, the router its gateway. A Linux
//! machine is then set up by Terraform over SSH through the router with the VM core's
//! transports (its steps from the plan), a Windows one by cloudbase-init at its first boot; the
//! controller runs the playbooks once every machine is set up.

use crate::hcl_builder::{Expression, Module, reference};
use isoloom_plan::{Environment, MachinePlan, Vm};

use super::SERVICE_OS;
use super::guest::Guest;
use crate::machine::cloudbase_init;
use crate::module::ident;
use crate::server::guest::{self, Guest as HostVm, Nic, bastion};

/// The port group of network `net`.
pub(super) fn port_group(net: &str) -> Expression {
    reference(&format!("esxi_portgroup.{}.name", ident(net)))
}

/// The machine's interfaces: one per network (the router its default route on the first,
/// unless a bridged LAN's DHCP gives it), then one per outside network.
fn nics(env: &Environment, mp: &MachinePlan) -> Vec<Nic> {
    let mut out = guest::nics(env, mp, port_group);
    out.extend(super::outside::nics(env, mp));
    out
}

/// The machines, each set up through the router, then the controller.
pub(super) fn guests(env: &Environment, module: &mut Module) {
    guest::guests(env, module, machine, controller, reference("esxi_guest.isoloom_router.id"));
}

/// Machine `name` (the `i`th VM): its data disks, its VM and its set-up.
fn machine(env: &Environment, vm: Vm<'_>, i: u64, module: &mut Module) {
    let Vm { name, plan: mp, os } = vm;
    let windows = mp.is_windows();
    let user_data = if windows {
        cloudbase_init::user_data(env, (name, mp))
    } else {
        guest::linux_user_data(name, mp)
    };
    let guest = Guest {
        vm: HostVm {
            depends_on: vec![reference("esxi_guest.isoloom_router")],
            firmware: super::boot::firmware(mp),
            ..HostVm::machine(env, vm, i, nics(env, mp), user_data)
        },
        guestos: isoloom_render::esxi::guest_os(os),
        disks: super::disks::blocks(name, &mp.disks, module),
        windows,
        lifecycle: None,
    };
    let what = if windows { ": set up by cloudbase-init at its first boot" } else { "" };
    module.commented(&format!("Machine `{name}`{what}."), guest.block(&env.name));
    let Some(address) = mp.addresses.values().next().filter(|_| !windows) else {
        return;
    };
    let replace_on = reference(&format!("esxi_guest.{}.id", ident(name)));
    let setup = guest::setup(env, name, mp, replace_on, address.to_string());
    module.commented(
        "Its set-up: its steps from the plan, over SSH through the router.",
        setup.via(bastion()).block(),
    );
}

/// The controller: on every network at the controller address, then its playbooks over SSH
/// through the router once every machine is set up (a Linux one's set-up done, a Windows one
/// answering WinRM with its ready marker).
fn controller(env: &Environment, module: &mut Module) {
    let Some((nics, host)) = guest::controller_nics(env, port_group) else {
        return;
    };
    let guest = Guest {
        vm: HostVm::controller(env, SERVICE_OS, nics, reference("esxi_guest.isoloom_router")),
        guestos: None,
        disks: Vec::new(),
        windows: false,
        lifecycle: None,
    };
    module.commented(
        "The controller: runs the environment's playbooks once every machine is set up.",
        guest.block(&env.name),
    );
    let mut setup = guest::controller_setup(env, reference("esxi_guest.isoloom_controller.id"), host);
    // A Windows machine has no Terraform set-up: its VM, and the wait above, stand for it.
    setup.depends_on = env
        .vms()
        .map(|Vm { name: n, plan: mp, .. }| {
            let kind = if mp.is_windows() { "esxi_guest" } else { "terraform_data" };
            reference(&format!("{kind}.{}", ident(n)))
        })
        .collect();
    module.block(setup.via(bastion()).block());
}
