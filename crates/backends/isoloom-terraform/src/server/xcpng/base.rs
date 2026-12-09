//! The module's base, before the router and the machines: its providers, variables, the
//! connection to the host's API, the storage repository and uplink network it finds there, the
//! locals every VM shares, the generated credentials, the networks (`networks`) and the images
//! (`host`).

use crate::hcl_builder::{
    BinaryOperator, Block, Expression, Module, Template, attr, binary, boolean, call, conditional, for_list, index, list, null, number, object, reference,
    string,
};
use isoloom_plan::Environment;

use super::{SERVICE_OS, default_image};
use crate::machine::credentials;
use crate::module::providers;
use crate::module::variable::{self, Variable};
use crate::server::{self, user};

/// The highest slot: it names the environment's networks, disks and VMs on the host, and is the
/// fourth byte of the VMs' MACs.
const MAX_SLOT: u64 = 99;

/// Everything before the router.
pub(super) fn blocks(env: &Environment, module: &mut Module) {
    server::head(
        env,
        module,
        &[providers::XENSERVER, providers::TLS, providers::LOCAL],
        variables(env),
        provider(),
    );
    module.commented(
        "The storage repository the VMs' disks go to, and the host's network the router reaches the internet through.",
        found("xenserver_sr", "isoloom", "var.sr_name", "storage repository"),
    );
    module.block(found("xenserver_network", "uplink", "var.uplink_network", "network"));
    module.commented(
        "The project's root, the `isoloom` user on every VM, and what the module finds on the host.",
        locals(),
    );
    credentials(env, module);
    super::networks::blocks(env, module);
    super::host::images(env, module);
}

/// The OSes the module deploys, the router's and the controller's among them, sorted.
pub(super) fn oses(env: &Environment) -> Vec<&str> {
    let mut all: Vec<&str> = env.vms().map(|vm| vm.os).collect();
    all.push(SERVICE_OS);
    all.sort_unstable();
    all.dedup();
    all
}

/// The module's variables, the values a runner passes at launch among them.
pub(super) fn variables(env: &Environment) -> Vec<Variable> {
    let s = |name: &str| Variable::new(name, "string");
    vec![
        s("xcpng_host").describe("The XCP-ng host's name or address: its API (https) and its SSH"),
        s("xcpng_username").default(string("root")).describe("The account the API signs in as"),
        s("xcpng_password").sensitive(),
        Variable::new("xcpng_insecure", "bool")
            .default(boolean(false))
            .describe("Whether the API's certificate goes unchecked (a test host's): else xcpng_ca_cert_path verifies it"),
        s("xcpng_ca_cert_path")
            .default(string(""))
            .describe("The PEM certificate the API's is checked against (the host's own self-signed one): required unless xcpng_insecure"),
        s("xcpng_ssh_private_key_file")
            .default(string(""))
            .describe("The key the host lets root in with over SSH (a path, ~ allowed), for the networks, images and seeds its control domain makes: empty, ssh_private_key_file"),
        s("sr_name").default(string("Local storage")).describe("The storage repository the VMs' disks go to, by its name label"),
        s("uplink_network")
            .default(string("Pool-wide network associated with eth0"))
            .describe("The host's network the router reaches the internet through (DHCP), by its name label"),
        server::slot_variable(
            MAX_SLOT,
            "unique per environment on this host: it names the networks, the disks and the VMs, and makes the MACs",
        ),
        images(env),
        variable::ssh_public_key(),
        s("ssh_private_key_file").describe("The private key of ssh_public_key: Terraform sets the machines up over SSH, through the router"),
    ]
}

/// `images`: a raw disk per OS, as a `.tar.xz` holding `disk.raw` (Debian's cloud images' form)
/// at `url`, checked against `sha512`. Debian's come with defaults, pinned; every OS the
/// environment runs must be given, which the validation says.
fn images(env: &Environment) -> Variable {
    let oses = oses(env);
    let defaults = oses.iter().filter_map(|o| {
        let p = default_image(o)?;
        Some((*o, object([("url", string(p.url)), ("sha512", string(p.checksum))])))
    });
    let needed = list(oses.iter().map(|o| string(*o)));
    let has = call("contains", [call("keys", [reference("var.images")]), reference("os")]);
    let condition = call("alltrue", [for_list("os", needed, has, None)]);
    let ty = call(
        "map",
        [call("object", [object([("url", reference("string")), ("sha512", reference("string"))])])],
    );
    Variable::new("images", "string")
        .typed(ty)
        .default(object(defaults))
        .describe("A raw disk per OS: a .tar.xz holding disk.raw (Debian's cloud images' form) with cloud-init, and its SHA-512. Debian's own by default, pinned to a dated build")
        .validated(condition, &format!("images needs a disk for each of: {}.", oses.join(", ")))
}

/// The connection to the host's API, its certificate checked unless `xcpng_insecure`.
fn provider() -> Block {
    let ca = conditional(
        binary(reference("var.xcpng_ca_cert_path"), BinaryOperator::Eq, string("")),
        null(),
        call("pathexpand", [reference("var.xcpng_ca_cert_path")]),
    );
    Block::builder("provider")
        .add_label("xenserver")
        .add_attribute(("host", reference("var.xcpng_host")))
        .add_attribute(("username", reference("var.xcpng_username")))
        .add_attribute(("password", reference("var.xcpng_password")))
        .add_attribute(("insecure", reference("var.xcpng_insecure")))
        .add_attribute(("ca_cert_path", ca))
        .build()
}

/// A data source of `kind` named `name`, finding the one item whose name label is `label`, and
/// failing the plan with what it is (`what`) when there is none.
fn found(kind: &str, name: &str, label: &str, what: &str) -> Block {
    let condition = binary(call("length", [reference("self.data_items")]), BinaryOperator::Eq, number(1));
    let message = Template::text(format!("The host has no {what} named `"))
        .with_expr(reference(label))
        .with_text("` (or more than one).");
    Block::builder("data")
        .add_label(kind)
        .add_label(name)
        .add_attribute(("name_label", reference(label)))
        .add_block(
            Block::builder("lifecycle")
                .add_block(
                    Block::builder("postcondition")
                        .add_attribute(("condition", condition))
                        .add_attribute(("error_message", message.into_expression()))
                        .build(),
                )
                .build(),
        )
        .build()
}

/// The first item's UUID a data source found (`data.<kind>.<name>`).
fn uuid_of(source: &str) -> Expression {
    attr(index(reference(&format!("{source}.data_items")), 0), "uuid")
}

/// The project's root (the module is `.isoloom/xcp-ng/`), the `isoloom` user with the operator's
/// key (the controller adds its own when the machine is set up), the storage repository and
/// uplink network found, and the key the host lets root in with.
fn locals() -> Block {
    let user = user(list([reference("var.ssh_public_key")]));
    let host_key = call(
        "pathexpand",
        [conditional(
            binary(reference("var.xcpng_ssh_private_key_file"), BinaryOperator::Eq, string("")),
            reference("var.ssh_private_key_file"),
            reference("var.xcpng_ssh_private_key_file"),
        )],
    );
    Block::builder("locals")
        .add_attribute((
            "root",
            call(
                "abspath",
                [Template::new().with_expr(reference("path.module")).with_text("/../..").into_expression()],
            ),
        ))
        .add_attribute(("users", list([user])))
        .add_attribute(("sr", uuid_of("data.xenserver_sr.isoloom")))
        .add_attribute(("uplink", uuid_of("data.xenserver_network.uplink")))
        .add_attribute(("host_key", host_key))
        .build()
}
