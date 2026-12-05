//! A machine's task definition: its own container, after the ones that prepare it.
//!
//! - `isoloom-probe` copies Isoloom's static busybox into a volume the machine sees read-only at
//!   [`PROBE_DIR`]: its health check runs with it, whatever the machine's image holds.
//! - `isoloom-files` places the machine's files and secrets. A task mounts nothing from a host,
//!   so each folder that gets a file is a volume of the task: this container runs the machine's
//!   own image, copies what the image has in that folder into the volume (a volume hides it),
//!   then writes each file with its owner and mode. The values travel in its environment, base64:
//!   a file's text, a project file (read where the module runs), a secret's or an input's value.
//!   A task definition holds 64 KiB in all, so this is for configuration files, not for data.
//!   The machine's own volumes are volumes of the task too, filled the same way: they live as
//!   long as the task.
//! - `isoloom-project` brings the project's files when the machine has `setup` scripts: read
//!   from the environment's bucket ([`super::project`]) into a volume the machine sees read-only
//!   at [`PROJECT_DIR`], as on every target.
//! - The machine's container starts once these have ended well.
//! - `isoloom-check` stays beside the machine when checks stand on it ([`super::checks`]).
//! - `isoloom-setup` runs the machine's `setup` scripts once it answers: its image as root,
//!   with its environment, its volumes and the project. A script that fails ends that container
//!   and shows in its log; the task goes on.

use isoloom_plan::{Environment, Health, ValueSource, VolumeKind};
use isoloom_render::constraints;
use isoloom_render::container::{PROBE_DIR, PROBE_IMAGE, ready_test};
use isoloom_spec::linux::PROJECT_DIR;
use isoloom_spec::model::{Arch, Ulimit};
use isoloom_spec::shell;

use super::limits::{self, folder};
use super::{checks, env_resource, of_machine, project};
use crate::cloud::container::Container;
use crate::cloud::container::checks::Stand;
use crate::hcl_builder::{Block, Expression, Template, boolean, call, list, number, object, reference, string};
use crate::module::ResourceRef;

/// The volume Isoloom's busybox is copied into.
const PROBE_VOLUME: &str = "isoloom-probe";
/// The container that copies it.
const PROBE_CONTAINER: &str = "isoloom-probe";
/// The container that places the files and secrets.
const FILES_CONTAINER: &str = "isoloom-files";
/// Where that container sees the folders' volumes.
const FILES_DIR: &str = "/.isoloom-files";
/// The volume the project's files are read into.
pub(super) const PROJECT_VOLUME: &str = "isoloom-project";
/// The container that reads them from the bucket.
pub(super) const PROJECT_CONTAINER: &str = "isoloom-project";
/// The container that runs the `setup` scripts.
const SETUP_CONTAINER: &str = "isoloom-setup";
/// The AWS command line, which reads the bucket with the task's role. Pinned by the digest of
/// its multi-arch index, as Isoloom's other helper images are.
const AWS_CLI_IMAGE: &str = "amazon/aws-cli:2.43.3@sha256:60216609894490414bd7b7e59738bd5fccbc885d131dd2d862c704766307c25d";

/// The most times ECS retries a health check, and the longest grace it gives a container
/// before a failed check counts.
const MAX_RETRIES: u32 = 10;
/// See [`MAX_RETRIES`].
const MAX_START_PERIOD: u32 = 300;

/// A file the machine gets: where, the expression of its content in base64, its owner and mode.
struct Placed {
    /// Its path in the machine.
    path: String,
    /// Its content, base64.
    value: Expression,
    /// Its owner.
    uid: u32,
    /// Its group.
    gid: u32,
    /// Its mode, octal.
    mode: String,
}

/// The files and secrets machine `c` gets, files first.
fn placed(c: &Container) -> Vec<Placed> {
    let files = c.plan.files.iter().map(|f| {
        let value = match (&f.source, &f.content) {
            (Some(source), _) => {
                let path = Template::new().with_expr(reference("local.root")).with_text(format!("/{source}"));
                call("filebase64", [path.into_expression()])
            }
            (None, content) => call("base64encode", [string(content.clone().unwrap_or_default())]),
        };
        Placed {
            path: f.path.clone(),
            value,
            uid: f.uid.unwrap_or(0),
            gid: f.gid.unwrap_or(0),
            mode: f.mode_or_default().to_owned(),
        }
    });
    let secrets = c.plan.secrets.iter().map(|s| {
        let variable = match &s.source {
            ValueSource::Secret(name) => isoloom_spec::contract::secret_variable(name),
            ValueSource::Input(input) => input.clone(),
        };
        Placed {
            path: s.path.clone(),
            value: call("base64encode", [reference(&format!("var.{variable}"))]),
            uid: s.uid.unwrap_or(0),
            gid: s.gid.unwrap_or(0),
            mode: format!("{:04o}", s.mode.unwrap_or(isoloom_plan::secrets::DEFAULT_MODE)),
        }
    });
    files.chain(secrets).collect()
}

/// The folders that are volumes of the task, in the order they first appear: each folder that
/// gets a file, then each of the machine's own volumes.
fn folders<'a>(c: &Container<'a>, placed: &'a [Placed]) -> Vec<&'a str> {
    let own = c.plan.volumes.iter().filter(|v| v.kind == VolumeKind::Own).map(|v| v.path.as_str());
    let mut out: Vec<&str> = Vec::new();
    for dir in placed.iter().map(|p| folder(&p.path)).chain(own) {
        let dir = if dir.len() > 1 { dir.trim_end_matches('/') } else { dir };
        if !out.contains(&dir) {
            out.push(dir);
        }
    }
    out
}

/// The volume of the `n`th folder.
fn folder_volume(n: usize) -> String {
    format!("isoloom-files-{n}")
}

/// A `{ name, value }` pair of a container's environment.
fn pair(name: &str, value: Expression) -> Expression {
    object([("name", string(name)), ("value", value)])
}

/// A mount of a container definition.
pub(super) fn mount(volume: &str, path: &str, read_only: bool) -> Expression {
    object([
        ("sourceVolume", string(volume)),
        ("containerPath", string(path)),
        ("readOnly", boolean(read_only)),
    ])
}

/// Where every container of the task writes its output: the environment's log group, under the
/// machine's name (`stream`). The logs leave through the task's own network, so those of a machine on a
/// network without internet stop at the seal.
pub(super) fn logs(stream: &str) -> Expression {
    object([
        ("logDriver", string("awslogs")),
        (
            "options",
            object([
                ("awslogs-group", env_resource("aws_cloudwatch_log_group").attr("name")),
                ("awslogs-region", reference("var.region")),
                ("awslogs-stream-prefix", string(stream)),
                // A task on a sealed network no longer reaches the log service: its output is
                // dropped there, never waited for.
                ("mode", string("non-blocking")),
            ]),
        ),
    ])
}

/// A container that runs once before the machine's own.
fn once(stream: &str, name: &str, image: &str, rest: Vec<(&'static str, Expression)>) -> Expression {
    let mut fields = vec![
        ("name", string(name)),
        ("image", string(image)),
        ("essential", boolean(false)),
        ("logConfiguration", logs(stream)),
    ];
    fields.extend(rest);
    object(fields)
}

/// The container that brings Isoloom's busybox, and with it the runner of the `exec` checks
/// that run inside the machine (`exec`, its content in base64), when it has some.
fn probe_container(c: &Container, exec: Option<Expression>) -> Expression {
    let mut rest = vec![("mountPoints", list([mount(PROBE_VOLUME, "/probe", false)]))];
    match exec {
        None => rest.push(("command", list(["cp", "/bin/busybox", "/probe/busybox"].map(string)))),
        Some(runner) => {
            let both = format!(
                "cp /bin/busybox /probe/busybox && printf %s \"$ISOLOOM_EXEC\" | base64 -d > /probe/{}",
                checks::EXEC_FILE
            );
            rest.push(("command", list([string("sh"), string("-c"), string(both)])));
            rest.push(("environment", list([pair("ISOLOOM_EXEC", runner)])));
        }
    }
    once(c.name, PROBE_CONTAINER, PROBE_IMAGE, rest)
}

/// The script that fills the folders' volumes: what the image has there, then each file.
fn files_script(dirs: &[&str], placed: &[Placed]) -> String {
    let b = format!("{PROBE_DIR}/busybox");
    let mut lines = vec!["set -e".to_owned()];
    for (n, dir) in dirs.iter().enumerate() {
        let (from, to) = (shell::quote(dir), format!("{FILES_DIR}/{n}"));
        lines.push(format!(
            "if [ -d {from} ]; then {b} cp -a {from}/. {to}/; {b} chown \"$({b} stat -c %u:%g {from})\" {to}; {b} chmod \"$({b} stat -c %a {from})\" {to}; fi"
        ));
    }
    for (k, p) in placed.iter().enumerate() {
        let n = dirs.iter().position(|d| *d == folder(&p.path)).unwrap_or(0);
        let name = p.path.trim_end_matches('/').rsplit('/').next().unwrap_or_default();
        let to = shell::quote(&format!("{FILES_DIR}/{n}/{name}"));
        lines.push(format!(
            "printf %s \"$ISOLOOM_FILE_{k}\" | {b} base64 -d > {to}; {b} chown {}:{} {to}; {b} chmod {} {to}",
            p.uid, p.gid, p.mode
        ));
    }
    lines.join("\n")
}

/// The container that places the files and secrets: the machine's own image as root, run by
/// Isoloom's busybox.
fn files_container(c: &Container, dirs: &[&str], placed: &[Placed]) -> Expression {
    let mut mounts = vec![mount(PROBE_VOLUME, PROBE_DIR, true)];
    mounts.extend((0..dirs.len()).map(|n| mount(&folder_volume(n), &format!("{FILES_DIR}/{n}"), false)));
    let values = placed.iter().enumerate().map(|(k, p)| pair(&format!("ISOLOOM_FILE_{k}"), p.value.clone()));
    once(
        c.name,
        FILES_CONTAINER,
        c.reference,
        vec![
            ("user", string("0")),
            ("entryPoint", list([string(format!("{PROBE_DIR}/busybox")), string("sh"), string("-c")])),
            ("command", list([string(files_script(dirs, placed))])),
            ("environment", list(values)),
            ("mountPoints", list(mounts)),
            ("dependsOn", list([after(PROBE_CONTAINER)])),
        ],
    )
}

/// `dependsOn`: after `container` has ended well.
pub(super) fn after(container: &str) -> Expression {
    waits(container, "SUCCESS")
}

/// `dependsOn`: once `container` is in `condition`.
fn waits(container: &str, condition: &str) -> Expression {
    object([("containerName", string(container)), ("condition", string(condition))])
}

/// The container that reads the project's files from the environment's bucket, its output
/// under `stream`.
pub(super) fn project_container(stream: &str) -> Expression {
    let from = Template::text("s3://").with_expr(project::bucket().attr("bucket")).into_expression();
    once(
        stream,
        PROJECT_CONTAINER,
        AWS_CLI_IMAGE,
        vec![
            (
                "command",
                list([string("s3"), string("sync"), from, string("/project"), string("--only-show-errors")]),
            ),
            ("mountPoints", list([mount(PROJECT_VOLUME, "/project", false)])),
        ],
    )
}

/// Where the machine sees the task's volumes: Isoloom's busybox, its folders, the project.
fn machine_mounts(c: &Container, stands: &[Stand], dirs: &[&str], probed: bool) -> Vec<Expression> {
    let mut mounts = Vec::new();
    if probed {
        mounts.push(mount(PROBE_VOLUME, PROBE_DIR, true));
    }
    mounts.extend(dirs.iter().enumerate().map(|(n, dir)| mount(&folder_volume(n), dir, false)));
    if project::read_by(c, stands) {
        mounts.push(mount(PROJECT_VOLUME, PROJECT_DIR, true));
    }
    mounts
}

/// The container that runs the machine's `setup` scripts, in order, once the machine answers:
/// its image as root, in the task (its network, its volumes), as the one-shot jobs of the
/// `docker` target run.
fn setup_container(env: &Environment, c: &Container, stands: &[Stand], dirs: &[&str], probed: bool) -> Expression {
    let mut lines = vec!["set -e".to_owned()];
    lines.extend(
        c.set_up()
            .iter()
            .map(|script| format!("/bin/sh {}", shell::quote(&format!("{PROJECT_DIR}/{script}")))),
    );
    let ready = if health(c).is_some() { "HEALTHY" } else { "START" };
    once(
        c.name,
        SETUP_CONTAINER,
        c.reference,
        vec![
            ("user", string("0")),
            ("entryPoint", list([string("/bin/sh"), string("-c")])),
            ("command", list([string(lines.join("\n"))])),
            ("environment", environment(env, c)),
            ("mountPoints", list(machine_mounts(c, stands, dirs, probed))),
            ("dependsOn", list([waits(c.name, ready)])),
        ],
    )
}

/// The machine's health check, when it has services or a healthcheck of its own: Isoloom's
/// busybox asks its ports, then runs its own test. ECS retries ten times at most, so the tries
/// the machine asks beyond that are given as time before a failure counts.
fn health(c: &Container) -> Option<Expression> {
    let own: Option<&Health> = c.plan.process.health.as_ref();
    let test = ready_test(c.spec, own);
    if test.is_empty() {
        return None;
    }
    let pace = |pick: fn(&Health) -> u32, default: u32| own.map_or(default, pick);
    let interval = pace(|h| h.interval, isoloom_plan::process::DEFAULT_INTERVAL).clamp(5, 300);
    let retries = pace(|h| h.retries, isoloom_plan::process::DEFAULT_RETRIES).max(1);
    let start = pace(|h| h.start_period, isoloom_plan::process::DEFAULT_START_PERIOD);
    let beyond = retries.saturating_sub(MAX_RETRIES).saturating_mul(interval);
    Some(object([
        (
            "command",
            list([string("CMD"), string(format!("{PROBE_DIR}/busybox")), string("sh"), string("-c"), string(test)]),
        ),
        ("interval", number(u64::from(interval))),
        (
            "timeout",
            number(u64::from(pace(|h| h.timeout, isoloom_plan::process::DEFAULT_TIMEOUT).clamp(2, 60))),
        ),
        ("retries", number(u64::from(retries.min(MAX_RETRIES)))),
        ("startPeriod", number(u64::from(start.saturating_add(beyond).min(MAX_START_PERIOD)))),
    ]))
}

/// The machine's environment: the spec's constraints (proxy, package mirrors), its own fixed
/// values, then its inputs.
fn environment(env: &Environment, c: &Container) -> Expression {
    let mut fixed = constraints::machine_env(env.constraints.as_ref());
    fixed.extend(c.plan.settings.environment.iter().map(|(k, v)| (k.clone(), v.clone())));
    let fixed = fixed.into_iter().map(|(k, v)| pair(&k, string(v)));
    let inputs = c.plan.inputs.iter().map(|i| pair(i, reference(&format!("var.{i}"))));
    list(fixed.chain(inputs).collect::<Vec<_>>())
}

/// The machine's `ulimits` and `sysctls`, each when it has some.
fn kernel_settings(c: &Container) -> Vec<(&'static str, Expression)> {
    let mut fields = Vec::new();
    let ulimits = c.plan.settings.ulimits.iter().map(|(name, u)| {
        let (soft, hard) = match *u {
            Ulimit::Both(n) => (n, n),
            Ulimit::Pair { soft, hard } => (soft, hard),
        };
        object([("name", string(name.as_str())), ("softLimit", number(soft)), ("hardLimit", number(hard))])
    });
    let ulimits: Vec<Expression> = ulimits.collect();
    if !ulimits.is_empty() {
        fields.push(("ulimits", list(ulimits)));
    }
    let sysctls = c
        .plan
        .settings
        .sysctls
        .iter()
        .map(|(k, v)| object([("namespace", string(k.as_str())), ("value", string(v.as_str()))]));
    let sysctls: Vec<Expression> = sysctls.collect();
    if !sysctls.is_empty() {
        fields.push(("systemControls", list(sysctls)));
    }
    fields
}

/// The machine's own container.
fn machine_container(env: &Environment, c: &Container, stands: &[Stand], dirs: &[&str], probed: bool) -> Expression {
    let mut fields = vec![
        ("name", string(c.name)),
        ("image", string(c.reference)),
        ("essential", boolean(true)),
        ("environment", environment(env, c)),
        ("logConfiguration", logs(c.name)),
    ];
    if let Some(command) = &c.plan.process.command {
        fields.push(("command", list(command.argv().into_iter().map(string))));
    } else if c.idle() {
        // Kept running for the user to work from, whatever the image starts.
        fields.push(("entryPoint", list([string("sleep")])));
        fields.push(("command", list([string("infinity")])));
    }
    if let Some(dir) = &c.plan.process.working_dir {
        fields.push(("workingDirectory", string(dir.as_str())));
    }
    if c.spec.read_only {
        fields.push(("readonlyRootFilesystem", boolean(true)));
    }
    let ports = c
        .spec
        .ports
        .iter()
        .map(|p| object([("containerPort", number(u64::from(p.port))), ("protocol", string(p.protocol.id()))]));
    fields.push(("portMappings", list(ports.collect::<Vec<_>>())));
    fields.extend(kernel_settings(c));
    let mut before = Vec::new();
    if probed {
        before.push(after(if dirs.is_empty() { PROBE_CONTAINER } else { FILES_CONTAINER }));
    }
    if project::read_by(c, stands) {
        before.push(after(PROJECT_CONTAINER));
    }
    let mounts = machine_mounts(c, stands, dirs, probed);
    if !mounts.is_empty() {
        fields.push(("mountPoints", list(mounts)));
        fields.push(("dependsOn", list(before)));
    }
    if let Some(check) = health(c) {
        fields.push(("healthCheck", check));
    }
    object(fields)
}

/// The machine's task definition: its size, its architecture, its volumes and its containers.
pub(super) fn definition(env: &Environment, c: &Container, stands: &[Stand]) -> Block {
    let placed = placed(c);
    let dirs = folders(c, &placed);
    // Isoloom's busybox is in the task when something runs with it: the health check, or the
    // container that fills the folders, or the `exec` checks.
    let stand = checks::on(stands, c.name);
    let exec = stand.and_then(|s| s.exec.as_deref()).map(checks::read);
    let probed = c.spec.has_readiness() || !dirs.is_empty() || exec.is_some();
    let size = limits::size_of(c).unwrap_or(limits::TaskSize { cpu: 256, memory_mb: 512 });
    let mut containers = Vec::new();
    if probed {
        containers.push(probe_container(c, exec));
    }
    if !dirs.is_empty() {
        containers.push(files_container(c, &dirs, &placed));
    }
    if project::read_by(c, stands) {
        containers.push(project_container(c.name));
    }
    containers.push(machine_container(env, c, stands, &dirs, probed));
    if !c.set_up().is_empty() {
        containers.push(setup_container(env, c, stands, &dirs, probed));
    }
    containers.extend(stand.and_then(|s| checks::container(s, logs(c.name), false)));
    let architecture = match c.plan.platform.unwrap_or(c.plan.arch) {
        Arch::Amd64 => "X86_64",
        Arch::Arm64 => "ARM64",
    };
    let mut b = of_machine("aws_ecs_task_definition", c.name)
        .block()
        .add_attribute(("family", crate::cloud::instance::name_with(&format!("-{}", c.name))))
        .add_attribute(("requires_compatibilities", list([string("FARGATE")])))
        .add_attribute(("network_mode", string("awsvpc")))
        .add_attribute(("cpu", string(size.cpu.to_string())))
        .add_attribute(("memory", string(size.memory_mb.to_string())))
        .add_attribute(("execution_role_arn", ResourceRef::new("aws_iam_role", "execution").attr("arn")))
        .add_block(
            Block::builder("runtime_platform")
                .add_attribute(("operating_system_family", string("LINUX")))
                .add_attribute(("cpu_architecture", string(architecture)))
                .build(),
        );
    if super::acts(c, stands) {
        b = b.add_attribute(("task_role_arn", super::task_role().attr("arn")));
    }
    let folder_volumes = (0..dirs.len()).map(folder_volume);
    let project_volume = project::read_by(c, stands).then(|| PROJECT_VOLUME.to_owned());
    for volume in probed.then(|| PROBE_VOLUME.to_owned()).into_iter().chain(folder_volumes).chain(project_volume) {
        b = b.add_block(Block::builder("volume").add_attribute(("name", string(volume))).build());
    }
    b.add_attribute(("container_definitions", call("jsonencode", [list(containers)]))).build()
}
