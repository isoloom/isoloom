//! Unwired machines: a machine drawn on no LAN and with no cable (and not a switch's own machine)
//! goes on a LAN of its own, `lan`, so a project of one container compiles to a spec Isoloom
//! accepts, as a person writing it by hand would. The LAN reaches the internet (Isoloom's
//! default) and takes the first `10.10.<n>.0/24` free of every other network's block.

use std::net::Ipv4Addr;

use isoloom_spec::net::{Cidr, NetworkBlock};

use crate::Topology;
use crate::cables::is_link_network;
use crate::document::NetworkDoc;
use crate::draft::Draft;
use crate::lans::usable;

/// The default LAN's name, `lan-2`, `lan-3`... when the drawing already has one of that name.
const NAME: &str = "lan";

/// The second octet the default LAN's /24s are first looked for in (`10.10.<n>.0/24`, where an
/// editor's own LANs usually sit), and the last one looked in: well clear of the cables'
/// `10.200.0.0/16` and the appliances' management `10.255.255.0/24`. A block outside 10/8 moves
/// to `10.16`–`10.31` or `10.192` on Docker; neither is in this range past `10.15`, and every
/// block, moved or not, is checked anyway.
const SECOND_OCTETS: std::ops::RangeInclusive<u8> = 10..=99;

/// Puts every unwired machine on the default LAN, in the drawing's order, each at the next free
/// address. Run once every drawn network is in the draft (the switches' LANs settled), so the
/// default block overlaps none.
pub(crate) fn attach(topo: &Topology, draft: &mut Draft) {
    let switches: Vec<&str> = topo.networks.values().filter_map(|l| l.device.as_deref()).collect();
    let unwired: Vec<String> = draft
        .machines
        .iter()
        .filter(|(name, m)| m.networks.is_empty() && !switches.contains(&name.as_str()))
        .map(|(name, _)| name.clone())
        .collect();
    if unwired.is_empty() {
        return;
    }
    let Some(block) = free_block(draft) else {
        // Thousands of /24s taken: Isoloom's validation says the machines have no network.
        return;
    };
    let name = free_name(topo, draft);
    draft.networks.insert(name.clone(), NetworkDoc::new(block.cidr(), true, None));
    draft.blocks.insert(name.clone(), block);
    for (node, octet) in unwired.iter().zip(usable(block)) {
        draft.attach(node, &name, octet);
    }
}

/// `lan`, else `lan-2`, `lan-3`...: the first name no network of the drawing or the draft has.
fn free_name(topo: &Topology, draft: &Draft) -> String {
    let taken = |n: &str| topo.networks.contains_key(n) || draft.networks.contains_key(n) || is_link_network(n);
    // The drawing's and the draft's networks are finitely many: one of these is free.
    let count = topo.networks.len() + draft.networks.len() + 1;
    std::iter::once(NAME.to_owned())
        .chain((2..=count + 1).map(|i| format!("{NAME}-{i}")))
        .find(|n| !taken(n))
        .unwrap_or_else(|| NAME.to_owned())
}

/// The first `10.<second>.<third>.0/24` overlapping no network's block (a switch's LAN and its
/// VLANs included), nor the place Docker moves one to.
fn free_block(draft: &Draft) -> Option<NetworkBlock> {
    let mut taken: Vec<Cidr> = Vec::new();
    for net in draft.networks.values() {
        taken.push(net.cidr);
        taken.extend(net.vlans.values().map(|v| v.cidr));
    }
    taken.extend(taken.clone().into_iter().filter_map(on_docker));
    SECOND_OCTETS
        .flat_map(|second| (0..=u8::MAX).map(move |third| NetworkBlock::enclosing(Ipv4Addr::new(10, second, third, 0), 24)))
        .find(|candidate| !taken.iter().any(|t| t.overlaps(candidate.cidr())))
}

/// Where Docker first tries to move a block outside 10/8: its own second octet under 10
/// (`172.16.x.y` → `10.16.x.y`), `192.168.x.y` → `10.192.x.y`.
fn on_docker(block: Cidr) -> Option<Cidr> {
    let [first, second, third, fourth] = block.address().octets();
    let second = match first {
        10 => return None,
        192 => 192,
        _ => second,
    };
    Some(Cidr::enclosing(Ipv4Addr::new(10, second, third, fourth), block.prefix()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cidr(text: &str) -> Cidr {
        Cidr::parse(text).unwrap()
    }

    fn draft_with(blocks: &[&str]) -> Draft {
        let mut draft = Draft::default();
        for (i, b) in blocks.iter().enumerate() {
            draft.networks.insert(format!("n{i}"), NetworkDoc::new(cidr(b), true, None));
        }
        draft
    }

    #[test]
    fn the_default_block_is_the_first_10_10_24_free() {
        assert_eq!(free_block(&draft_with(&[])).map(|b| b.to_string()).as_deref(), Some("10.10.0.0/24"));
        let taken = draft_with(&["10.10.0.0/24", "10.10.1.128/25", "10.200.0.0/29"]);
        assert_eq!(free_block(&taken).map(|b| b.to_string()).as_deref(), Some("10.10.2.0/24"));
    }

    #[test]
    fn the_lan_of_a_switch_covering_its_vlans_is_taken_whole() {
        // A switch's LAN covers 10.10.0.0/19 for its VLANs 10 and 20.
        let mut draft = draft_with(&["10.10.0.0/19"]);
        assert_eq!(free_block(&draft).map(|b| b.to_string()).as_deref(), Some("10.10.32.0/24"));
        draft.networks.clear();
        let mut sw = NetworkDoc::new(cidr("10.10.0.0/24"), true, None);
        sw.vlans.insert(
            10,
            crate::document::VlanDoc {
                cidr: cidr("10.10.1.0/24"),
                internet: None,
            },
        );
        draft.networks.insert("sw1".into(), sw);
        assert_eq!(free_block(&draft).map(|b| b.to_string()).as_deref(), Some("10.10.2.0/24"));
    }

    #[test]
    fn a_block_docker_moves_into_10_is_taken_where_it_lands() {
        assert_eq!(on_docker(cidr("172.16.4.0/24")), Some(cidr("10.16.4.0/24")));
        assert_eq!(on_docker(cidr("192.168.10.0/24")), Some(cidr("10.192.10.0/24")));
        assert_eq!(on_docker(cidr("10.10.0.0/24")), None);
    }
}
