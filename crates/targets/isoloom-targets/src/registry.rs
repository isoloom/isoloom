//! The registry of backends, one per target: Compose, Kubernetes, external (Ansible), Vagrant,
//! Proxmox, ESXi, XCP-ng, cloud-vm, cloud-docker and vagrant-docker. Every target
//! renders the plan through the backend registered for it.

use isoloom_ansible::ExternalBackend;
use isoloom_compose::ComposeBackend;
use isoloom_kubernetes::KubernetesBackend;
use isoloom_render::backend::Backend;
use isoloom_spec::model::Target;
use isoloom_terraform::{CloudContainerBackend, CloudVmBackend, EsxiBackend, ProxmoxBackend, XcpNgBackend};
use isoloom_vagrant::VagrantBackend;

use crate::composite::{CloudDockerBackend, VagrantDockerBackend};

static DOCKER: ComposeBackend = ComposeBackend::DOCKER;
static HOSTED: ComposeBackend = ComposeBackend::HOSTED;
static CLOUD_DOCKER: CloudDockerBackend = CloudDockerBackend;
static KUBERNETES: KubernetesBackend = KubernetesBackend;
static VAGRANT: VagrantBackend = VagrantBackend;
static VAGRANT_DOCKER: VagrantDockerBackend = VagrantDockerBackend;
static PROXMOX: ProxmoxBackend = ProxmoxBackend;
static ESXI: EsxiBackend = EsxiBackend;
static XCP_NG: XcpNgBackend = XcpNgBackend;
static CLOUD_VM: CloudVmBackend = CloudVmBackend;
static CLOUD_CONTAINER: CloudContainerBackend = CloudContainerBackend;
static EXTERNAL: ExternalBackend = ExternalBackend;

/// The backend of `target`: every target has one.
#[must_use]
pub fn backend(target: Target) -> &'static dyn Backend {
    match target {
        Target::Docker => &DOCKER,
        Target::Hosted => &HOSTED,
        Target::CloudDocker => &CLOUD_DOCKER,
        Target::CloudContainer => &CLOUD_CONTAINER,
        Target::Kubernetes => &KUBERNETES,
        Target::Vagrant => &VAGRANT,
        Target::VagrantDocker => &VAGRANT_DOCKER,
        Target::Proxmox => &PROXMOX,
        Target::Esxi => &ESXI,
        Target::XcpNg => &XCP_NG,
        Target::CloudVm => &CLOUD_VM,
        Target::External => &EXTERNAL,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_targets_backend_renders_that_target() {
        for t in Target::ALL {
            assert_eq!(backend(t).target(), t);
        }
    }
}
