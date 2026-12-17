//! What every target that runs the machines as containers shares, whichever backend writes the
//! files (Compose, Kubernetes) or builds the host they run on (a cloud VM, a local VM): the
//! images Isoloom brings and the readiness probe here; the one-shot jobs' names (`jobs`); the project files read into Compose's environment
//! (`project_files`); where the containers' host folders are bound from ([`host_folders`]); the size of the VM the containers run on (`host`). Pure functions over the spec and
//! the plan.

mod host;
pub mod host_folders;
mod jobs;
mod project_files;

pub use host::HostSize;
pub use jobs::init_names;
pub use project_files::{copied_from_project, host_environment, project_variables, variable};

use isoloom_plan::checks::Position;
use isoloom_plan::{Health, HealthTest};
use isoloom_spec::model::Machine;

/// The check runner: a small image with `sh`, `curl` and busybox `nc`. Each helper image is pinned
/// by the digest of its multi-arch index: what runs never changes under a tag.
pub const CHECK_IMAGE: &str = "curlimages/curl:8.22.0@sha256:58adaa4e8dca9c988bae2aba4ab3434a0bb2da16bbe3f92dec39ec7785166777";

/// A static busybox Isoloom brings into every machine with services, so its probe needs
/// nothing from the machine's image (distroless and `scratch` images have no shell).
pub const PROBE_IMAGE: &str = "busybox:1.37.0-musl@sha256:f6a95d611e0a8780fabdb2aec43e31275b2720dfefa3e41b16835bfc42454478";
/// Where a machine sees that busybox (read-only).
pub const PROBE_DIR: &str = "/.isoloom-probe";

/// A small image with busybox `ip`, for the router, route sidecars and the stand-in.
pub const UTILITY_IMAGE: &str = "alpine:3.24@sha256:f59abe656b692d901e184be3445e084786602108599d2a51d229c0f5a48c71bf";

/// A TCP probe for each service port but the dormant ones, run by Isoloom's own busybox (see
/// [`PROBE_IMAGE`]).
#[must_use]
pub fn probe(m: &Machine) -> String {
    m.ready_ports()
        .iter()
        .map(|port| format!("{PROBE_DIR}/busybox nc -z -w 2 127.0.0.1 {port}"))
        .collect::<Vec<_>>()
        .join(" && ")
}

/// Everything a machine's readiness checks, as one line for Isoloom's busybox `sh`: its ports
/// ([`probe`]), then its own healthcheck (`health`; a page through busybox `wget`), grouped so
/// its own `||` stays its own. Empty when there is neither.
#[must_use]
pub fn ready_test(m: &Machine, health: Option<&Health>) -> String {
    let own = health.map(|h| format!("( {} )", h.shell_test(&format!("{PROBE_DIR}/busybox wget"))));
    [probe(m)].into_iter().filter(|t| !t.is_empty()).chain(own).collect::<Vec<_>>().join(" && ")
}

/// A TCP probe for each service port but the dormant ones, with what the machine's image has, as
/// Compose's own healthchecks are written: its `nc`, else bash's `/dev/tcp`. For the targets that
/// bring no busybox of their own (Compose).
#[must_use]
pub fn image_probe(m: &Machine) -> String {
    m.ready_ports()
        .iter()
        .map(|port| {
            let script = isoloom_spec::shell::quote(&format!("exec 3<>/dev/tcp/127.0.0.1/{port}"));
            format!("( nc -z -w 2 127.0.0.1 {port} 2>/dev/null || bash -c {script} 2>/dev/null )")
        })
        .collect::<Vec<_>>()
        .join(" && ")
}

/// Everything a machine's readiness checks, as one `sh` line with the image's own tools: its
/// ports ([`image_probe`]), then its own healthcheck (a page through the image's `wget`, else its
/// `curl`, else bash's `/dev/tcp`: `bash_http_get`). Empty when there is neither.
#[must_use]
pub fn image_ready_test(m: &Machine, health: Option<&Health>) -> String {
    let own = health.map(|h| match &h.test {
        HealthTest::Http { port, path } => {
            let (url, t) = (format!("http://127.0.0.1:{port}{path}"), h.timeout);
            let bash = isoloom_spec::shell::quote(&bash_http_get(*port, path));
            format!("( wget -q -O /dev/null -T {t} {url} 2>/dev/null || curl -fsS -o /dev/null -m {t} {url} 2>/dev/null || bash -c {bash} 2>/dev/null )")
        }
        HealthTest::Command(c) => format!("( {} )", c.shell_line()),
    });
    [image_probe(m)]
        .into_iter()
        .filter(|t| !t.is_empty())
        .chain(own)
        .collect::<Vec<_>>()
        .join(" && ")
}

/// A bash script that asks for a page over `/dev/tcp` and passes when it answers 2xx or 3xx, as
/// `wget` and `curl -f` do: for an image with neither (a bare Debian with Python added).
fn bash_http_get(port: u16, path: &str) -> String {
    let path = isoloom_spec::shell::quote(path);
    format!(
        "exec 3<>/dev/tcp/127.0.0.1/{port} && printf 'GET %s HTTP/1.0\\r\\nHost: 127.0.0.1\\r\\n\\r\\n' {path} >&3 && read -r _ code _ <&3 && case $code in [23]??) ;; *) exit 1 ;; esac"
    )
}

/// The name of the runner of a machine's `exec` checks, `isoloom-exec-<machine>`: under
/// Isoloom's own prefix, since a position's runner is named after its machine, which never takes
/// it.
#[must_use]
pub fn exec_runner_name(machine: &str) -> String {
    format!("isoloom-exec-{machine}")
}

/// The script of the runner of a machine's `exec` checks ([`exec_runner_name`]), in
/// `.isoloom/docker/checks/`: piped into the machine (`docker compose exec -T <machine> sh -s <
/// isoloom-exec-<machine>.sh`).
#[must_use]
pub fn exec_runner(machine: &str) -> String {
    format!("{}.sh", exec_runner_name(machine))
}

/// The prefix of every check runner's service ([`check_runner`]).
pub(crate) const CHECK_RUNNER_PREFIX: &str = "isoloom-check";

/// The check runner of a position: `isoloom-check` where a user stands (`default`),
/// `isoloom-check-<position>` for the others. The one rule the Compose services and the resolved
/// snapshot name them by.
#[must_use]
pub fn check_runner(pos: &Position, default: &Position) -> String {
    if pos == default {
        CHECK_RUNNER_PREFIX.to_owned()
    } else {
        format!("{CHECK_RUNNER_PREFIX}-{}", pos.id())
    }
}

/// Isoloom's outputs a Docker host VM gets with the project (`cloud-docker`): the `docker`
/// target's Compose file's folder and the configuration files it mounts.
pub const COMPOSE_OUTPUTS: [&str; 2] = [".isoloom/docker", crate::configure::DIR];

/// The VM the containers run in (`cloud-docker`'s): Isoloom's own, under the prefix an
/// environment's machines can't take, so it never collides with one (a machine named `docker`
/// included).
pub const DOCKER_HOST: &str = "isoloom-docker-host";

#[cfg(test)]
mod tests;
