//! Google Cloud: what its `cloud-vm` module ([`vm`]) and its `cloud-docker` module
//! ([`docker`]) share: the project (its own unless one is given) and the region, the provider,
//! the Compute API, and an instance's public address.

pub(crate) mod container;
pub(crate) mod docker;
pub(crate) mod vm;

use crate::hcl_builder::{BinaryOperator, Block, Expression, Module, Template, attr, binary, boolean, conditional, index, null, number, reference, string};
use isoloom_plan::Environment;

use super::Base;
use crate::module::variable::Variable;
use crate::module::{Usage, resource};

/// What Google Cloud's modules share: a billing account (or a project) and who may reach the
/// machines, the project and region, the provider and project, and its images' users.
pub(crate) const BASE: Base = Base {
    cloud: crate::cloud::Cloud::Gcp,
    usage: |folder| Usage::with_key(folder, "-var billing_account=<id> -var allowed_cidr=<your IP>/32 "),
    variables: |region| variables(region).into(),
    provider: |env, m| {
        let mut locals = provider_and_project(env, m);
        m.block(zones());
        locals.push(("zone", index(reference("data.google_compute_zones.available.names"), 0)));
        locals
    },
    user: vm::user,
};

/// The `project`, `billing_account`, `org_id` and `region` variables: an existing project, or a
/// billing account for a project of its own; `region` by default.
pub(crate) fn variables(region: &str) -> [Variable; 4] {
    [
        Variable::new("project", "string")
            .default(string(""))
            .describe("An existing project; or leave empty and give billing_account for a project of its own"),
        Variable::new("billing_account", "string")
            .default(string(""))
            .describe("With no project: create one for this environment, billed here, deleted with it"),
        Variable::new("org_id", "string").default(string("")),
        crate::cloud::region_variable(region),
    ]
}

/// The region's zones that are up, in the module's project: a region's zone letters vary
/// (europe-west1 has b, c and d, no a), so the machines go in the first the region has.
fn zones() -> Block {
    Block::builder("data")
        .add_label("google_compute_zones")
        .add_label("available")
        .add_attribute(("project", reference("local.project")))
        .add_attribute(("region", reference("var.region")))
        .add_attribute(("status", string("UP")))
        .build()
}

/// The provider, in the region.
pub(crate) fn provider() -> Block {
    Block::builder("provider")
        .add_label("google")
        .add_attribute(("region", reference("var.region")))
        .build()
}

/// The provider, and the project local: the project given, else one of its own ([`project`]).
pub(crate) fn provider_and_project(env: &Environment, module: &mut Module) -> Vec<(&'static str, Expression)> {
    module.block(provider());
    vec![("project", project(env, module))]
}

/// `var.project == "" ? 1 : 0`: a project of its own when none is given.
pub(crate) fn own_project() -> Expression {
    conditional(binary(reference("var.project"), BinaryOperator::Eq, string("")), number(1), number(0))
}

/// The project of its own when none is given (everything goes when the environment is
/// destroyed) and the Compute API in it; the module's project, as `local.project` takes it.
pub(crate) fn project(env: &Environment, module: &mut Module) -> Expression {
    let org = conditional(binary(reference("var.org_id"), BinaryOperator::Eq, string("")), null(), reference("var.org_id"));
    let id = Template::text("isoloom-").with_expr(reference("terraform_data.id.output"));
    module.commented(
        "A project of its own when none is given: everything goes when the environment is destroyed.",
        resource("google_project", "env")
            .add_attribute(("count", own_project()))
            .add_attribute(("name", string(project_name(&env.name))))
            .add_attribute(("project_id", id.into_expression()))
            .add_attribute(("billing_account", reference("var.billing_account")))
            .add_attribute(("org_id", org))
            .add_attribute(("deletion_policy", string("DELETE")))
            .add_attribute(("auto_create_network", boolean(false)))
            .add_attribute(("labels", crate::cloud::instance::labels(env)))
            .build(),
    );
    module.block(
        resource("google_project_service", "compute")
            .add_attribute(("count", own_project()))
            .add_attribute(("project", attr(index(reference("google_project.env"), 0), "project_id")))
            .add_attribute(("service", string("compute.googleapis.com")))
            .add_attribute(("disable_on_destroy", boolean(false)))
            .build(),
    );
    conditional(
        binary(reference("var.project"), BinaryOperator::NotEq, string("")),
        reference("var.project"),
        attr(index(reference("google_project_service.compute"), 0), "project"),
    )
}

/// The public address of instance `id` (its resource name): its first interface's.
pub(crate) fn public_ip(id: &str) -> Expression {
    let nic = index(reference(&format!("google_compute_instance.{id}.network_interface")), 0);
    attr(index(attr(nic, "access_config"), 0), "nat_ip")
}

/// A Google Cloud project's display name: `isoloom-<environment>`, cut to the 30 characters
/// Google allows (a longer one fails at plan time), without a trailing hyphen.
fn project_name(env: &str) -> String {
    let full = format!("isoloom-{env}");
    full.chars().take(30).collect::<String>().trim_end_matches('-').to_owned()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_project_name_fits_google_s_limit() {
        assert_eq!(super::project_name("web"), "isoloom-web");
        let long = super::project_name("acme-web-2020-login-portal");
        assert_eq!(long, "isoloom-acme-web-2020-login-po");
        assert!(long.len() <= 30);
        // Never ends on a hyphen once cut.
        assert_eq!(super::project_name("abcdefghijklmnopqrstu-wxyz"), "isoloom-abcdefghijklmnopqrstu");
    }
}
