//! Azure's `cloud-container` module, `.isoloom/cloud-container/azure/main.tf`: the containers
//! on Container Apps, each machine an app of one replica.
//!
//! - One virtual network with the environment's network as a subnet of its exact range, given
//!   to a Container Apps environment of the Consumption profile ([`network`]). An app's address
//!   is the environment's to pick, so the spec's addresses aren't kept: the machines find each
//!   other by name, through the environment's ingress, on the port each declares ([`app`]).
//! - Container Apps has no rule between the apps of an environment, so there is one network
//!   ([`limits`] refuses more): its machines reach each other on their ports, nothing else.
//! - Published ports answer on the environment's public address (HTTP on 80 at the app's own
//!   name), from `allowed_cidr` alone.
//! - A machine's files and secrets are placed by an init container ([`app`]), since an app
//!   mounts nothing from a host.
//! - A network without internet is sealed once every app is made ([`network::sealed`]): the
//!   apps pulled their images first.

pub(crate) mod app;
mod checks;
mod limits;
mod network;

use isoloom_plan::Environment;

use crate::cloud::container::{Container, ContainerDriver};
use crate::hcl_builder::{Expression, Module, Template, attr, index, object, string};
use crate::module::{Usage, output, providers, published_output_entries};

/// Its `cloud-container` driver.
pub(crate) const DRIVER: ContainerDriver = ContainerDriver {
    base: super::BASE,
    usage: |folder| Usage {
        folder,
        before: "",
        apply: " -var allowed_cidr=<your IP>/32",
        key: None,
        after: "",
    },
    requires: &[providers::AZURERM],
    write,
    refusal: limits::refusal,
    allowed_cidr: true,
};

/// The module's blocks after its head: the network and the environment, each machine's app, the
/// checks' own app, the seal, the outputs.
fn write(env: &Environment, module: &mut Module) {
    let containers = Container::all(env);
    let stands = crate::cloud::container::checks::stands(env);
    let published = containers.iter().any(|c| !c.plan.ports.is_empty());
    network::blocks(env, module, published);
    for c in &containers {
        module.block(app::block(env, c, &stands));
    }
    let own = checks::own_app(&stands);
    let more = own.is_some().then(|| app::of(checks::OWN).whole());
    if let Some(own) = own {
        module.commented("The checks that stand on the network itself, in an app of their own.", own);
    }
    let seal = network::sealed(env, &containers, more.into_iter().collect());
    if let Some((first, rest)) = seal.split_first() {
        module.commented(
            "The seal: once every app is made (its images pulled), the network goes out to itself and Container Apps' own services alone.",
            first.clone(),
        );
        module.blocks(rest.iter().cloned());
    }
    outputs(env, &containers, module);
    module.blocks(checks::output_block(&containers, &stands));
}

/// Where machine `name`'s published port answers: HTTP at its app's own name, TCP at the
/// environment's address.
fn published_at(containers: &[Container], name: &str) -> Expression {
    let http = containers
        .iter()
        .find(|c| c.name == name)
        .and_then(|c| c.spec.ports.first())
        .is_some_and(|p| limits::transport(p) == limits::Transport::Http);
    if http {
        attr(index(app::of(name).attr("ingress"), 0), "fqdn")
    } else {
        network::environment().attr("static_ip_address")
    }
}

/// The outputs but `checks` ([`checks::output_block`]): each machine's name in the environment
/// (`machines`); the environment's address (`address`) and where each published port answers
/// (`published`), when a machine publishes one.
fn outputs(_env: &Environment, containers: &[Container], module: &mut Module) {
    let machines: Vec<(String, Expression)> = containers.iter().map(|c| (c.name.to_owned(), string(c.name))).collect();
    module.block(output("machines", object(machines)));
    if !containers.iter().any(|c| !c.plan.ports.is_empty()) {
        return;
    }
    module.block(output("address", network::environment().attr("static_ip_address")));
    let entries = published_output_entries(containers.iter().map(|c| (c.name, c.plan)), |name| {
        Template::new().with_expr(published_at(containers, name)).into_expression()
    });
    module.commented(
        "Published services: HTTP on 80 at its app's own name, TCP at the environment's address.",
        output("published", object(entries)),
    );
}
