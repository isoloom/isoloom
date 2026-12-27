//! libvirt's part of a Vagrantfile: its boxes' architecture, and its networks made where another
//! network already holds their block.

use crate::testing::{Outcome, field, keywords, libvirt_networks, vagrantfile};

// Isoloom's own boxes (`isoloom/*`) carry a libvirt build for each architecture: libvirt boots
// the main box, read from Isoloom's registry, with no box of its own (whose metadata would be
// looked up on Vagrant Cloud, which stops serving boxes). The controller boots its Alpine there
// on an arm64 host too (elsewhere Debian's), read from the registry as well.
#[test]
fn libvirt_boots_isoloom_s_own_boxes_as_they_are() -> Outcome {
    let file = vagrantfile("ansible-pair")?;
    let r = isoloom_test_support::ruby_blocks(&file);
    for vm in ["web", "cache", "isoloom-controller"] {
        let define = r.block(&format!("config.vm.define \"{vm}\""));
        assert!(define.statements("m.vm.box_url")[0].contains("https://boxes.isoloom.org/isoloom/"), "{vm}");
    }
    for vm in ["web", "cache"] {
        let libvirt = r.block(&format!("config.vm.define \"{vm}\"")).block("m.vm.provider \"libvirt\" do |v|");
        assert!(libvirt.statements("o.vm.box").is_empty(), "{vm}");
    }
    let controller = r.block("config.vm.define \"isoloom-controller\"").block("m.vm.provider \"libvirt\" do |v, o|");
    assert_eq!(
        controller.statements("o.vm.box"),
        [
            "o.vm.box = \"isoloom/alpine-3.24\"",
            "o.vm.box_url = \"https://boxes.isoloom.org/isoloom/alpine-3.24/metadata.json\"",
            "o.vm.box_version = \">= 0\"",
            "o.vm.box_architecture = :auto"
        ]
    );
    Ok(())
}

// Every libvirt network a VM joins exists when the VM starts: vagrant-libvirt creates it.
// vagrant-libvirt (`create_networks.rb`, `handle_ip_option`) finds a private network that has an
// `ip:` by its address block first, unless its forward mode is `veryisolated`, and only then by
// its name. When the computer already has a network on the block under another name (another
// copy of the environment, another environment on the same block, one left behind), it takes
// that one, makes nothing, and the VM's interface still names the network the Vagrantfile gave:
// `virDomainCreate` fails with "Network not found". The tests below read each VM's
// `private_network` lines from the rendered Vagrantfile and follow vagrant-libvirt's lookup on a
// computer that already holds every one of the environment's blocks under other names.

/// The network vagrant-libvirt attaches the VM to (`Ok`), or why the VM won't start (`Err`), on a
/// computer whose networks are `host` (name → block).
fn attached(kw: &std::collections::BTreeMap<String, String>, host: &std::collections::BTreeMap<String, String>) -> Result<String, String> {
    let name = field(kw, "libvirt__network_name");
    let veryisolated = kw.get("libvirt__forward_mode").is_some_and(|m| m == "veryisolated");
    if !veryisolated {
        let block = block_of(field(kw, "ip"), field(kw, "netmask"));
        if let Some((other, _)) = host.iter().find(|(other, b)| **b == block && other.as_str() != name) {
            return Err(format!("{block} is already {other}'s: nothing makes `{name}`, which the VM's interface names"));
        }
    }
    // Found by its name, or made under it.
    Ok(name.to_owned())
}

/// The block `ip`/`netmask` is in, as `a.b.c.d/n`.
fn block_of(ip: &str, netmask: &str) -> String {
    // Unparsed, a block reads 0.0.0.0/0, which every crowded computer holds: the test fails.
    let ip: std::net::Ipv4Addr = ip.parse().unwrap_or(std::net::Ipv4Addr::UNSPECIFIED);
    let mask: std::net::Ipv4Addr = netmask.parse().unwrap_or(std::net::Ipv4Addr::UNSPECIFIED);
    let bits = u32::from(mask);
    format!("{}/{}", std::net::Ipv4Addr::from(u32::from(ip) & bits), bits.count_ones())
}

/// The computer as a run finds it: every block of `networks` already held by a network of
/// another name.
fn crowded(networks: &[(String, std::collections::BTreeMap<String, String>)]) -> std::collections::BTreeMap<String, String> {
    networks
        .iter()
        .map(|(_, kw)| {
            (
                format!("{}-elsewhere", field(kw, "libvirt__network_name")),
                block_of(field(kw, "ip"), field(kw, "netmask")),
            )
        })
        .collect()
}

/// Every VM of `vagrantfile` starts on a computer that already holds its networks' blocks under
/// other names: each joins the network the Vagrantfile names, made for it.
fn every_network_is_made(vagrantfile: &str) {
    let networks = libvirt_networks(vagrantfile);
    assert!(!networks.is_empty(), "no libvirt network in:\n{vagrantfile}");
    let host = crowded(&networks);
    for (vm, kw) in &networks {
        assert_eq!(attached(kw, &host).as_ref(), Ok(&field(kw, "libvirt__network_name").to_owned()), "{vm}: {kw:?}");
    }
}

/// An environment's networks are made where another network holds their block, one VM on them
/// or more: supplier-portal-api's block is invoice-portal-api's too (10.20.0.0/24).
#[test]
fn an_environments_networks_are_made_even_where_another_network_holds_their_block() -> Outcome {
    for example in ["supplier-portal-api", "segmented", "solo-web"] {
        every_network_is_made(&vagrantfile(example)?);
    }
    Ok(())
}

#[test]
fn an_ipv6_network_is_made_by_its_name_with_its_block() -> Outcome {
    let vagrantfile = vagrantfile("dual-stack")?;
    every_network_is_made(&vagrantfile);
    for (vm, kw) in libvirt_networks(&vagrantfile) {
        assert!(kw.contains_key("libvirt__ipv6_address"), "{vm}: {kw:?}");
    }
    Ok(())
}

#[test]
fn the_lookup_this_test_follows_fails_on_a_network_found_by_its_block() {
    // The failure the run met: a network found by its block under another name.
    let kw: std::collections::BTreeMap<String, String> = [("libvirt__network_name", "isoloom-a-lab"), ("ip", "10.20.0.31"), ("netmask", "255.255.255.0")]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
    let host: std::collections::BTreeMap<String, String> = [("isoloom-b-lab".to_owned(), "10.20.0.0/24".to_owned())].into_iter().collect();
    assert_eq!(
        attached(&kw, &host),
        Err("10.20.0.0/24 is already isoloom-b-lab's: nothing makes `isoloom-a-lab`, which the VM's interface names".to_owned())
    );
    let mut isolated = kw;
    isolated.insert("libvirt__forward_mode".to_owned(), "veryisolated".to_owned());
    assert_eq!(attached(&isolated, &host), Ok("isoloom-a-lab".to_owned()));
}

#[test]
fn keywords_read_strings_with_interpolations_and_bare_values() {
    let kw =
        keywords("m.vm.network \"private_network\", ip: \"10.20.0.32\", virtualbox__intnet: \"isoloom-x-#{ISOLOOM_KEY}-lab\", libvirt__dhcp_enabled: false");
    assert_eq!(field(&kw, "ip"), "10.20.0.32");
    assert_eq!(field(&kw, "virtualbox__intnet"), "isoloom-x-#{ISOLOOM_KEY}-lab");
    assert_eq!(field(&kw, "libvirt__dhcp_enabled"), "false");
}
