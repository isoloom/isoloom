//! Isoloom's Docker Compose backend: the Compose file the `docker` and `hosted` targets run (and
//! the Docker-on-a-VM targets carry), at `.isoloom/docker/compose.yml`, with the files it mounts.
//!
//! - Each network becomes a Compose network with its subnet (Docker at `.1`, or at the last
//!   address when a machine is the network's gateway); `internet: false` makes it `internal`
//!   when nothing routes between networks.
//! - A machine that is a network's gateway gets forwarding and `NET_ADMIN`; the machines
//!   behind it route everything through it (in a sidecar, once it answers).
//! - Each machine becomes a service with its fixed address on every network; services find
//!   each other by name (Compose DNS).
//! - Machines with services get a healthcheck (a TCP probe, and the machine's own `healthcheck`
//!   beside it), so `depends_on` waits for them to answer and `docker compose up --wait` means
//!   "everything answers". It is written as Compose's own are, with the image's tools (`nc` or
//!   bash for a port, `wget` or `curl` for a page); a machine's own `test` as a program and its
//!   arguments runs as it is, for an image with no shell.
//! - The set-up jobs no machine waits for are labelled `isothrum.job` and started after the rest,
//!   then waited for with Compose's `wait` (`start`).
//! - `init:` scripts run once, in one-shot containers of the machine's image on its networks,
//!   after it answers; machines depending on it wait for them to finish.
//! - Inputs become environment variables read from the shell (`${NAME:-}`), only on the
//!   machines that list them.
//! - Checks run in a `check` profile, one runner per position (`isoloom-check` where a user
//!   stands, `isoloom-check-<machine>` for the others), each a sh script in `checks/`.
//! - A service's `publish` port is published on the host's loopback (127.0.0.1) only, on an
//!   ephemeral host port Docker picks, so two environments publishing the same port never collide; the
//!   runner reads the real port back from `docker compose ps`. `ISOLOOM_PUBLISH_ADDRESS`
//!   overrides the address and `ISOLOOM_PUBLISH_FIXED` pins the host port to `publish` (both
//!   set inside the cloud VMs, where the environment is alone and that fixed port is forwarded
//!   from loopback).
//! - `volumes:` become named volumes: they survive re-creating a container, and go with
//!   `docker compose down -v`.
//! - Network appliances (`docker.appliance`) run router and switch OSes in containers, wired
//!   the way their image expects.
//!
//! It sits with the other backends, above the rendering layer (`isoloom-render`) and below the
//! targets' registry (`isoloom-targets`), and depends on no other backend: [`ComposeBackend`]
//! renders a planned [`Environment`](isoloom_plan::Environment), purely, into files, through
//! typed Compose structs.
//!
//! # Example
//!
//! ```
//! use isoloom_compose::ComposeBackend;
//! use isoloom_plan::{Environment, Lab};
//! use isoloom_render::backend::Backend;
//! use isoloom_spec::model::Target;
//!
//! let lab = Lab::new(isoloom_spec::parse(
//!     "version: 1
//! name: hello
//! networks: { lan: { cidr: 10.9.0.0/24 } }
//! machines:
//!   web: { networks: { lan: 10 }, ports: { web: 80 }, app: { image: nginx } }
//! ",
//! )?);
//! let env = lab.plan(&lab.for_target(Target::Docker), Target::Docker, None)?;
//! let files = ComposeBackend::DOCKER.render(&env)?;
//! let compose = files.iter().find(|f| f.path == ".isoloom/docker/compose.yml").ok_or("no Compose file")?;
//! assert!(compose.contents.contains("ipv4_address: 10.9.0.10"));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod appliances;
mod backend;
mod check_runners;
mod error;
mod file;
mod images;
mod in_vm;
mod interpolation;
mod ipv6;
mod labels;
mod layout;
mod machine;
mod names;
mod networks;
mod outside;
mod render;
mod router;
mod sidecars;
mod start;
mod storage;
#[cfg(test)]
mod testing;
mod trunks;

pub use backend::{ComposeBackend, capabilities_on_a_vm};
pub use error::{Error, Result};
pub use in_vm::{VmStart, vm_start};
