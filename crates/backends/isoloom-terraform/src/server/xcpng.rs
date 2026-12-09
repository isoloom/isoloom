//! The `xcp-ng` target: Terraform for the `xenserver/xenserver` provider, in
//! `.isoloom/xcp-ng/main.tf`, for an XCP-ng host reached through its own API (XAPI), with no Xen
//! Orchestra; rendered from the plan through the VM core.
//!
//! The provider makes the VMs and their disks, and nothing else the environment needs: it has no
//! private network, uploads no image, and gives a VM no cloud-init. The module does those on the
//! host itself, over SSH as its root user (`host`): XAPI's own command line (`xe`) in its control
//! domain, each a `terraform_data` that undoes what it made when it is destroyed.
//!
//! - Each network is a private network of the host (no physical interface): networks never share
//!   a layer 2 segment, and nothing leaves the host but through the router. A network's `mtu` is
//!   its own. An outside network is an existing network of the host (`external`, by its name
//!   label).
//! - A router VM sits on the host's own network (`uplink_network`, DHCP) and on every network at
//!   its router address, as on Proxmox and ESXi: it forwards between networks with the `reach`
//!   rules, forwards the published ports and gives the machines the internet (NAT). It reports its
//!   uplink address to XAPI itself (Debian has no Xen guest agent): the provider waits for it.
//!   Once the machines are set up, the module's seal closes the internet to the `internet: false`
//!   networks at the router.
//! - Each machine is a VM with a disk of its own, filled from its OS's cloud image (`images`,
//!   Debian's own by default: downloaded once onto the host, checked against Debian's SHA-512),
//!   and a small second disk with its cloud-init seed (`NoCloud`: its name, its addresses matched by
//!   MAC, its `isoloom` user). The host starts it once both are written. Terraform then sets it up
//!   over SSH through the router: the core's Linux transport (`remote-exec`), the project
//!   uploaded, then its steps from the plan.
//! - The controller, when the environment has playbooks, is the core's controller over SSH
//!   through the router, with the same inventory as Proxmox and ESXi.
//! - The host, its storage repository, the uplink network and a `slot` (unique per environment
//!   on the host: it names the networks, the disks and the VMs, and makes the MACs) are
//!   variables.
//! - Machines are reached through the router (`ssh -J isoloom@<address>`): the `machines` output
//!   gives their addresses, and the check runners in `.isoloom/xcp-ng/checks/<position>.sh` are
//!   piped to them over SSH through the router.
//! - A Linux machine's secrets and inputs as files come from the module's variables (sensitive
//!   ones for the secrets), written by cloud-init from its seed; Terraform keeps them in its
//!   state, as it does every variable. Windows machines, data disks and a boot of a machine's own
//!   beyond its firmware are refused.

mod base;
mod boot;
mod guest;
mod host;
mod machines;
mod networks;
mod router;

use isoloom_plan::{Capabilities, Environment, Feature, Vm};
use isoloom_render::Error as RenderError;
use isoloom_render::backend::{Backend, Files};
use isoloom_spec::images::is_windows;
use isoloom_spec::model::Target;

use super::Parts;
use crate::limits::Limits;
use crate::module::{ProjectCopy, Usage};
use crate::server::PinnedImage;

/// The OS of the router and the controller.
const SERVICE_OS: &str = "debian-12";

/// A VM's network interfaces, at most: XAPI's limit for an HVM guest.
const MAX_NICS: usize = 7;

/// What XCP-ng can't host.
const LIMITS: Limits = Limits {
    arm64: Some("XCP-ng runs x86-64 VMs only"),
    gateways: Some("Isoloom routes no network through a `gateway` machine on XCP-ng"),
    playbook_checks: None,
    tc: None,
    ipv6: None,
};

/// Debian's own cloud images: the default `images`, pinned to a dated build (never the floating
/// `latest`), each the raw disk in its `.tar.xz` with the SHA-512 Debian publishes for it. The
/// host downloads each once and checks it before any disk is filled from it.
fn default_image(os: &str) -> Option<PinnedImage> {
    Some(match os {
        "debian-12" => PinnedImage::sha512(
            "https://cloud.debian.org/images/cloud/bookworm/20261015-2632/debian-12-genericcloud-amd64-20261015-2632.tar.xz",
            "ce9ee387e607771f995a891b76b2ae7bc5ea7f0a42c90741c05d4d129006fd4777b5f377b9a369843fbef4d5b4e2b800f0a4942c856be6ee3fa85610e20e2cb0",
        ),
        "debian-13" => PinnedImage::sha512(
            "https://cloud.debian.org/images/cloud/trixie/20261015-2632/debian-13-genericcloud-amd64-20261015-2632.tar.xz",
            "314cdffb7fb988d27942dd1731a605fa97a5cd812a9a6d2f4e9e9d110f62a0cb8dc73467b4546d3c2ca8a6e638411a8864b69e0ab1f9cfe32ad10e46b43efd7e",
        ),
        _ => return None,
    })
}

/// The OSes a machine can run: Debian's, from its own cloud images.
const LINUX: [&str; 2] = ["debian-12", "debian-13"];

/// Why XCP-ng can't run this environment, if it can't: its limits, then a machine on Windows or
/// on an OS with no image here, a boot of its own XCP-ng has no setting for, more networks than
/// a VM has interfaces for, and secrets it can't write.
fn refusal(env: &Environment) -> Option<String> {
    LIMITS
        .refusal(env)
        .or_else(|| {
            env.vms()
                .find(|vm| is_windows(vm.os))
                .map(|Vm { name, .. }| format!("machine `{name}` runs Windows, and the xcp-ng target sets up Linux VMs only"))
        })
        .or_else(|| {
            super::without_image(env, |os, _| LINUX.contains(&os))
                .map(|(name, os)| format!("machine `{name}`: no XCP-ng image for `{os}` (Debian 12 and 13, from Debian's cloud images)"))
        })
        .or_else(|| boot::refusal(env))
        .or_else(|| interfaces(env))
        .or_else(|| super::secrets_refusal(env))
}

/// Why a VM would have more interfaces than XCP-ng gives it, if one would: the router needs one
/// per network and its uplink, a machine one per network it joins, outside ones included.
fn interfaces(env: &Environment) -> Option<String> {
    if env.networks.len() >= MAX_NICS {
        return Some(format!(
            "{} networks: an XCP-ng VM has at most {MAX_NICS} network interfaces, and the router needs one per network and its uplink",
            env.networks.len()
        ));
    }
    env.vms()
        .find(|Vm { plan: mp, .. }| mp.addresses.len() + mp.outside.len() > MAX_NICS)
        .map(|Vm { name, .. }| format!("machine `{name}`: an XCP-ng VM has at most {MAX_NICS} network interfaces"))
}

/// The `xcp-ng` backend.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct XcpNgBackend;

impl Backend for XcpNgBackend {
    fn target(&self) -> Target {
        Target::XcpNg
    }

    /// What a server target gives (`crate::server::features`), but a bridged network and data
    /// disks: an outside network is an existing one of the host, and a VM's disks are its own
    /// and its seed's. The rest (own images, TPM, GPUs, nesting, rate limits) is refused.
    fn capabilities(&self) -> Capabilities {
        Capabilities::of(super::features().filter(|f| !matches!(f, Feature::BridgedNetworks | Feature::DataDisks | Feature::RawDisks)))
    }

    fn render(&self, env: &Environment) -> std::result::Result<Files, RenderError> {
        PARTS.render(&self.capabilities(), env)
    }

    fn refusal(&self, env: &Environment) -> Option<String> {
        PARTS.refusal(&self.capabilities(), env)
    }
}

/// The module: its base (settings, networks, images), the router, the machines, the controller,
/// the outputs.
const PARTS: Parts = Parts {
    target: Target::XcpNg,
    refusal,
    usage: |folder| Usage {
        before: "# Needs:  the XCP-ng host lets ssh_public_key in as root over SSH (its control domain sets up the networks, images and seeds)\n# Auth:   export TF_VAR_xcpng_password=<password> (from the environment: never on a command line)\n",
        apply: " -var xcpng_host=<host>",
        ..Usage::with_key(folder, "")
    },
    copy: ProjectCopy::Archive,
    base: base::blocks,
    router: router::blocks,
    guests: machines::guests,
    outputs: router::outputs,
};

#[cfg(test)]
mod tests;
