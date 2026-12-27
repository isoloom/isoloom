//! Isoloom's own VMs: the router (when `reach` rules need one), the `shell` tool, and the
//! controller that runs the environment's playbooks and the checks standing on every network.
//! Their set-up goes through the same step renderings and transport as the environment's machines.

use std::net::Ipv4Addr;

use isoloom_plan::Environment;
use isoloom_plan::checks::Position;
use isoloom_plan::lifecycle::Step;
use isoloom_plan::tools::ToolPlan;
use isoloom_render::boot::{self, Trigger};
use isoloom_render::inventory::{self, Access, CONTROLLER_INVENTORY};
use isoloom_render::router;
use isoloom_render::{GeneratedFile, controller};
use isoloom_spec::contract::HALTING;
use isoloom_spec::linux::CONFIG_DIR;
use isoloom_spec::model::Spec;
use isoloom_spec::net::NetworkBlock;

use super::hyperv::HyperV;
use super::machine::{define, private_network};
use super::providers::{self, Guest, Size};
use super::qemu::Link;
use super::qemu::Qemu;
use super::transport::{Os, shell, step_provisioners};
use super::utm::Utm;
use super::{CONTROLLER, Ctx, TOOL_SHELL, checks};
use crate::boxes::{HyperVBox, MainBox};
use crate::ruby::{Ruby, Start, Value};

/// The Debian box of Isoloom's own VMs: Isoloom's own ([`crate::boxes::REGISTRY`]), every
/// provider's build in it but Parallels' ([`crate::boxes::PARALLELS_DEBIAN_12`]).
pub(super) const HELPER_BOX: &str = crate::boxes::DEBIAN_12;

/// The controller's box by default: Isoloom's own Alpine 3.24 (Python, ansible-core and pywinrm
/// run fine on it), for VirtualBox, libvirt, VMware and Hyper-V alike.
const CONTROLLER_BOX: &str = "isoloom/alpine-3.24";

/// The controller's box and its version: `controller.image.vagrant`, else [`CONTROLLER_BOX`].
fn controller_box(spec: &Spec) -> (&str, Option<&str>) {
    let image = spec.controller.as_ref().and_then(|c| c.image.as_ref());
    match image.and_then(|i| i.vagrant.as_deref()) {
        Some(b) => (b, image.and_then(|i| i.vagrant_version.as_deref())),
        None => (CONTROLLER_BOX, None),
    }
}

/// The provisioners of planned steps on one of Isoloom's own (Linux) VMs.
fn steps_of(r: &mut Ruby, env: &Environment, vm: &str, steps: &[Step]) {
    for (at, s) in steps.iter().enumerate() {
        step_provisioners(r, env, vm, (at, s), Os::Linux);
    }
}

/// What one of Isoloom's own VMs that otherwise has no use for the project takes to trust the
/// spec's certificate authorities before it installs anything: the project, then them. Nothing
/// when the spec names none.
fn trusting(env: &Environment) -> Vec<Step> {
    isoloom_plan::lifecycle::ca_certificates(env.constraints.as_ref()).map_or_else(Vec::new, |ca| vec![Step::Project, ca])
}

/// Every machine by name, at its address on its first network (Isoloom's own VMs are on all).
fn every_machine(env: &Environment) -> Step {
    let entries = env
        .machines
        .values()
        .filter_map(|mp| mp.addresses.first().map(|(_, ip)| (*ip, mp.names.clone())))
        .collect();
    Step::Hosts { entries }
}

/// One of Isoloom's own VMs (`define`, its define name), as its providers see it: on each network
/// of `at`, at its address there.
pub(super) fn helper<'a>(env: &'a Environment, define: &str, size: Size, at: Vec<(&'a str, Ipv4Addr)>, link: &'a Link) -> Guest<'a> {
    Guest {
        label: env.names().vm_label(define),
        vm_name: env.names().vm_name(define),
        size,
        networks: at.len(),
        port_groups: super::port_groups(env, at.iter().map(|(net, _)| *net)),
        libvirt_box: None,
        parallels_box: Some(crate::boxes::PARALLELS_DEBIAN_12),
        boot: None,
        qemu: Qemu::helper(link),
        hyperv: HyperV::helper(env, at.iter().copied()),
        utm: Utm::helper(env, at),
        tpm: None,
        esxi_guestos: None,
        esxi_box: None,
        esxi_box_disk: false,
        nested: false,
        disks: Vec::new(),
        console: None,
    }
}

/// Each network with the VM's address on it (`at`), in order.
fn addresses(env: &Environment, at: impl Fn(NetworkBlock) -> Option<Ipv4Addr>) -> Vec<(&str, Ipv4Addr)> {
    env.networks.iter().filter_map(|(net, n)| Some((net.as_str(), at(n.cidr)?))).collect()
}

/// Each network at the VM's address on it (`at`), as private networks.
fn networks(r: &mut Ruby, env: &Environment, at: impl Fn(NetworkBlock) -> Option<Ipv4Addr>) {
    for (net, ip) in addresses(env, at) {
        private_network(r, env, net, ip, Os::Linux);
    }
}

/// The router VM: on every network it routes, at its last address, forwarding with the
/// `reach` rules (and impairing links with `tc`).
pub(crate) fn router_vm(r: &mut Ruby, ctx: &Ctx) {
    let env = ctx.env;
    let Some(routed) = &env.router else { return };
    let link = ctx.links.get(router::NAME).unwrap_or(&Link::None);
    let spec = env.spec();
    let tc = router::tc_script(spec)
        .map(|t| {
            boot::at_boot(
                "tc",
                "Link impairment (networks.*.tc) on the isoloom router's interfaces",
                &t,
                Trigger::Boot,
                &[],
            )
        })
        .unwrap_or_default();
    let pairs: Vec<_> = env.router6.iter().filter_map(|(n, v6)| Some((*routed.get(n)?, *v6))).collect();
    let v6 = isoloom_render::ipv6::router_linux(&pairs)
        .map(|s| boot::at_boot("ipv6", "IPv6 addresses of the isoloom router", &s, Trigger::BootAndLinkUp, &[]))
        .unwrap_or_default();
    let rules = isoloom_spec::shell::heredoc("cat > /etc/nftables.conf", "NFT", &format!("flush ruleset\n{}", router::nftables(spec)));
    let script = format!(
        "set -e\nexport DEBIAN_FRONTEND=noninteractive\napt-get update -qq\napt-get install -y -qq nftables >/dev/null\necho 'net.ipv4.ip_forward=1' > /etc/sysctl.d/90-isoloom.conf\nsysctl -q -p /etc/sysctl.d/90-isoloom.conf\n{rules}systemctl enable nftables\nnft -f /etc/nftables.conf\n{v6}{tc}",
    );
    define(r, router::NAME, Start::WithUp, |r| {
        MainBox::plain(HELPER_BOX).render(r, "m", None);
        r.assign("m.vm.hostname", Value::str(router::NAME));
        for (net, ip) in routed {
            private_network(r, env, net, *ip, Os::Linux);
        }
        let at = routed.iter().map(|(net, ip)| (net.as_str(), *ip)).collect();
        providers::blocks(r, &helper(env, router::NAME, Size::HELPER, at, link));
        steps_of(r, env, router::NAME, &[vec![Step::Prelude], trusting(env)].concat());
        shell(r, "router", &script);
    });
}

/// The tools: `shell` is a Debian VM on every network at the tool's address, with the usual
/// observation tools, outside the environment's contract; the others have no VM form.
pub(crate) fn tools(r: &mut Ruby, ctx: &Ctx) {
    for (name, tool) in &ctx.env.tools {
        r.blank();
        if name == "shell" {
            r.comment("Tool `shell`: a toolbox on every network (tcpdump, nmap, curl, dig, netcat).");
            tool_shell(r, ctx, tool);
        } else {
            r.comment(&format!("Tool `{name}` ({}) runs on the container targets; no VM form.", tool.image));
        }
    }
}

fn tool_shell(r: &mut Ruby, ctx: &Ctx, tool: &ToolPlan) {
    let env = ctx.env;
    let link = ctx.links.get(TOOL_SHELL).unwrap_or(&Link::None);
    r.define(TOOL_SHELL, Start::WithUp, |r| {
        MainBox::plain(HELPER_BOX).render(r, "m", None);
        r.assign("m.vm.hostname", Value::str("shell"));
        for (net, ip) in &tool.addresses {
            private_network(r, env, net, *ip, Os::Linux);
        }
        let at = tool.addresses.iter().map(|(net, ip)| (net.as_str(), *ip)).collect();
        providers::blocks(r, &helper(env, TOOL_SHELL, Size::HELPER, at, link));
        steps_of(r, env, TOOL_SHELL, &[vec![Step::Prelude, every_machine(env)], trusting(env)].concat());
        shell(
            r,
            "toolbox",
            "export DEBIAN_FRONTEND=noninteractive; apt-get update -qq && apt-get install -y -qq tcpdump nmap curl dnsutils netcat-openbsd iproute2 >/dev/null",
        );
    });
}

/// What the controller installs before Ansible: Python's venv, sshpass (password SSH), curl and
/// netcat (checks). Alpine's packages (the default box), or Debian's (a `controller.image`).
/// The default box's mirror (mirrors.edge.kernel.org) can crawl at tens of kB/s and stall
/// mid-download: it gets Alpine's own CDN instead, and a mirror the image chose stays. apk has no
/// timeout of its own: each try gets five minutes, three tries in all. apt retries its own downloads.
const CONTROLLER_PACKAGES: &str = "if command -v apk >/dev/null; then\n  sed -i 's#://mirrors.edge.kernel.org/alpine/#://dl-cdn.alpinelinux.org/alpine/#' /etc/apk/repositories\n  for try in 1 2 3; do\n    timeout 300 apk add -q --no-cache python3 sshpass curl netcat-openbsd && break\n    [ \"$try\" = 3 ] && exit 1\n    echo \"isoloom: installing the controller's packages failed (try $try of 3), trying again\" >&2\n    sleep 10\n  done\nelse\n  export DEBIAN_FRONTEND=noninteractive\n  apt-get update -qq -o Acquire::Retries=3\n  apt-get install -y -qq -o Acquire::Retries=3 python3-venv sshpass curl netcat-openbsd >/dev/null\nfi\n";

/// The controller as its providers see it (on `link`), and its main box.
fn controller_guest<'a>(env: &'a Environment, link: &'a Link) -> (Guest<'a>, MainBox<'a>) {
    let (bx, version) = controller_box(env.spec());
    let size = Size::controller(env.controller.as_ref());
    let mut guest = helper(env, CONTROLLER, size, addresses(env, |c| Some(c.controller())), link);
    // The default box (Alpine) has no arm64 build for VirtualBox and Parallels: an arm64 host
    // gets Debian's instead (`on_arm`), but on libvirt, which has Alpine's on both.
    guest.libvirt_box = (bx == CONTROLLER_BOX).then_some(CONTROLLER_BOX);
    // Its box (Alpine's, or the spec's own) boots on Hyper-V as it is; Alpine's keeps its hostname.
    guest.hyperv.boxed = HyperVBox::Main;
    guest.hyperv.keeps_hostname = bx == CONTROLLER_BOX;
    // On ESXi, the default box's VMware Tools never report an address: Debian's instead.
    guest.esxi_box = (bx == CONTROLLER_BOX).then_some(HELPER_BOX);
    // The default box (Alpine) unless the spec picks one; Debian's on an arm64 host.
    let main = MainBox {
        version,
        on_arm: (bx == CONTROLLER_BOX && version.is_none()).then_some(HELPER_BOX),
        ..MainBox::plain(bx)
    };
    (guest, main)
}

/// The controller: a small VM (Alpine by default) on every network at its controller address,
/// started after every machine. It writes the inventory, runs the environment's playbooks, then
/// halts unless the spec keeps it running; it runs the checks standing on every network on
/// demand (their runner is returned).
pub(crate) fn controller_vm(r: &mut Ruby, ctx: &Ctx) -> Option<GeneratedFile> {
    let env = ctx.env;
    let size = Size::controller(env.controller.as_ref());
    let link = ctx.links.get(CONTROLLER).unwrap_or(&Link::None);
    let (guest, main) = controller_guest(env, link);
    let mut steps = vec![Step::Prelude];
    steps.extend(size.disk.map(|_| Step::DiskGrow));
    steps.extend([every_machine(env), Step::Project]);
    steps.extend(isoloom_plan::lifecycle::ca_certificates(env.constraints.as_ref()));
    let on_controller = &ctx.checks.controller;
    let runner = (!on_controller.is_empty()).then(|| checks::runner(env, ctx.dir, CONTROLLER, &Position::Networks, on_controller));
    define(r, CONTROLLER, Start::WithUp, |r| {
        main.render(r, "m", None);
        r.assign("m.vm.hostname", Value::str(CONTROLLER));
        networks(r, env, |c| Some(c.controller()));
        providers::blocks(r, &guest);
        let offline = offline(env, !on_controller.is_empty());
        if offline {
            online_again(r);
        }
        steps_of(r, env, CONTROLLER, &steps);
        controller_steps(r, env, offline);
        if let Some(runner) = &runner {
            checks::installer(r, CONTROLLER, &runner.contents);
            checks::provisioner(r, CONTROLLER, on_controller);
        }
        halt(r, env);
    });
    runner
}

/// How the controller reaches the VMs: the boxes' own `vagrant` account (password auth); WinRM
/// set per box, so an environment can mix plain-HTTP and HTTPS Windows boxes, and a box reached
/// over OpenSSH instead (`vm.image.winssh`) gets SSH with PowerShell on its line.
pub(crate) fn access() -> Access<'static> {
    let account = [("ansible_user", "vagrant"), ("ansible_password", "vagrant")];
    let mut windows = inventory::vars(&account);
    windows.extend(inventory::vars(&[("ansible_connection", "winrm")]));
    windows.extend(inventory::vars(&inventory::WINRM_PATIENCE));
    Access::new(inventory::vars(&account), windows, |h| {
        if h.machine.winssh {
            inventory::vars(&inventory::WINDOWS_OVER_SSH)
        } else {
            h.machine.winrm.map(inventory::winrm_vars).unwrap_or_default()
        }
    })
}

/// Whether the controller goes offline once set up: standing in for a user on offline networks
/// to run checks, it would otherwise see its own NAT internet.
fn offline(env: &Environment, with_checks: bool) -> bool {
    with_checks && !env.networks.values().any(|n| n.internet)
}

/// The controller online again for its set-up, when Vagrant provisions it again once offline:
/// its packages, Ansible and the playbooks' roles come from the internet. Its last steps take it
/// offline again.
fn online_again(r: &mut Ruby) {
    shell(
        r,
        "online",
        "if command -v nft >/dev/null; then nft delete table inet isoloom-egress 2>/dev/null || true; fi",
    );
}

/// Ansible and the inventory, the environment's playbooks, going offline (`offline`).
fn controller_steps(r: &mut Ruby, env: &Environment, offline: bool) {
    let spec = env.spec();
    let setup = format!(
        "set -e\n{CONTROLLER_PACKAGES}{}\nmkdir -p {CONFIG_DIR}\n{}",
        controller::INSTALL_ANSIBLE,
        isoloom_spec::shell::heredoc(&format!("cat > {CONTROLLER_INVENTORY}"), "INV", &inventory::render(env, &access()))
    );
    shell(r, "controller", &setup);
    if !spec.provision.is_empty() {
        shell(r, "ansible", &controller::provision_script(spec, &[]));
    }
    if offline {
        step_provisioners(r, env, CONTROLLER, (0, &Step::Egress), Os::Linux);
    }
}

/// Done: the controller halts (its disk kept) unless the spec keeps it running. Detached, so
/// that the provisioner returns before the VM goes; `vagrant up isoloom-controller` boots it
/// again for its checks.
fn halt(r: &mut Ruby, env: &Environment) {
    if !env.controller.as_ref().is_some_and(|c| c.keep_running) {
        shell(r, "halt", &format!("touch {HALTING}; (sleep 5; poweroff) >/dev/null 2>&1 &"));
    }
}

/// The controller's inventory as the Vagrant boxes' account reaches the hosts.
#[cfg(test)]
mod inventory_tests {
    use isoloom_render::inventory::render;
    use isoloom_render::test_support::{INVENTORY_SPEC as SPEC, example, section};
    use isoloom_spec::model::Target;

    use super::access;

    #[test]
    fn windows_hosts_get_their_winrm_and_the_boxes_account() {
        let inv = render(&crate::testing::environment(SPEC), &access());
        assert_eq!(
            section(&inv, "windows"),
            "dc ansible_host=10.9.0.20 ansible_port=5986 ansible_winrm_scheme=https ansible_winrm_transport=ntlm\n\n"
        );
        assert!(section(&inv, "windows:vars").starts_with("ansible_user=vagrant\nansible_password=vagrant\nansible_connection=winrm\n"));
        assert_eq!(
            section(&inv, "linux:vars"),
            "ansible_user=vagrant\nansible_password=vagrant\nansible_become=true\n\n"
        );
    }

    #[test]
    fn vagrant_ansible_pair() {
        insta::assert_snapshot!(render(&example("ansible-pair", Target::Vagrant).unwrap(), &access()));
    }

    #[test]
    fn vagrant_corp_ad_basics_windows() {
        insta::assert_snapshot!(render(&example("corp-ad-basics", Target::Vagrant).unwrap(), &access()));
    }
}
