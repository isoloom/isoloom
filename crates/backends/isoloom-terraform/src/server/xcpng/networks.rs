//! The environment's networks on the host: a private network of its own per network (no
//! physical interface), made by the host (`host::network`) and found by its name label; and the
//! existing networks the machines join outside the environment (`external`), found the same way.

use crate::hcl_builder::{Block, Expression, Module, attr, index, reference};
use isoloom_plan::{Environment, Join};

use super::host;
use crate::module::ident;

/// The data source finding network `net` (`data.xenserver_network.<net>`).
fn source(net: &str) -> String {
    format!("data.xenserver_network.net_{}", ident(net))
}

/// The UUID of network `net`, an environment's or an outside one.
pub(super) fn uuid(net: &str) -> Expression {
    attr(index(reference(&format!("{}.data_items", source(net))), 0), "uuid")
}

/// A private network per network, then the outside networks the machines join.
pub(super) fn blocks(env: &Environment, module: &mut Module) {
    for (net, plan) in &env.networks {
        let id = format!("net_{}", ident(net));
        module.commented(
            &format!("Network `{net}`: {}, a private network of the host's.", plan.cidr),
            host::network(&id, host::network_name(net), plan.mtu),
        );
        module.block(find(net, reference(&format!("terraform_data.{id}.output.name"))));
    }
    for (net, n) in &env.outside {
        if let Join::Existing(label) = &n.join {
            module.commented(
                &format!("Network `{net}`: {}, the host's network `{label}`.", n.cidr),
                find(net, crate::hcl_builder::string(label.as_str())),
            );
        }
    }
}

/// The data source finding network `net` by its name label `label`.
fn find(net: &str, label: Expression) -> Block {
    Block::builder("data")
        .add_label("xenserver_network")
        .add_label(format!("net_{}", ident(net)))
        .add_attribute(("name_label", label))
        .build()
}
