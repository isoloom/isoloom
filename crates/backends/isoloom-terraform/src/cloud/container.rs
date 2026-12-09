//! The `cloud-container` target: the environment's containers on a cloud's managed container
//! service, with no VM to keep, as a Terraform module per cloud under
//! `.isoloom/cloud-container/<cloud>/`.
//!
//! - Nothing is built where the module runs and no registry is made: a service pulls each
//!   machine's published image (`app.image`, beside `app.build` when the project builds it). A
//!   machine with no published image is refused ([`unpublished`]).
//! - Each cloud with such a service has a driver (`crate::cloud::<cloud>::container::DRIVER`):
//!   its resources, and what its service can't give, refused with the reason
//!   ([`CloudContainerModule::refusal`]). A cloud without one has no module ([`CLOUDS`]).
//! - A service gives no kernel access, no router in the path and no host to mount from, so the
//!   target has few of the plan's features ([`capabilities`]); the rest is each cloud's own.
//! - Its checks run from a container that starts with the environment ([`checks`]), since a
//!   network without internet lets no new one in afterwards.
//! - Its outputs: where each published port answers (`published`), and how to run each
//!   position's checks (`checks`).

pub(crate) mod checks;
pub(crate) mod files;

use isoloom_plan::{Capabilities, Environment, Feature, Image, MachinePlan, MachineShape};
use isoloom_render::backend::{Backend, Files};
use isoloom_render::{Error as RenderError, GeneratedFile};
use isoloom_spec::model::{self, Target};

use super::{Base, Cloud, aws, azure, gcp, instance};
use crate::hcl_builder::{Module, string};
use crate::module::providers::{self, Provider};
use crate::module::variable::Variable;
use crate::module::{self, ProjectCopy, Usage};
use crate::{Result, target};

/// The clouds with a managed container service Isoloom writes a module for, AWS first: ECS
/// Fargate, Azure's Container Apps, Google Cloud's Cloud Run.
pub const CLOUDS: [Cloud; 3] = [Cloud::Aws, Cloud::Azure, Cloud::Gcp];

/// A cloud's own part of its `cloud-container` module. The rest is the same on every cloud: the
/// `terraform` block, the module's head and its variables.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ContainerDriver {
    /// What the cloud's modules share: its variables, its provider.
    pub(crate) base: Base,
    /// How to start its module, from its folder (no SSH key: there is no machine to sign in to).
    pub(crate) usage: for<'a> fn(&'a str) -> Usage<'a>,
    /// The providers it requires.
    pub(crate) requires: &'static [Provider],
    /// Its resources and outputs, after the module's head.
    pub(crate) write: fn(&Environment, &mut Module),
    /// Why its service can't run the environment, if it can't.
    pub(crate) refusal: fn(&Environment) -> Option<String>,
    /// Whether its published ports answer to `allowed_cidr` alone, which the module then takes
    /// (a service that filters by caller, not by address, takes none).
    pub(crate) allowed_cidr: bool,
}

/// One container machine, with what a module reads of it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Container<'a> {
    /// Its name.
    pub(crate) name: &'a str,
    /// Its plan.
    pub(crate) plan: &'a MachinePlan,
    /// What the plan doesn't model: its ports, its privileges, its memory-backed mounts.
    pub(crate) spec: &'a model::Machine,
    /// The reference its image is pulled as.
    pub(crate) reference: &'a str,
    /// Whether that reference is published (`app.image`).
    pub(crate) published: bool,
}

impl<'a> Container<'a> {
    /// The environment's container machines, in spec order.
    pub(crate) fn all(env: &'a Environment) -> Vec<Container<'a>> {
        env.machines
            .iter()
            .filter(|(_, mp)| mp.shape == MachineShape::Container)
            .filter_map(|(name, plan)| {
                let Some(Image::Container { reference, published, .. }) = &plan.image else {
                    return None;
                };
                Some(Container {
                    name,
                    plan,
                    spec: env.spec().machines.get(name)?,
                    reference,
                    published: *published,
                })
            })
            .collect()
    }

    /// Whether it is kept running idle: a stock image the runner supplies for the user to work
    /// from, or one the spec marks `idle`.
    pub(crate) fn idle(&self) -> bool {
        self.spec.supplied || self.spec.docker.as_ref().is_some_and(|d| d.idle)
    }

    /// Its `setup` scripts, in order.
    pub(crate) fn set_up(&self) -> &'a [String] {
        self.spec.docker.as_ref().map_or(&[], |d| d.init.as_slice())
    }
}

/// The domain the machines' names are registered under on every cloud: the environment's own,
/// never a public one. A machine is `<name>.<environment>.internal` there.
pub(crate) fn domain(env: &Environment) -> String {
    format!("{}.internal", env.name)
}

/// What a managed container service can render on every cloud: a machine's own process, its
/// process limits, the secrets and the project's files it gets as files (placed by a container
/// that runs before it, with their owners and modes). No router is in the path (no gateway, no
/// link impairment, no appliance), nothing is mounted from a host (folders, devices, GPUs), a
/// name is the machine's own (no alias, no private zone), and a volume lives as long as its
/// container (none kept past `down`, none that exists already, no data disk).
pub(crate) fn capabilities() -> Capabilities {
    Capabilities::of([
        Feature::MachineProcess,
        Feature::Ulimits,
        Feature::Secrets,
        Feature::SecretOwners,
        Feature::OwnedProjectFiles,
    ])
}

/// Why no managed container service runs `env`, whatever the cloud: a machine with no published
/// image to pull.
pub(crate) fn unpublished(env: &Environment) -> Option<String> {
    let c = Container::all(env).into_iter().find(|c| !c.published)?;
    Some(format!(
        "machine `{}` has no published image: a cloud's container service pulls its images and builds none. Publish the image and name it with `app.image` (beside `app.build` when the project builds it)",
        c.name
    ))
}

/// The module's variables after the cloud's own: who may reach the published ports (`allowed`:
/// when the cloud filters them by address, and a container publishes one), the run's expiry (a tag: no machine shuts itself
/// down), then the values the containers read.
fn variables(env: &Environment, base: &Base, allowed: bool) -> Vec<Variable> {
    let mut out = base.variables(env);
    if allowed && Container::all(env).iter().any(|c| !c.plan.ports.is_empty()) {
        out.push(Variable::new("allowed_cidr", "string").describe("Who may reach the published ports, e.g. your IP/32"));
    }
    out.push(
        Variable::new("expires_at", "string")
            .default(string(""))
            .describe("When the environment should end, in Unix seconds (empty: no end): a tag on every resource, so a reaper finds what to destroy"),
    );
    out.extend(values(env));
    out
}

/// The variables of the values the containers read: each input one reads (in the spec's order),
/// then each secret one gets as a file (`ISOLOOM_SECRET_<NAME>`), as on every Terraform target.
fn values(env: &Environment) -> Vec<Variable> {
    let plans: Vec<&MachinePlan> = Container::all(env).iter().map(|c| c.plan).collect();
    module::inputs::variables_read_by(env, &plans)
}

/// The `cloud-container` module on one cloud: its refusal, then its module.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CloudContainerModule(Cloud);

impl CloudContainerModule {
    /// The module on `cloud`.
    #[must_use]
    pub const fn new(cloud: Cloud) -> CloudContainerModule {
        CloudContainerModule(cloud)
    }

    /// Its cloud's own part, when the cloud has a managed container service Isoloom writes for.
    const fn driver(self) -> Option<ContainerDriver> {
        match self.0 {
            Cloud::Aws => Some(aws::container::DRIVER),
            Cloud::Azure => Some(azure::container::DRIVER),
            Cloud::Gcp => Some(gcp::container::DRIVER),
            Cloud::DigitalOcean | Cloud::Linode | Cloud::Oci => None,
        }
    }

    /// Why its cloud can't run `env` beyond the plan's requirements: no service there, an image
    /// to build, then the service's own limits.
    fn own_refusal(self, env: &Environment) -> Option<String> {
        let Some(driver) = self.driver() else {
            return Some(format!("Isoloom writes no managed container module for {}", self.0));
        };
        unpublished(env).or_else(|| (driver.refusal)(env))
    }

    /// Why its cloud can't run `env`: the plan's requirements the target lacks, else the cloud's
    /// own limits.
    #[must_use]
    pub fn refusal(self, env: &Environment) -> Option<String> {
        target::refusal(env, &capabilities(), || self.own_refusal(env))
    }

    /// Its module, `.isoloom/cloud-container/<cloud>/main.tf`.
    ///
    /// # Errors
    ///
    /// The [`refusal`](Self::refusal) as an unsupported environment for `cloud-container`, or
    /// the module that couldn't be written.
    pub fn render(self, env: &Environment) -> std::result::Result<GeneratedFile, RenderError> {
        target::render(Target::CloudContainer, &capabilities(), env, || self.own_refusal(env), || self.module(env))
    }

    /// Its module, for an environment it takes: how to start it, the providers, the variables,
    /// then the cloud's own blocks.
    fn module(self, env: &Environment) -> Result<GeneratedFile> {
        let folder = format!("{}/{}", Target::CloudContainer.id(), self.0.id());
        let Some(driver) = self.driver() else {
            return Err(crate::Error::Refused {
                target: Target::CloudContainer,
                reason: format!("Isoloom writes no managed container module for {}", self.0),
            });
        };
        let mut m = module::start(&(driver.usage)(&folder));
        m.block(providers::terraform(driver.requires));
        // The module reads the project's files it places in the containers, from `local.root`,
        // which it declares only when the cloud's blocks read one.
        let copy = ProjectCopy::Files;
        m.blocks(variables(env, &driver.base, driver.allowed_cidr).into_iter().map(Variable::block));
        let locals = (driver.base.provider)(env, &mut m);
        let mut body = Module::new("");
        (driver.write)(env, &mut body);
        let failed = |source| crate::Error::Module {
            target: Target::CloudContainer,
            folder: folder.clone(),
            source,
        };
        let reads = body.render().map_err(failed)?.contains("local.root");
        m.blocks(instance::id_and_locals(env, locals, if reads { copy } else { ProjectCopy::Runner }));
        m.append(body);
        module::file(Target::CloudContainer, &folder, m, copy)
    }
}

/// The `cloud-container` backend: a module for every cloud whose service runs the environment.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct CloudContainerBackend;

impl CloudContainerBackend {
    /// Each cloud with a managed container service, AWS first, with why it can't run `env`
    /// (`None`: its module is written).
    #[must_use]
    pub fn refusals(self, env: &Environment) -> Vec<(Cloud, Option<String>)> {
        CLOUDS.into_iter().map(|cloud| (cloud, CloudContainerModule(cloud).refusal(env))).collect()
    }

    /// Why no cloud can run `env`, when none can.
    fn own_refusal(self, env: &Environment) -> Option<String> {
        super::none_takes(self.refusals(env))
    }

    /// The module of each cloud that takes `env`, then the check runners they share.
    fn files(self, env: &Environment) -> Result<Files> {
        let taking = self.refusals(env).into_iter().filter(|(_, why)| why.is_none());
        let mut files: Files = taking.map(|(cloud, _)| CloudContainerModule(cloud).module(env)).collect::<Result<_>>()?;
        files.extend(checks::runners(env));
        Ok(files)
    }
}

impl Backend for CloudContainerBackend {
    fn target(&self) -> Target {
        Target::CloudContainer
    }

    fn capabilities(&self) -> Capabilities {
        capabilities()
    }

    fn refusal(&self, env: &Environment) -> Option<String> {
        target::refusal(env, &capabilities(), || self.own_refusal(env))
    }

    fn render(&self, env: &Environment) -> std::result::Result<Files, RenderError> {
        let own = || self.own_refusal(env);
        target::render(self.target(), &capabilities(), env, own, || self.files(env))
    }
}
