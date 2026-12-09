//! The resolved snapshot agrees with the generators: every address it states is the one the
//! generated files use, and what it says about targets and checks is what `isoloom targets` and
//! the runners say.

use isoloom_spec::Target;
use isoloom_targets::resolved::{lookup, resolve};
use isoloom_targets::{Lab, generate};

use isoloom_test_support::{yaml, yaml_at};

use crate::testing::{Outcome, define, example, file as contents, generated, lab, vagrantfile};

#[test]
fn addresses_and_routers_match_the_generators() -> Outcome {
    let spec = example("segmented")?;
    let r = resolve(&spec);
    assert_eq!(lookup(&r, "resolved_version").unwrap(), 5);
    assert_eq!(lookup(&r, "machines.web.addresses.front").unwrap(), "10.61.10.10");
    assert_eq!(lookup(&r, "networks.back.router").unwrap(), "10.61.20.254");
    assert_eq!(lookup(&r, "networks.back.internet").unwrap(), false);
    assert_eq!(lookup(&r, "machines.cache.routes.0.via").unwrap(), "10.61.20.254");
    assert_eq!(lookup(&r, "machines.user.access").unwrap(), true);
    assert_eq!(lookup(&r, "start_order").unwrap(), &serde_json::json!(["cache", "web", "user"]));
    // Every address the snapshot states is the one the generators give that machine there: its
    // VM's card on the network, its container's address on Docker's.
    let vagrant = vagrantfile(&spec)?;
    let compose = yaml(&generated(&spec, Target::Docker, "docker/compose.yml")?);
    let has_card = |vm: &str, address: &str| {
        define(&vagrant, vm)
            .statements("m.vm.network \"private_network\"")
            .iter()
            .any(|n| n.contains(&format!("ip: \"{address}\"")))
    };
    let machines = lookup(&r, "machines").and_then(serde_json::Value::as_object).ok_or("no machines")?;
    for (name, m) in machines {
        for a in m["addresses"].as_object().into_iter().flat_map(|a| a.values()) {
            assert!(has_card(name, a.as_str().unwrap_or_default()), "{name}: {a} isn't its VM's");
        }
        if m["shapes"].as_array().into_iter().flatten().any(|s| s == "docker") {
            for (net, a) in m["docker_addresses"].as_object().into_iter().flatten() {
                let path = format!("services.{name}.networks.{net}.ipv4_address");
                assert_eq!(yaml_at(&compose, &path).and_then(serde_yaml_ng::Value::as_str), a.as_str(), "{path}");
            }
        }
    }
    let router = lookup(&r, "router.addresses.front").and_then(serde_json::Value::as_str).ok_or("no router")?;
    assert!(has_card("isoloom-router", router), "the router's {router}");
    Ok(())
}

#[test]
fn targets_say_what_generates_and_why_the_others_dont() -> Outcome {
    let r = resolve(&example("segmented")?);
    let generated = lookup(&r, "targets.generated").unwrap().as_array().unwrap();
    assert!(generated.iter().any(|t| t == "docker") && generated.iter().any(|t| t == "vagrant"));
    assert!(generated.iter().any(|t| t == "cloud-vm"));
    // A Kali machine runs on AWS alone (its Marketplace image): the other clouds are refused,
    // with the reason.
    let p = resolve(&lab(
        "version: 1\nname: t\nnetworks: { lan: { cidr: 10.9.0.0/24 } }\nmachines:\n  box: { os: kali, networks: { lan: 10 } }\n",
    )?);
    assert!(lookup(&p, "targets.clouds.cloud-vm.refused.azure").unwrap().as_str().unwrap().contains("kali"));
    // arm-vm runs on no cloud: cloud-vm is refused as a whole, with the reason.
    let a = resolve(&example("arm-vm")?);
    assert!(
        lookup(&a, "targets.refused.cloud-vm")
            .unwrap()
            .as_str()
            .unwrap()
            .contains("no cloud can run it")
    );
    Ok(())
}

#[test]
fn checks_are_listed_by_position_with_their_runner() -> Outcome {
    let r = resolve(&example("segmented")?);
    assert_eq!(lookup(&r, "checks.default_position").unwrap(), "user");
    assert_eq!(lookup(&r, "checks.positions.0.runner").unwrap(), "isoloom-check");
    assert_eq!(lookup(&r, "checks.positions.1.runner").unwrap(), "isoloom-check-cache");
    assert_eq!(
        lookup(&r, "checks.positions.0.checks.0.name").unwrap(),
        "the web page answers through the router"
    );
    assert_eq!(lookup(&r, "checks.positions.0.checks.0.target").unwrap(), "http://web/");
    assert_eq!(lookup(&r, "checks.positions.0.checks.2.target").unwrap(), "10.61.20.20:6379");
    Ok(())
}

#[test]
fn docker_blocks_and_a_gateway_are_resolved() -> Outcome {
    // air-gapped moves its 192.168 network onto a 10.x block on Docker: both are in the snapshot.
    let r = resolve(&example("air-gapped")?);
    assert_eq!(lookup(&r, "networks.lab.cidr").unwrap(), "192.168.62.0/24");
    assert_eq!(lookup(&r, "networks.lab.docker_cidr").unwrap(), "10.62.0.0/24");
    assert_eq!(lookup(&r, "machines.app.addresses.lab").unwrap(), "192.168.62.10");
    assert_eq!(lookup(&r, "machines.app.docker_addresses.lab").unwrap(), "10.62.0.10");
    assert_eq!(lookup(&r, "machines.app.offline").unwrap(), true);
    assert!(lookup(&r, "router").unwrap().is_null());
    // edge-firewall: fw owns two networks; machines behind it route through it.
    let fw = resolve(&example("edge-firewall")?);
    assert_eq!(lookup(&fw, "machines.fw.gateway_of").unwrap(), &serde_json::json!(["dmz", "lan"]));
    assert_eq!(lookup(&fw, "machines.web.default_gateway").unwrap(), "10.70.10.1");
    assert_eq!(lookup(&fw, "networks.dmz.gateway").unwrap(), "fw");
    assert!(lookup(&fw, "networks.dmz.router").unwrap().is_null());
    assert_eq!(lookup(&fw, "published").unwrap(), &serde_json::json!([]));
    Ok(())
}

#[test]
fn the_snapshot_is_a_generated_file_of_every_target() -> Outcome {
    let spec = example("hello-stack")?;
    for t in [Target::Docker, Target::Vagrant, Target::Kubernetes] {
        let files = generate(&spec, t).unwrap();
        let snap = contents(&files, ".isoloom/resolved.json")?;
        assert!(snap.starts_with("{\n  \"generated_by_isoloom\""), "{snap}");
        assert!(snap.ends_with("}\n"));
    }
    let r = resolve(&spec);
    assert_eq!(lookup(&r, "published.0.host_port").unwrap(), 8080);
    assert_eq!(lookup(&r, "checks.positions.0.position").unwrap(), "isoloom-networks");
    assert!(lookup(&r, "checks.positions.0.machine").unwrap().is_null());
    assert!(lookup(&r, "nothing.here").is_none());
    Ok(())
}

#[test]
fn cloud_vm_lists_its_generated_and_refused_clouds() -> Outcome {
    let spec = example("windows-hello")?;
    let r = resolve(&spec);
    let clouds = lookup(&r, "targets.clouds.cloud-vm").unwrap();
    assert_eq!(clouds["generated"], serde_json::json!(["aws", "azure", "gcp"]));
    let refused = clouds["refused"].as_object().unwrap();
    assert_eq!(refused.keys().collect::<Vec<_>>(), ["digitalocean", "linode", "oci"]);
    assert!(refused["digitalocean"].as_str().unwrap().contains("DigitalOcean cloud-vm is Linux only"));
    // What the snapshot says is what the generator writes: a module per generated cloud only.
    let files = generate(&spec, Target::CloudVm).unwrap();
    let written = |cloud: &str| files.iter().any(|f| f.path.starts_with(&format!(".isoloom/cloud-vm/{cloud}/")));
    for cloud in clouds["generated"].as_array().unwrap() {
        assert!(written(cloud.as_str().unwrap()), "{cloud}: no module");
    }
    for cloud in refused.keys() {
        assert!(!written(cloud), "{cloud}: refused, yet its module is written");
    }
    Ok(())
}

#[test]
fn only_a_generated_cloud_target_lists_its_clouds() -> Outcome {
    // arm-vm: cloud-vm is refused as a whole (no cloud runs it), so no clouds.
    let p = resolve(&example("arm-vm")?);
    assert!(lookup(&p, "targets.refused.cloud-vm").is_some());
    assert_eq!(lookup(&p, "targets.clouds").unwrap(), &serde_json::json!({}));
    // segmented: every cloud of cloud-vm and cloud-docker is listed once, generated or refused; no
    // other target is.
    let s = resolve(&example("segmented")?);
    let clouds = lookup(&s, "targets.clouds").unwrap().as_object().unwrap();
    assert_eq!(clouds.keys().collect::<Vec<_>>(), ["cloud-docker", "cloud-vm"]);
    let generated = clouds["cloud-vm"]["generated"].as_array().unwrap().len();
    let refused = clouds["cloud-vm"]["refused"].as_object().unwrap().len();
    assert_eq!(generated + refused, 6);
    Ok(())
}

#[test]
fn each_machine_records_its_resolved_os_and_its_ports() {
    let spec = isoloom_spec::parse(
        "version: 1\nname: t\nnetworks:\n  lab: { cidr: 10.9.0.0/24 }\nmachines:\n  a: { os: windows-server, networks: { lab: 5 }, ports: { rdp: 3389 }, app: { steps: [{ run: a.ps1 }] } }\n  b: { networks: { lab: 6 }, app: { image: x } }\n",
    )
    .unwrap();
    let r = resolve(&Lab::new(spec));
    assert_eq!(lookup(&r, "machines.a.os").unwrap(), "windows-server-2022");
    assert_eq!(lookup(&r, "machines.a.os_family").unwrap(), "windows-server");
    assert_eq!(lookup(&r, "machines.a.os_version").unwrap(), "2022", "the pinned default, recorded");
    assert_eq!(lookup(&r, "machines.a.ports.rdp.port").unwrap(), 3389);
    assert!(lookup(&r, "machines.b.os_family").is_none(), "a container without an `os` has none");
}
