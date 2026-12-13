//! The targets an environment can be rendered for, and the shapes of machine they accept.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Where an environment can run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Target {
    /// Containers on the user's Docker.
    Docker,
    /// A hosting service runs the Docker shape for the user.
    Hosted,
    /// Docker on one cloud VM.
    CloudDocker,
    /// The containers on a cloud's managed container service, with no VM to keep.
    CloudContainer,
    /// The containers on a Kubernetes cluster.
    Kubernetes,
    /// One local VM per machine (Vagrant).
    Vagrant,
    /// Docker on one VM Vagrant builds: on this computer, or on a server Vagrant reaches (a
    /// standalone ESXi host).
    VagrantDocker,
    /// One VM per machine on the user's Proxmox.
    Proxmox,
    /// One VM per machine on the user's standalone ESXi host (Terraform, no vCenter).
    Esxi,
    /// One VM per machine on the user's XCP-ng host, reached through its own API (XAPI), with
    /// no Xen Orchestra.
    XcpNg,
    /// One cloud VM per machine.
    CloudVm,
    /// Machines that already exist, reached over SSH at the addresses the spec gives
    /// (`machines.*.external`): nothing is created, everything else applies.
    External,
}

impl Target {
    /// Every target, in the order they are listed (`isoloom targets`, the snapshot).
    pub const ALL: [Target; 12] = [
        Target::Docker,
        Target::Hosted,
        Target::CloudDocker,
        Target::CloudContainer,
        Target::Kubernetes,
        Target::Vagrant,
        Target::VagrantDocker,
        Target::Proxmox,
        Target::Esxi,
        Target::XcpNg,
        Target::CloudVm,
        Target::External,
    ];

    /// The implementation every machine needs for this target.
    #[must_use]
    pub fn needs(self) -> Shape {
        match self {
            Target::Docker | Target::Hosted | Target::CloudDocker | Target::VagrantDocker | Target::CloudContainer | Target::Kubernetes => Shape::Docker,
            Target::Vagrant | Target::Esxi | Target::XcpNg | Target::CloudVm => Shape::Vm,
            Target::Proxmox => Shape::VmOrLxc,
            Target::External => Shape::External,
        }
    }

    /// The target's name on the command line and in its folder under `.isoloom/`.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Target::Docker => "docker",
            Target::Hosted => "hosted",
            Target::CloudDocker => "cloud-docker",
            Target::CloudContainer => "cloud-container",
            Target::Kubernetes => "kubernetes",
            Target::Vagrant => "vagrant",
            Target::VagrantDocker => "vagrant-docker",
            Target::Proxmox => "proxmox",
            Target::Esxi => "esxi",
            Target::XcpNg => "xcp-ng",
            Target::CloudVm => "cloud-vm",
            Target::External => "external",
        }
    }
}

/// The two ways a machine can be produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// A `docker:` block: a container.
    Docker,
    /// A `vm:` block: a virtual machine.
    Vm,
    /// A `vm:` block, or a `docker:` one that may run as an LXC container (`docker.lxc`).
    VmOrLxc,
    /// An `external` block: the machine exists already.
    External,
}

impl Shape {
    /// The spec key that gives a machine this shape, as a refusal names it (`docker`, `vm`).
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Shape::Docker => "docker",
            Shape::Vm => "vm",
            Shape::VmOrLxc => "docker.lxc` or `vm",
            Shape::External => "external",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shape_names_the_keys_a_refusal_quotes() {
        let quoted = [Shape::Docker, Shape::Vm, Shape::VmOrLxc, Shape::External].map(|s| format!("`{}`", s.key()));
        assert_eq!(quoted, ["`docker`", "`vm`", "`docker.lxc` or `vm`", "`external`"]);
    }
}
