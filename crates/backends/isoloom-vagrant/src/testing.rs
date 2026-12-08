//! What the unit tests share: environments planned for the `vagrant` target from YAML.

use isoloom_plan::{Environment, Lab};
use isoloom_spec::model::Target;

/// The environment of the spec `yaml` (the authored format), planned for the `vagrant` target.
pub(crate) fn environment(yaml: &str) -> Environment {
    environment_for(yaml, Target::Vagrant)
}

/// The environment of the spec `yaml`, planned for `target`.
pub(crate) fn environment_for(yaml: &str, target: Target) -> Environment {
    let lab = Lab::parse(yaml).expect("the test's spec parses");
    lab.plan(&lab.for_target(target), target, None).expect("the spec plans")
}
