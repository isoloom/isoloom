//! The machines and the controller: each a VM on its networks, the router its gateway, set up by
//! Terraform over SSH through the router with the VM core's transports (its steps from the
//! plan) once the host has started it; the controller runs the playbooks once every machine is
//! set up.

use crate::hcl_builder::{Module, reference};
use isoloom_plan::{Environment, Join, MachinePlan, Vm};

use super::SERVICE_OS;
use super::networks::uuid;
use crate::module::ident;
use crate::server::guest::{self, Guest, Nic, bastion};

/// The machine's interfaces: one per network (the router its default route on the first), then
/// one per outside network (an existing network of the host).
fn nics(env: &Environment, mp: &MachinePlan) -> Vec<Nic> {
    let mut out = guest::nics(env, mp, uuid);
    out.extend(mp.outside.iter().filter_map(|(net, address)| {
        let n = env.outside.get(net)?;
        let Join::Existing(_) = &n.join else { return None };
        let mut nic = Nic::at(uuid(net), guest::outside_address(n, *address));
        nic.dhcp_routes = false;
        Some(nic)
    }));
    out
}

/// The machines, each set up through the router, then the controller, then the seal.
pub(super) fn guests(env: &Environment, module: &mut Module) {
    guest::guests(env, module, machine, controller, reference("xenserver_vm.isoloom_router.uuid"));
}

/// Machine `name` (the `i`th VM): its disks, its VM, its start and its set-up.
fn machine(env: &Environment, vm: Vm<'_>, i: u64, module: &mut Module) {
    let Vm { name, plan: mp, .. } = vm;
    let id = ident(name);
    let user_data = guest::linux_user_data(name, mp);
    let guest = Guest {
        depends_on: vec![reference("xenserver_vm.isoloom_router")],
        firmware: super::boot::firmware(mp),
        ..Guest::machine(env, vm, i, nics(env, mp), user_data)
    };
    guest.blocks(&env.name, &format!("Machine `{name}`."), module);
    let Some(address) = mp.addresses.values().next() else {
        return;
    };
    let mut setup = guest::setup(env, name, mp, reference(&format!("xenserver_vm.{id}.uuid")), address.to_string());
    setup.depends_on.push(reference(&format!("terraform_data.{id}_start")));
    module.commented(
        "Its set-up: its steps from the plan, over SSH through the router.",
        setup.via(bastion()).block(),
    );
}

/// The controller: on every network at the controller address, then its playbooks over SSH
/// through the router once every machine is set up.
fn controller(env: &Environment, module: &mut Module) {
    let Some((nics, host)) = guest::controller_nics(env, uuid) else {
        return;
    };
    let guest = Guest::controller(env, SERVICE_OS, nics, reference("xenserver_vm.isoloom_router"));
    guest.blocks(
        &env.name,
        "The controller: runs the environment's playbooks once every machine is set up.",
        module,
    );
    let mut setup = guest::controller_setup(env, reference("xenserver_vm.isoloom_controller.uuid"), host);
    setup.depends_on = env.vms().map(|Vm { name: n, .. }| reference(&format!("terraform_data.{}", ident(n)))).collect();
    setup.depends_on.push(reference("terraform_data.isoloom_controller_start"));
    module.block(setup.via(bastion()).block());
}
