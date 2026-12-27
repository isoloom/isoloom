//! A Debian-family VM's package lists, which its box may ship without.
//!
//! Isoloom's own boxes (`isoloom/*`, [`crate::boxes::REGISTRY`]) are cleaned before they are
//! packed: `/var/lib/apt/lists` is empty, as in a fresh container image. A playbook that installs
//! a package without `update_cache` (`apt: name=jq`), written against a box that kept its lists,
//! then finds nothing ("No package matching 'jq' is available"). So each such VM's provisioner,
//! once, before the environment's own set-up, downloads them when there are none. A VM whose box
//! kept its lists, or that has no apt, is left alone.

use crate::ruby::{Provision, Ruby, Value};

/// The provisioner's name: what `vagrant up --provision-with` takes.
pub(crate) const NAME: &str = "package lists";

/// The script: nothing without apt or when a list is there; else `apt-get update`, apt retrying
/// its own downloads. A VM that can't reach its mirrors (an environment without internet) says
/// so and goes on: its own set-up may bring its packages another way.
pub(crate) const SCRIPT: &str = r"set -u
command -v apt-get >/dev/null || exit 0
ls /var/lib/apt/lists/ 2>/dev/null | grep -q '_Packages' && exit 0
apt-get update -qq -o Acquire::Retries=3 || echo 'isoloom: the package lists could not be downloaded; apt has no package list' >&2
exit 0
";

/// `m.vm.provision "package lists"`, for a Linux VM.
pub(crate) fn provisioner(r: &mut Ruby) {
    r.provision(Provision::named("m", NAME, "shell").kw("inline", Value::str(SCRIPT)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_linux_vm_gets_its_package_lists_once() {
        let mut r = Ruby::new();
        provisioner(&mut r);
        let out = r.finish();
        assert!(out.contains("m.vm.provision \"package lists\", type: \"shell\""), "{out}");
        assert!(!out.contains("run: \"always\""), "{out}");
    }

    #[cfg(unix)]
    #[test]
    fn the_script_parses() {
        let parsed = std::process::Command::new("sh").args(["-n", "-c", SCRIPT]).status().unwrap();
        assert!(parsed.success(), "not valid sh");
    }
}
