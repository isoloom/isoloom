//! Vagrant's Hyper-V provider (`vagrant up --provider hyperv`, from an elevated shell). Vagrant
//! puts every adapter of a VM on one switch and sets no address in the guest, so each VM gets,
//! besides its provider block (name, size, a linked clone, nested virtualization when
//! `nested_virtualization`), triggers that hang on Hyper-V's own actions (other providers run and print
//! none of them):
//!
//! - before `Configure`: the first adapter's switch (`ISOLOOM_HYPERV_SWITCH`, else the Default
//!   Switch) must exist, and each network is a private switch `isoloom-<env>-<network>`;
//! - before `StartInstance`: its disk grown to its size when smaller, never shrunk (Vagrant's own
//!   disk setting would shrink a VHDX, which Hyper-V refuses); an adapter per network with a
//!   fixed MAC ([`mac`]), connected there,
//!   and the virtual TPM (`vm.tpm`, or Windows 11's own) enabled with a key protector of the host;
//! - after `WaitForIPAddress`: the machine's addresses set in the guest, found by MAC (a
//!   boot-time script on Linux, a static address through WMI on Windows), and its published
//!   ports relayed from this host's 127.0.0.1 to its address (Hyper-V forwards none; Windows'
//!   port proxy does, set again at every start since the address may change), each from the
//!   host port its `forwarded_port` line names;
//! - after `DeleteVM`: those relays removed, and the networks' switches no VM uses any more.
//!
//! The Ruby doing the work is `IsoloomHyperV` ([`HYPERV_RB`]), in every Vagrantfile's preamble.

use std::net::Ipv4Addr;

use crate::boxes::{self, HyperVBox};
use isoloom_plan::{Environment, Names, Vm};
use isoloom_spec::linux::CONFIG_DIR;
use isoloom_spec::windows::Tpm;

use super::providers::Size;
use super::windows::Adapter;
use crate::ruby::{Call, Ruby, Value};
use isoloom_render::stable_hash;

/// The Ruby that gives VMs their networks on Hyper-V: `HYPERV_SWITCH`
/// ([`settings::HYPERV_SWITCH`](crate::settings::HYPERV_SWITCH)), then `vagrant_hyperv.rb`, the
/// `IsoloomHyperV` module the triggers call.
pub(crate) fn hyperv_rb() -> String {
    let rb = include_str!("../vagrant_hyperv.rb");
    let (about, module) = rb.split_once("module IsoloomHyperV").unwrap_or(("", rb));
    format!(
        "{about}HYPERV_SWITCH = {}\nmodule IsoloomHyperV{module}",
        crate::settings::HYPERV_SWITCH.fetch()
    )
}

/// How a VM runs under Vagrant's Hyper-V provider.
#[derive(Debug, Clone)]
pub(crate) struct HyperV<'a> {
    /// The environment's host names (its networks' switches among them).
    pub(crate) names: Names<'a>,
    /// The box Hyper-V boots.
    pub(crate) boxed: HyperVBox,
    /// Its adapters on the networks, in order.
    pub(crate) nics: Vec<Nic<'a>>,
    /// Whether it runs Windows (its addresses set through WMI, not `ip`).
    pub(crate) windows: bool,
    /// Nested virtualization (`nested_virtualization`): the VM runs VMs of its own.
    pub(crate) nested: bool,
    /// Its published ports (guest, host): relayed from this host's 127.0.0.1 to the VM, from the
    /// host number its forward takes ([`crate::vagrantfile::chosen_host`]).
    pub(crate) published: Vec<(u16, Value)>,
    /// Its virtual TPM, enabled before it starts.
    pub(crate) tpm: Option<Tpm>,
    /// Whether Vagrant leaves its hostname alone: Alpine's hostname step restarts every interface
    /// (`ifdown -a; ifup -a`), which on Hyper-V's DHCP switch closed the SSH session it ran in.
    pub(crate) keeps_hostname: bool,
}

/// A VM's adapter on one network, and its address there.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Nic<'a> {
    /// The network.
    pub(crate) net: &'a str,
    /// The VM's address on it.
    pub(crate) ip: Ipv4Addr,
    /// The network's prefix length.
    pub(crate) len: u8,
    /// The network's mask (Windows' WMI takes a mask).
    pub(crate) mask: Ipv4Addr,
}

impl<'a> Nic<'a> {
    /// The adapter on `net` at `ip`.
    pub(crate) fn on(env: &Environment, net: &'a str, ip: Ipv4Addr) -> Nic<'a> {
        let block = env.block(net);
        Nic {
            net,
            ip,
            len: block.prefix(),
            mask: block.netmask(),
        }
    }
}

impl<'a> HyperV<'a> {
    /// Isoloom's own Debian VMs (router, tool shell) at these addresses: Debian 12's Hyper-V box.
    pub(crate) fn helper(env: &'a Environment, at: impl IntoIterator<Item = (&'a str, Ipv4Addr)>) -> Self {
        HyperV {
            names: env.names(),
            boxed: HyperVBox::Other {
                name: boxes::HYPERV_DEBIAN_12.0.into(),
                version: Some(boxes::HYPERV_DEBIAN_12.1.into()),
            },
            nics: at.into_iter().map(|(net, ip)| Nic::on(env, net, ip)).collect(),
            windows: false,
            nested: false,
            published: Vec::new(),
            tpm: None,
            keeps_hostname: false,
        }
    }

    /// The private switch of a network.
    fn switch(&self, net: &str) -> Value {
        crate::vagrantfile::host_name(&self.names.network(net))
    }

    /// The networks' switches, as a Ruby array.
    fn switches(&self) -> Value {
        Value::array(self.nics.iter().map(|n| self.switch(n.net)))
    }
}

/// The MAC address of a VM's adapter on a network under Hyper-V (and UTM): locally administered,
/// stable for the VM and the network, so the guest finds the adapter whatever it names it.
pub(super) fn mac(vm: &str, net: &str) -> [u8; 6] {
    let [a, b, c, d] = stable_hash::of(&format!("{vm}/{net}")).to_be_bytes();
    [0x02, 0x15, a, b, c, d]
}

/// A MAC address as Hyper-V's cmdlets and WMI write it: in capitals, `sep` between its bytes.
pub(super) fn hyperv_mac_text(mac: [u8; 6], sep: &str) -> String {
    mac.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(sep)
}

/// A MAC address as Linux writes it (`/sys/class/net/*/address`): lower case, `:` between its
/// bytes.
pub(super) fn linux_mac_text(mac: [u8; 6]) -> String {
    mac.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(":")
}

/// The VM `vm_name`'s Hyper-V provider block, then the triggers that give it its networks there.
/// Its adapters' MAC addresses are seeded by its name without the copy's key: the same in every
/// copy, each on its own copy's switches.
pub(crate) fn block(r: &mut Ruby, vm: &isoloom_plan::HostName, size: Size, hv: &HyperV) {
    let seed = vm.unkeyed();
    let vm_name = seed.as_str();
    r.block(Call::new("m.vm.provider").arg(Value::str("hyperv")), "v, o", |r| {
        match &hv.boxed {
            HyperVBox::Main => {}
            HyperVBox::Other { name, version } => {
                // Another box (or version) than the main one: the main one's pin isn't its.
                r.assign("o.vm.box", Value::str(name));
                r.assign("o.vm.box_version", Value::str(version.as_deref().unwrap_or(">= 0")));
            }
            HyperVBox::Missing => {
                r.comment("No Hyper-V build of this box is known: give one with `overrides.vagrant.machines.<machine>.boxes.hyperv`.");
            }
        }
        r.assign("v.vmname", crate::vagrantfile::host_name(vm));
        r.assign("v.cpus", size.cpus);
        r.assign("v.memory", size.mem);
        r.assign("v.linked_clone", true);
        // Vagrant waits for the address on its own there, 120 s by default, before it counts
        // `boot_timeout`: a sysprepped Windows box sets itself up and restarts first (minutes).
        r.assign("v.ip_address_timeout", super::BOOT_TIMEOUT);
        if hv.nested {
            super::nested::switch(r, super::provider::Provider::HyperV);
        }
        if hv.keeps_hostname {
            r.comment("Alpine sets a hostname by restarting every interface: SSH to it drops on Hyper-V.");
            r.assign("o.vm.hostname", Value::raw("nil"));
        }
        // Hyper-V reads only `bridge` here: the switch of the VM's first adapter.
        let first = Call::new("o.vm.network").arg(Value::str("private_network"));
        r.call(first.kw("bridge", Value::raw("HYPERV_SWITCH")));
    });
    triggers(r, vm_name, size.disk, hv);
}

/// `m.trigger.<when> :"VagrantPlugins::HyperV::Action::<action>", type: :action do |t|`: only
/// Hyper-V runs that action, so no other provider runs (or prints) the trigger.
fn trigger(r: &mut Ruby, when: &str, action: &str, body: impl FnOnce(&mut Ruby)) {
    let head = Call::new(format!("m.trigger.{when}"))
        .arg(Value::raw(format!(":\"VagrantPlugins::HyperV::Action::{action}\"")))
        .kw("type", Value::sym("action"));
    r.block(head, "t", body);
}

/// The switches before Vagrant picks the first adapter's, its disk grown (never shrunk) and the
/// adapters before the VM starts,
/// its addresses and its ports' relays once it answers, the relays gone with the VM and the
/// switches with the last one.
fn triggers(r: &mut Ruby, vm_name: &str, disk: Option<u32>, hv: &HyperV) {
    let switches = hv.switches();
    trigger(r, "before", "Configure", |r| {
        r.line(format_args!("t.ruby {{ |_, _| IsoloomHyperV.switches({switches}) }}"));
    });
    let nics = Value::array(
        hv.nics
            .iter()
            .map(|n| Value::array([hv.switch(n.net), Value::str(&hyperv_mac_text(mac(vm_name, n.net), ""))])),
    );
    let mut before_start = Vec::new();
    if let Some(gb) = disk {
        before_start.push(format!("IsoloomHyperV.grow(machine, {gb})"));
    }
    if !hv.nics.is_empty() {
        before_start.push(format!("IsoloomHyperV.attach(machine, {nics})"));
    }
    if let Some(t) = hv.tpm {
        before_start.push(format!("IsoloomHyperV.tpm(machine, {})", t == Tpm::Required));
    }
    if !before_start.is_empty() {
        trigger(r, "before", "StartInstance", |r| {
            r.line(format_args!("t.ruby {{ |_, machine| {} }}", before_start.join("; ")));
        });
    }
    if hv.nics.is_empty() && hv.published.is_empty() {
        return;
    }
    trigger(r, "after", "WaitForIPAddress", |r| {
        r.block("t.ruby", "_, machine", |r| {
            if !hv.nics.is_empty() {
                let (script, tag) = if hv.windows {
                    (windows_addresses(vm_name, &hv.nics), "PS1")
                } else {
                    (linux_addresses(vm_name, &hv.nics), "SH")
                };
                r.heredoc_argument("IsoloomHyperV.address(machine, ", ")", tag, &script);
            }
            if !hv.published.is_empty() {
                r.line(format_args!("IsoloomHyperV.ports(machine, {})", published(hv)));
            }
        });
    });
    let mut after_delete = Vec::new();
    if !hv.published.is_empty() {
        after_delete.push(format!("IsoloomHyperV.unports({})", published(hv)));
    }
    if !hv.nics.is_empty() {
        after_delete.push(format!("IsoloomHyperV.prune({switches})"));
    }
    if !after_delete.is_empty() {
        trigger(r, "after", "DeleteVM", |r| {
            r.line(format_args!("t.ruby {{ |_, _| {} }}", after_delete.join("; ")));
        });
    }
}

/// A VM's published ports, `[[guest, host], …]`.
fn published(hv: &HyperV) -> Value {
    Value::array(hv.published.iter().map(|(g, h)| Value::array([Value::from(*g), h.clone()])))
}

/// Where a Linux VM keeps the script that sets its addresses at boot ([`ENV_NET`]).
const ENV_NET_SCRIPT: &str = isoloom_spec::linux_config_path!("/env-net.sh");

/// The unit (systemd) or `local.d` script (OpenRC) that runs [`ENV_NET_SCRIPT`] at every boot.
const ENV_NET_UNIT: &str = "isoloom-env-net";

/// The script that sets a Linux VM's addresses at boot ([`ENV_NET_SCRIPT`]): each
/// adapter found by its MAC, its address set with `ip` (NetworkManager told to leave it
/// alone). Every network is tried; a missing adapter fails it.
pub(super) const ENV_NET: &str = "#!/bin/sh\n# This machine's addresses on the environment's networks (its hypervisor sets none), by adapter MAC.\nset_address() {\n  for d in /sys/class/net/*; do\n    [ \"$(cat \"$d/address\" 2>/dev/null)\" = \"$1\" ] || continue\n    IF=${d##*/}\n    if command -v nmcli >/dev/null; then nmcli device set \"$IF\" managed no 2>/dev/null || true; fi\n    ip link set \"$IF\" up\n    ip -4 addr show dev \"$IF\" | grep -q \" $2 \" || ip addr add \"$2\" dev \"$IF\"\n    return 0\n  done\n  echo \"isoloom: no network adapter with MAC $1\" >&2\n  return 1\n}\nrc=0\n";

/// Runs [`ENV_NET_SCRIPT`] at every boot: a systemd unit, or OpenRC's `local` on Alpine.
fn env_net_at_boot() -> String {
    format!(
        "if [ -d /run/systemd/system ]; then\n  cat > /etc/systemd/system/{ENV_NET_UNIT}.service <<'UNIT'\n[Unit]\nDescription=Isoloom: addresses on the environment networks\nAfter=network-pre.target NetworkManager.service systemd-networkd.service\nBefore=network-online.target isoloom-routes.service\n\n[Service]\nType=oneshot\nRemainAfterExit=yes\nExecStart={ENV_NET_SCRIPT}\n\n[Install]\nWantedBy=multi-user.target\nUNIT\n  systemctl daemon-reload\n  systemctl enable -q {ENV_NET_UNIT}.service\nelif command -v rc-update >/dev/null; then\n  printf '#!/bin/sh\\nexec {ENV_NET_SCRIPT}\\n' > /etc/local.d/{ENV_NET_UNIT}.start\n  chmod +x /etc/local.d/{ENV_NET_UNIT}.start\n  rc-update add local default >/dev/null\nfi\n"
    )
}

/// A Linux VM's adapters as [`ENV_NET`]'s callers write them: each adapter's MAC, the
/// `set_address` line of each, and NetworkManager's `unmanaged-devices` value for them all.
pub(super) struct Adapters {
    pub(super) macs: Vec<String>,
    pub(super) lines: String,
    pub(super) unmanaged: String,
}

/// [`Adapters`] of `nics`, `mac` giving each network's adapter MAC (each provider has its own).
pub(super) fn adapters(nics: &[Nic], mac: impl Fn(&str) -> String) -> Adapters {
    let macs: Vec<String> = nics.iter().map(|n| mac(n.net)).collect();
    let lines: Vec<String> = nics
        .iter()
        .zip(&macs)
        .map(|(n, m)| format!("set_address {m} {}/{} || rc=1\n", n.ip, n.len))
        .collect();
    let lines = lines.concat();
    let unmanaged = macs.iter().map(|m| format!("mac:{m}")).collect::<Vec<_>>().join(";");
    Adapters { macs, lines, unmanaged }
}

/// A Linux VM's addresses on its networks under Hyper-V (and UTM): [`ENV_NET_SCRIPT`] written,
/// run at every boot, and now.
pub(super) fn linux_addresses(vm_name: &str, nics: &[Nic]) -> String {
    let Adapters { macs, lines, unmanaged } = adapters(nics, |net| linux_mac_text(mac(vm_name, net)));
    let script = isoloom_spec::shell::heredoc(&format!("cat > {ENV_NET_SCRIPT}"), "NET", &format!("{ENV_NET}{lines}exit $rc\n"));
    format!(
        "set -e\nmkdir -p {CONFIG_DIR}\n{script}chmod +x {ENV_NET_SCRIPT}\n# NetworkManager would try DHCP there.\nif [ -d /etc/NetworkManager/conf.d ]; then\n  printf '[keyfile]\\nunmanaged-devices={unmanaged}\\n' > /etc/NetworkManager/conf.d/90-isoloom-env-net.conf\nfi\n{}{}{ENV_NET_SCRIPT}\n",
        networkd_addresses(nics, &macs),
        env_net_at_boot()
    )
}

/// The addresses as systemd-networkd's own (`/etc/systemd/network/05-isoloom-env-net-<n>.network`,
/// ahead of a box's catch-all such as netplan's `10-netplan-all.network`), where networkd manages
/// the adapters: networkd drops an address it didn't set whenever it restarts, which Vagrant's
/// hostname step does on a Debian or Ubuntu box right after the address was set, leaving the VM
/// off its networks. Harmless where networkd doesn't run.
fn networkd_addresses(nics: &[Nic], macs: &[String]) -> String {
    let files: Vec<String> = nics
        .iter()
        .zip(macs)
        .enumerate()
        .map(|(i, (n, m))| {
            format!(
                "  printf '[Match]\\nMACAddress={m}\\n\\n[Network]\\nAddress={}/{}\\nDHCP=no\\nLinkLocalAddressing=no\\nIPv6AcceptRA=no\\n' > /etc/systemd/network/05-isoloom-env-net-{i}.network\n",
                n.ip, n.len
            )
        })
        .collect();
    let files = files.concat();
    format!(
        "# systemd-networkd would drop the addresses on its next restart.\nif [ -d /etc/systemd/network ]; then\n{files}  networkctl reload 2>/dev/null || true\nfi\n"
    )
}

/// A Windows VM's addresses on its networks under Hyper-V (and UTM): each adapter found by the MAC
/// Isoloom gives it ([`super::windows::static_addresses`]).
pub(super) fn windows_addresses(vm_name: &str, nics: &[Nic]) -> String {
    let nics: Vec<_> = nics
        .iter()
        .map(|n| (Adapter::Mac(hyperv_mac_text(mac(vm_name, n.net), ":")), n.ip, n.mask))
        .collect();
    super::windows::static_addresses(&nics)
}

/// Why this environment's VMs can't all boot on Hyper-V, if they can't: the first machine whose
/// OS has no known Hyper-V box and whose spec gives none.
pub(crate) fn refusal(env: &Environment) -> Option<String> {
    env.machines.iter().filter_map(|(name, mp)| Vm::of(name, mp)).find_map(|vm| {
        let b = boxes::vagrant(vm)?;
        (b.hyperv == HyperVBox::Missing).then(|| {
            format!(
                "machine `{}`: `{}` has no known Hyper-V build of its box; give one with `overrides.vagrant.machines.{}.boxes.hyperv`",
                vm.name, vm.os, vm.name
            )
        })
    })
}

#[cfg(test)]
mod tests {
    use super::{hyperv_mac_text, linux_mac_text, mac};

    #[test]
    fn macs_are_local_stable_and_differ_by_vm_and_network() {
        let a = mac("lab-web", "front");
        assert_eq!(a, mac("lab-web", "front"));
        assert_eq!(&a[..2], &[0x02, 0x15]);
        assert_ne!(a, mac("lab-web", "back"));
        assert_ne!(a, mac("lab-db", "front"));
        assert_eq!(linux_mac_text([0x02, 0x15, 0xab, 0, 1, 0xff]), "02:15:ab:00:01:ff");
        assert_eq!(hyperv_mac_text([0x02, 0x15, 0xab, 0, 1, 0xff], ""), "0215AB0001FF");
    }
}
