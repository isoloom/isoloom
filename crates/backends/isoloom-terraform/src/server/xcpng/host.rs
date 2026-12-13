//! What the module does on the host itself, over SSH as its root user in its control domain,
//! with XAPI's own command line (`xe`): what the provider has no resource for. Each is a
//! `terraform_data` whose `input` holds how it reaches the host (its address and the key it lets
//! root in with) and what it made, so that its destroy-time step, which may read nothing else,
//! undoes it.
//!
//! - [`network`]: a private network of the host (no physical interface), removed with it.
//! - [`images`]: an OS's cloud image, downloaded once onto the storage repository's folder and
//!   checked against its SHA-512, removed with it.
//! - [`fill`]: a VM's disk written from its OS's image, and its seed's from its cloud-init files
//!   (an ISO 9660 image labelled `CIDATA`, `NoCloud`'s, made by [`SEED_ISO`]).
//! - [`start`]: the VM started, once its disks are written.

use crate::hcl_builder::{Block, Expression, Module, Template, call, list, object, reference, string};
use isoloom_plan::Environment;

use super::default_image;
use crate::module::ident;
use crate::server::slotted;

/// The template every VM is made from: XAPI's own for an HVM guest with no disk of its own (its
/// disks are the module's).
pub(super) const TEMPLATE: &str = "Other install media";

/// Where the host keeps the module's images: the storage repository's own folder when it has one
/// (a local `ext` repository's), else the control domain's `/var/opt/isoloom`.
const IMAGE_DIR: &str = "d=/run/sr-mount/$SR; [ -d \"$d\" ] || d=/var/opt/isoloom; mkdir -p \"$d\"";

/// `text` as a template, each `{name}` in it the expression `values` gives for it.
fn script(text: &str, values: &[(&str, Expression)]) -> Expression {
    let mut t = Template::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('{') {
        let named = values
            .iter()
            .find_map(|(n, value)| after.strip_prefix(n).and_then(|a| a.strip_prefix('}')).map(|a| (value, a)));
        if let Some((value, a)) = named {
            t = t.with_text(before).with_expr(value.clone());
            rest = a;
        } else {
            t = t.with_text(format!("{before}{{"));
            rest = after;
        }
    }
    t.with_text(rest).into_expression()
}

/// How a step reaches the host, as its `input` keeps it: `host` and `key` (the key file's path).
fn reach() -> [(&'static str, Expression); 2] {
    [("host", reference("var.xcpng_host")), ("key", reference("local.host_key"))]
}

/// The SSH connection to the host as root, from the step's own `input`.
fn connection() -> Block {
    Block::builder("connection")
        .add_attribute(("type", string("ssh")))
        .add_attribute(("host", reference("self.input.host")))
        .add_attribute(("user", string("root")))
        .add_attribute(("private_key", call("file", [reference("self.input.key")])))
        .build()
}

/// A `remote-exec` running `lines` on the host, at its creation or, `destroy`, at its removal.
fn exec(lines: Vec<Expression>, destroy: bool) -> Block {
    let mut b = Block::builder("provisioner").add_label("remote-exec");
    if destroy {
        b = b.add_attribute(("when", reference("destroy")));
    }
    b.add_attribute(("inline", list(std::iter::once(string("set -eu")).chain(lines)))).build()
}

/// A step on the host: `terraform_data.<id>`, its `input` how it reaches the host and `keeps`,
/// replaced when `replace_on` changes, running `create` then, at its removal, `destroy`.
fn step(id: &str, keeps: Vec<(&str, Expression)>, replace_on: Vec<Expression>, create: Vec<Expression>, destroy: Vec<Expression>) -> Block {
    let input = object(reach().into_iter().chain(keeps));
    let mut b = Block::builder("resource")
        .add_label("terraform_data")
        .add_label(id)
        .add_attribute(("input", input));
    if !replace_on.is_empty() {
        b = b.add_attribute(("triggers_replace", list(replace_on)));
    }
    b = b.add_block(connection()).add_block(exec(create, false));
    if !destroy.is_empty() {
        b = b.add_block(exec(destroy, true));
    }
    b.build()
}

/// The step making network `name` (`iso<slot>-<net>`): a private network of the host with the
/// network's MTU, removed with the step. Kept when it is there already (a step made again).
pub(super) fn network(id: &str, name: Expression, mtu: Option<u16>) -> Block {
    let mtu = mtu.map(|m| format!(" MTU={m}")).unwrap_or_default();
    let create = script(
        &format!(
            "[ -n \"$(xe network-list name-label='{{name}}' --minimal)\" ] || xe network-create name-label='{{name}}' name-description=isoloom{mtu} >/dev/null"
        ),
        &[("name", reference("self.input.name"))],
    );
    let destroy = script(
        "for u in $(xe network-list name-label='{name}' --minimal | tr , ' '); do xe network-destroy uuid=\"$u\"; done",
        &[("name", reference("self.input.name"))],
    );
    step(id, vec![("name", name)], Vec::new(), vec![create], vec![destroy])
}

/// The step id of OS `os`'s image.
fn image_id(os: &str) -> String {
    format!("image_{}", ident(os))
}

/// Each OS's image the module deploys, downloaded once onto the host: its `.tar.xz` checked
/// against its SHA-512, then its `disk.raw` kept as `iso<slot>-<os>.raw`, removed with the step.
pub(super) fn images(env: &Environment, module: &mut Module) {
    for os in super::base::oses(env) {
        let image = || crate::hcl_builder::entry(reference("var.images"), os);
        let file = Template::text(crate::server::ISO)
            .with_expr(reference("var.slot"))
            .with_text(format!("-{os}.raw"))
            .into_expression();
        let values = |extra: Vec<(&'static str, Expression)>| {
            let mut v = vec![("sr", reference("self.input.sr")), ("file", reference("self.input.file"))];
            v.extend(extra);
            v
        };
        let create = script(
            &format!(
                "SR='{{sr}}'; {IMAGE_DIR}; f=\"$d/{{file}}\"; if [ ! -s \"$f\" ]; then curl -fsSL --retry 3 -o \"$f.tar.xz\" '{{url}}' && echo '{{sha512}}  '\"$f.tar.xz\" | sha512sum -c --quiet - && tar -xJf \"$f.tar.xz\" -O disk.raw > \"$f.part\" && mv \"$f.part\" \"$f\"; rm -f \"$f.tar.xz\" \"$f.part\"; fi; [ -s \"$f\" ]"
            ),
            &values(vec![("url", reference("self.input.url")), ("sha512", reference("self.input.sha512"))]),
        );
        let destroy = script(&format!("SR='{{sr}}'; {IMAGE_DIR}; rm -f \"$d/{{file}}\""), &values(Vec::new()));
        let pinned = default_image(os).is_some();
        let what = if pinned { "Debian's own, pinned" } else { "as `images` gives it" };
        module.commented(
            &format!("The `{os}` image ({what}), downloaded once onto the host and checked against its SHA-512."),
            step(
                &image_id(os),
                vec![
                    ("sr", reference("local.sr")),
                    ("file", file),
                    ("url", crate::hcl_builder::attr(image(), "url")),
                    ("sha512", crate::hcl_builder::attr(image(), "sha512")),
                ],
                Vec::new(),
                vec![create],
                vec![destroy],
            ),
        );
    }
}

/// The step writing VM `id`'s disks: its disk from OS `os`'s image, its seed's from the cloud-init
/// files `seed` (name, content), as an ISO 9660 image labelled `cidata`. Made again when a disk or
/// a file changes.
pub(super) fn fill(id: &str, os: &str, seed: &[(&'static str, Expression)]) -> Block {
    let image = image_id(os);
    let disk = reference(&format!("xenserver_vdi.{id}_disk.uuid"));
    let seed_disk = reference(&format!("xenserver_vdi.{id}_seed.uuid"));
    let files: Vec<(&str, Expression)> = seed
        .iter()
        .map(|(name, _)| (*name, crate::hcl_builder::entry(reference(&format!("terraform_data.{id}_seed.output")), name)))
        .collect();
    let mut lines = vec![script(
        &format!("SR='{{sr}}'; {IMAGE_DIR}; xe vdi-import uuid='{{disk}}' filename=\"$d/{{file}}\" format=raw"),
        &[
            ("sr", reference("self.input.sr")),
            ("disk", reference("self.input.disk")),
            ("file", reference("self.input.file")),
        ],
    )];
    lines.push(string("t=$(mktemp -d); mkdir \"$t/seed\""));
    for (name, _) in &files {
        lines.push(script(
            &format!("printf %s '{{b64}}' | base64 -d > \"$t/seed/{name}\""),
            &[("b64", crate::hcl_builder::entry(reference("self.input.files"), name))],
        ));
    }
    lines.push(script(
        "printf %s '{builder}' | base64 -d > \"$t/seed_iso.py\"",
        &[("builder", call("base64encode", [string(SEED_ISO)]))],
    ));
    lines.push(script(
        "python3 \"$t/seed_iso.py\" \"$t/seed\" \"$t/seed.iso\" && xe vdi-import uuid='{seed}' filename=\"$t/seed.iso\" format=raw; r=$?; rm -rf \"$t\"; exit $r",
        &[("seed", reference("self.input.seed"))],
    ));
    let keeps = vec![
        ("sr", reference("local.sr")),
        ("file", reference(&format!("terraform_data.{image}.input.file"))),
        ("disk", disk.clone()),
        ("seed", seed_disk.clone()),
        ("files", object(files)),
    ];
    step(&format!("{id}_fill"), keeps, vec![disk, seed_disk], lines, Vec::new())
}

/// VM `id`'s seed files (name, content), each base64-encoded, as `terraform_data.<id>_seed`: the
/// VM and its disks are made again when one changes (a running VM never reads its seed again).
pub(super) fn seed(id: &str, seed: &[(&'static str, Expression)]) -> Block {
    let files = seed.iter().map(|(name, content)| (*name, call("base64encode", [content.clone()])));
    Block::builder("resource")
        .add_label("terraform_data")
        .add_label(format!("{id}_seed"))
        .add_attribute(("input", object(files)))
        .build()
}

/// The program making a seed's image from its files: an ISO 9660 image labelled `CIDATA`, which
/// cloud-init's `NoCloud` reads. The control domain has Python, and no ISO or FAT tool.
const SEED_ISO: &str = include_str!("seed_iso.py");

/// The step starting VM `id` once its disks are written: the provider leaves it halted. Made
/// again with the VM.
pub(super) fn start(id: &str) -> Block {
    let vm = reference(&format!("xenserver_vm.{id}.uuid"));
    let create = script(
        "[ \"$(xe vm-param-get uuid='{vm}' param-name=power-state)\" = running ] || xe vm-start uuid='{vm}'",
        &[("vm", reference("self.input.vm"))],
    );
    step(&format!("{id}_start"), vec![("vm", vm.clone())], vec![vm], vec![create], Vec::new())
}

/// The name `iso<slot>-<net>` of network `net` on the host.
pub(super) fn network_name(net: &str) -> Expression {
    slotted(&format!("-{net}"))
}
