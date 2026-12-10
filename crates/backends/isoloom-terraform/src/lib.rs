//! The Terraform backends of Isoloom: an environment's plan ([`isoloom_plan::Environment`])
//! rendered as Terraform modules, with the crate's own HCL builder.
//!
//! - **Server targets**: `proxmox` ([`ProxmoxBackend`]), a standalone ESXi host
//!   ([`EsxiBackend`]) and an XCP-ng host ([`XcpNgBackend`]), each environment behind a router
//!   VM of its own.
//! - **Cloud targets**: `cloud-vm` ([`CloudVmBackend`]), one cloud VM per machine and a module
//!   per [`Cloud`] ([`CloudVmModule`] renders one).
//! - **The Terraform halves of the composite targets** `isoloom-targets` puts together: the
//!   Docker host on each cloud for `cloud-docker` ([`cloud_docker_modules`]).
//!
//! Every VM target sets its machines up through one core (a cloud machine's own user data,
//! cloud-init, `remote-exec` over SSH, WinRM, cloudbase-init, the Ansible controller), so a step
//! of the plan is written once for all of them. The crate sits above `isoloom-render` and below `isoloom-targets`, and depends
//! on no other backend.
//!
//! ```
//! use isoloom_plan::{Environment, Lab};
//! use isoloom_render::backend::Backend;
//! use isoloom_spec::model::Target;
//! use isoloom_terraform::ProxmoxBackend;
//!
//! let lab = Lab::new(isoloom_spec::parse(
//!     "version: 1\nname: lab\nnetworks:\n  lan: { cidr: 10.9.0.0/24 }\nmachines:\n  web: { networks: { lan: 10 }, os: debian@12, app: { steps: [{ run: web.sh }] } }\n",
//! )?);
//! let env = lab.plan(&lab.for_target(Target::Proxmox), Target::Proxmox, None)?;
//! let files = ProxmoxBackend.render(&env)?;
//! assert!(files.iter().any(|f| f.path == ".isoloom/proxmox/main.tf"));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

#![cfg_attr(
    all(test, not(windows)),
    expect(
        clippy::disallowed_methods,
        reason = "the tests run what the crate renders (sh, pwsh) to check it: test code, not an adapter"
    )
)]

mod checks;
mod cloud;
mod consoles;
mod docker_host;
mod error;
mod hcl_builder;
mod limits;
mod machine;
mod module;
#[cfg(feature = "paas")]
mod paas;
mod ready;
mod seal;
mod server;
mod target;
#[cfg(test)]
mod testing;

pub use cloud::Cloud;
pub use cloud::container::{CLOUDS as CLOUD_CONTAINER_CLOUDS, CloudContainerBackend, CloudContainerModule};
pub use cloud::docker::{Host as CloudDockerHost, modules as cloud_docker_modules, refusal as cloud_docker_refusal, refusals as cloud_docker_refusals};
pub use cloud::vm::{CloudVmBackend, CloudVmModule};
pub use error::{Error, Result};
pub use server::esxi::EsxiBackend;
pub use server::proxmox::ProxmoxBackend;
pub use server::xcpng::XcpNgBackend;

/// The HCL string literal the modules hold for `text` (`"..."`: quotes, backslashes and line
/// breaks escaped, `${` and `%{` made literal), as Vagrant's `ruby_quote` is for Ruby: what the
/// quoting properties and the fuzz target read back.
#[must_use]
pub fn hcl_quote(text: &str) -> String {
    hcl_builder::quote(text)
}
