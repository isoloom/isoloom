//! The router, as on Proxmox and ESXi: a Debian VM on the host's own network (`uplink_network`,
//! DHCP) and on every network at its router address, forwarding between networks with the
//! `reach` rules and to the internet (the same ruleset), and keeping the sealed one beside it
//! from its first boot. Debian has no Xen guest agent, so the router reports its uplink address
//! to XAPI itself, through xenstore (`attr/vif/<n>/ipv4/0`, what a guest agent writes), at every
//! boot: the provider starts it and waits for that address, where the published ports are
//! reached and through which Terraform and the runner reach the machines. Once the machines are
//! set up, the module's seal applies the sealed ruleset over SSH, which closes the internet to the
//! `internet: false` networks (`crate::server::router`).

use crate::hcl_builder::{BinaryOperator, Block, Module, Template, binary, reference, string};
use isoloom_plan::Environment;
use isoloom_spec::model::Target;

use super::SERVICE_OS;
use super::networks::uuid;
use crate::machine::cloud_init::file;
use crate::server::guest::{Guest, router_nics};
use crate::server::router::Platform;

/// How long the provider waits for the router's uplink address: its first boot installs
/// xenstore's tools before it reports it.
const ADDRESS_WAIT_SECS: u64 = 900;

/// Where the router keeps the script reporting its addresses to XAPI.
const REPORT: &str = "/usr/local/sbin/isoloom-report-address";

/// The script: each interface's address (`eth<n>` is interface `n`, as the seed names them),
/// as a Xen guest agent writes it, the uplink's once DHCP gave it one. XAPI reads them from
/// xenstore, and the provider waits for every interface's.
const REPORT_SCRIPT: &str = r#"#!/bin/sh
# Each interface's address, as a Xen guest agent reports it: XAPI reads it from xenstore.
address() { ip -4 -o addr show dev "$1" scope global | awk '{print $4}' | cut -d/ -f1 | head -n 1; }
for _ in $(seq 1 60); do
  [ -n "$(address eth0)" ] && break
  sleep 2
done
[ -n "$(address eth0)" ] || exit 1
for dev in /sys/class/net/eth*; do
  n=${dev##*/eth}
  a=$(address "eth$n")
  [ -n "$a" ] && xenstore-write "attr/vif/$n/ipv4/0" "$a"
done
xenstore-write data/updated 1
"#;

/// Its unit, run at every boot once the network is up.
const REPORT_UNIT: &str = "/etc/systemd/system/isoloom-report-address.service";

/// The router's VM.
pub(super) fn blocks(env: &Environment, module: &mut Module) {
    let platform = Platform {
        packages: &["xenstore-utils"],
        networks: vec![
            file(REPORT, Some("0755"), string(REPORT_SCRIPT)),
            file(
                REPORT_UNIT,
                None,
                string(format!(
                    "[Unit]\nDescription=Report the uplink address to XAPI\nWants=network-online.target\nAfter=network-online.target\n\n[Service]\nType=oneshot\nExecStart={REPORT}\n\n[Install]\nWantedBy=multi-user.target\n"
                )),
            ),
        ],
        up: &["systemctl enable --now isoloom-report-address.service"],
        ..Platform::default()
    };
    let config = crate::server::router::cloud_config(env, platform);
    let nics = router_nics(env, reference("local.uplink"), uuid);
    let guest = Guest::router(SERVICE_OS, nics, config.document(), ADDRESS_WAIT_SECS, Vec::new());
    let sealed = if crate::seal::any(env) {
        " The module's seal (isoloom_seal) closes the internet to the internet: false networks once the machines are set up."
    } else {
        ""
    };
    guest.blocks(
        &env.name,
        &format!("The router: forwards between networks with the reach rules, and to the internet.{sealed} It reports its uplink address itself."),
        module,
    );
}

/// The outputs: the server router's, from the uplink address it reported, failing the apply when
/// it reported none.
pub(super) fn outputs(env: &Environment, module: &mut Module) {
    let address = || reference("xenserver_vm.isoloom_router.default_ip");
    let message = Template::text("The router reported no address on the uplink network `")
        .with_expr(reference("var.uplink_network"))
        .with_text("`: give it an uplink with DHCP and the internet (`uplink_network`).");
    module.block(Block::builder("locals").add_attribute(("router_address", address())).build());
    module.block(
        Block::builder("check")
            .add_label("router_address")
            .add_block(
                Block::builder("assert")
                    .add_attribute(("condition", binary(address(), BinaryOperator::NotEq, string(""))))
                    .add_attribute(("error_message", message.into_expression()))
                    .build(),
            )
            .build(),
    );
    crate::server::router::outputs(env, Target::XcpNg, module);
}
