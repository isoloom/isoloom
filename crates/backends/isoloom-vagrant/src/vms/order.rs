//! The VMs' start order (`vagrant_boot.rb`): one after the other in the Vagrantfile's order on
//! every provider but libvirt, at once on libvirt, where each VM's `vagrant up` waits for the VMs
//! it starts after.
//!
//! What a VM starts after is what the Vagrantfile's order gives it elsewhere, less what it doesn't
//! need: Isoloom's router first (a machine's routes and its waits for its dependencies go through
//! it), a machine after its `depends_on`, its networks' gateways and its volumes' owners
//! ([`isoloom_spec::validate::starts_after`]), the toolbox after the router only (it observes; it
//! waits for no machine), and the controller after every other VM `vagrant up` starts (its
//! playbooks and checks reach them all).

use indexmap::IndexMap;
use isoloom_plan::Environment;
use isoloom_render::router;

use super::{CONTROLLER, TOOL_SHELL, machine};
use crate::ruby::{Ruby, Value};

/// The Ruby keeping the start order (`IsoloomBoot`), its waits read from `IsoloomBoot::AFTER` and
/// `IsoloomBoot::ON_DEMAND`.
pub(crate) const BOOT_RB: &str = include_str!("../vagrant_boot.rb");

/// Each VM the Vagrantfile defines, in its order, with the VMs it starts after.
pub(crate) fn starts_after(env: &Environment, with_controller: bool) -> IndexMap<String, Vec<String>> {
    let mut after: IndexMap<String, Vec<String>> = IndexMap::new();
    let router: Vec<String> = env.router.as_ref().map(|_| router::NAME.to_owned()).into_iter().collect();
    if !router.is_empty() {
        after.insert(router::NAME.to_owned(), Vec::new());
    }
    let spec = env.spec();
    for name in env.start_order.iter().filter(|n| machine::has_vm(env, n)) {
        let mut first = router.clone();
        if let Some(m) = spec.machines.get(name) {
            let deps = isoloom_spec::validate::starts_after(spec, name, m);
            first.extend(deps.into_iter().filter(|d| machine::has_vm(env, d)).map(str::to_owned));
        }
        after.insert(name.clone(), first);
    }
    if env.tools.contains_key("shell") {
        after.insert(TOOL_SHELL.to_owned(), router.clone());
    }
    if with_controller {
        let on_demand = on_demand(env);
        let everything = after.keys().filter(|n| !on_demand.contains(n)).cloned().collect();
        after.insert(CONTROLLER.to_owned(), everything);
    }
    after
}

/// The VMs `vagrant up` leaves down (`autostart: false`): the access machine.
pub(crate) fn on_demand(env: &Environment) -> Vec<String> {
    env.start_order
        .iter()
        .filter(|n| machine::has_vm(env, n) && env.machines.get(*n).is_some_and(isoloom_plan::MachinePlan::is_access))
        .cloned()
        .collect()
}

/// [`BOOT_RB`], then what each VM starts after and which ones `vagrant up` leaves down.
pub(crate) fn render(r: &mut Ruby, env: &Environment, with_controller: bool) {
    r.text(BOOT_RB);
    r.comment("Each VM, and the VMs it starts after.");
    let after = starts_after(env, with_controller);
    r.hash(
        "IsoloomBoot::AFTER",
        after
            .iter()
            .map(|(vm, first)| (Value::str(vm), Value::array(first.iter().map(|f| Value::str(f))))),
    );
    r.assign("IsoloomBoot::ON_DEMAND", Value::array(on_demand(env).iter().map(|n| Value::str(n))));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two networks routed by Isoloom's router, a database, a web server that depends on it,
    /// the access machine, the toolbox and a playbook (the controller).
    const SPEC: &str = "version: 1
name: t
networks: { a: { cidr: 10.1.0.0/24 }, b: { cidr: 10.2.0.0/24 } }
reach: [{ from: a, to: b }]
machines:
  web: { os: debian@12, networks: { a: 10 }, depends_on: [db] }
  db: { os: debian@12, networks: { b: 10 } }
  user: { os: debian@12, access: true, networks: { a: 20 } }
tools: { shell: {} }
provision: [{ ansible: site.yml }]
";

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn each_vm_starts_after_the_router_its_dependencies_and_the_controller_after_all_but_the_access_machine() {
        let env = crate::testing::environment(SPEC);
        let after = starts_after(&env, true);
        let r = router::NAME;
        let expected: Vec<(String, Vec<String>)> = vec![
            (r.to_owned(), vec![]),
            ("db".to_owned(), names(&[r])),
            ("web".to_owned(), names(&[r, "db"])),
            ("user".to_owned(), names(&[r])),
            (TOOL_SHELL.to_owned(), names(&[r])),
            (CONTROLLER.to_owned(), names(&[r, "db", "web", TOOL_SHELL])),
        ];
        assert_eq!(after.into_iter().collect::<Vec<_>>(), expected);
        assert_eq!(on_demand(&env), names(&["user"]));
    }

    #[test]
    fn without_a_router_or_a_controller_a_vm_starts_after_its_dependencies_only() {
        let env = crate::testing::environment(
            "version: 1\nname: t\nnetworks: { a: { cidr: 10.1.0.0/24 } }\nmachines:\n  web: { os: debian@12, networks: { a: 10 }, depends_on: [db] }\n  db: { os: debian@12, networks: { a: 20 } }\n",
        );
        let after = starts_after(&env, false);
        assert_eq!(
            after.into_iter().collect::<Vec<_>>(),
            vec![("db".to_owned(), vec![]), ("web".to_owned(), names(&["db"]))]
        );
    }
}
