//! The main box one VM boots (`m.vm.box`), on a computer of each architecture.
//!
//! A box's build is the computer's architecture unless the VM pins one (`box_architecture`):
//! Vagrant 2.4 picks, among a box's versions, the newest with a build for the provider and that
//! architecture.

use isoloom_spec::model::Arch;

use crate::ruby::{Ruby, Value};

/// Whether the computer Vagrant runs on is an ARM one, in Ruby.
pub(crate) const ARM_HOST: &str = "RbConfig::CONFIG[\"host_cpu\"] =~ /arm|aarch64/";

/// A VM's main box: the one every provider boots unless it has its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct MainBox<'a> {
    /// Its name.
    pub(crate) name: &'a str,
    /// Its version, when pinned (`None`: the newest with the build).
    pub(crate) version: Option<&'a str>,
    /// The build it is pinned to (`None`: the computer's).
    pub(crate) arch: Option<Arch>,
    /// The box an arm64 computer boots instead, the main one having no arm64 build for the
    /// desktop hypervisors (the controller's Alpine).
    pub(crate) on_arm: Option<&'a str>,
}

impl<'a> MainBox<'a> {
    /// Box `name`, at its newest version, the computer's build.
    pub(crate) fn plain(name: &'a str) -> MainBox<'a> {
        MainBox {
            name,
            version: None,
            arch: None,
            on_arm: None,
        }
    }

    /// `<var>.vm.box` (on an arm64 computer, [`MainBox::on_arm`] when set), its version and its
    /// build when pinned. `name` is the box's name as Ruby, when it isn't a plain string (the
    /// access box, which the runner may give).
    pub(crate) fn render(&self, r: &mut Ruby, var: &str, name: Option<Value>) {
        let dynamic = name.is_some();
        let main = name.unwrap_or_else(|| Value::str(self.name));
        let named = match self.on_arm {
            Some(arm) => Value::raw(format!("{ARM_HOST} ? {} : {main}", Value::str(arm))),
            None => main.clone(),
        };
        r.assign(&format!("{var}.vm.box"), named);
        self.render_url(r, var, dynamic.then_some(main));
        if let Some(v) = self.version {
            r.assign(&format!("{var}.vm.box_version"), Value::str(v));
        }
        if let Some(a) = self.arch {
            r.assign(&format!("{var}.vm.box_architecture"), Value::str(a.id()));
        }
    }

    /// `<var>.vm.box_url` where the box is one of Isoloom's registry's (Vagrant Cloud has no
    /// metadata for it): a plain URL, a choice by the computer's architecture when it boots
    /// [`MainBox::on_arm`] there, or, for a name read at run time (`dynamic`, the access box),
    /// the name's own URL when it is an `isoloom/` box.
    fn render_url(&self, r: &mut Ruby, var: &str, dynamic: Option<Value>) {
        let setting = format!("{var}.vm.box_url");
        let lit = |name: &str| super::url(name).map_or_else(|| Value::raw("nil"), |u| Value::str(&u));
        if let Some(n) = dynamic {
            let prefix = format!("{}/", super::REGISTRY);
            r.assign(
                &setting,
                Value::raw(format!(
                    "(isoloom_box = {n}).start_with?(\"isoloom/\") ? \"{prefix}#{{isoloom_box}}/metadata.json\" : nil"
                )),
            );
            return;
        }
        match self.on_arm {
            Some(arm) if super::url(arm).is_some() || super::url(self.name).is_some() => {
                r.assign(&setting, Value::raw(format!("{ARM_HOST} ? {} : {}", lit(arm), lit(self.name))));
            }
            Some(_) => {}
            None => {
                if let Some(u) = super::url(self.name) {
                    r.assign(&setting, Value::str(&u));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_arm_computer_boots_its_own_main_box_when_there_is_one() {
        let main = MainBox {
            on_arm: Some("bento/debian-12"),
            ..MainBox::plain("generic/alpine319")
        };
        let mut r = Ruby::new();
        main.render(&mut r, "m", None);
        assert_eq!(r.finish(), format!("m.vm.box = {ARM_HOST} ? \"bento/debian-12\" : \"generic/alpine319\"\n"));
        let mut pinned_ruby = Ruby::new();
        let pinned = MainBox {
            version: Some("1.0"),
            arch: Some(Arch::Arm64),
            ..MainBox::plain("bento/debian-12")
        };
        pinned.render(&mut pinned_ruby, "config", None);
        assert_eq!(
            pinned_ruby.finish(),
            "config.vm.box = \"bento/debian-12\"\nconfig.vm.box_version = \"1.0\"\nconfig.vm.box_architecture = \"arm64\"\n"
        );
    }

    #[test]
    fn an_isoloom_box_is_read_from_isoloom_s_registry() {
        let mut r = Ruby::new();
        MainBox::plain("isoloom/debian-12").render(&mut r, "m", None);
        assert_eq!(
            r.finish(),
            "m.vm.box = \"isoloom/debian-12\"\nm.vm.box_url = \"https://boxes.isoloom.org/isoloom/debian-12/metadata.json\"\n"
        );
        let mut arm = Ruby::new();
        let main = MainBox {
            on_arm: Some("isoloom/debian-12"),
            ..MainBox::plain("isoloom/alpine-3.24")
        };
        main.render(&mut arm, "m", None);
        assert!(
            arm.finish().contains(&format!(
                "m.vm.box_url = {ARM_HOST} ? \"https://boxes.isoloom.org/isoloom/debian-12/metadata.json\" : \"https://boxes.isoloom.org/isoloom/alpine-3.24/metadata.json\""
            ))
        );
        let mut other = Ruby::new();
        MainBox::plain("generic/alpine319").render(&mut other, "m", None);
        assert!(!other.finish().contains("box_url"));
        let mut fetched = Ruby::new();
        MainBox::plain("isoloom/kali").render(&mut fetched, "m", Some(Value::raw("ENV.fetch(\"X\", \"isoloom/kali\")")));
        assert!(fetched.finish().contains(
            "m.vm.box_url = (isoloom_box = ENV.fetch(\"X\", \"isoloom/kali\")).start_with?(\"isoloom/\") ? \"https://boxes.isoloom.org/#{isoloom_box}/metadata.json\" : nil"
        ));
    }
}
