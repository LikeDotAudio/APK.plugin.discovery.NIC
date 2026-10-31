// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! One look at the box: netlink's four tables and sysfs, joined per interface.
//!
//! Owns: the join ([`assemble`], pure) and the reads that feed it ([`take`]).
//! An interface's identity is its MAC — the permanent one when the driver
//! reports it — and never an IP; a MAC-less or virtual interface (lo, a
//! bridge, a tunnel) is named by its interface name instead, because its MAC
//! is borrowed or made up.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::net::IpAddr;
use std::path::Path;

use crate::lldp::Partner;
use crate::netlink::{self, Address, Link, Neighbour, Route};
use crate::sysfs::{self, Hardware};

const IFF_UP: u32 = 0x1;
const ARPHRD_LOOPBACK: u16 = 772;

#[derive(Debug, Clone, PartialEq)]
pub struct Interface {
    pub key: String,
    pub link: Link,
    pub hw: Hardware,
    pub addresses: Vec<Address>,
    pub gateways: Vec<Route>,
    pub master: String,
    pub lower: String,
    pub partner: Option<Partner>,
    pub neighbour_count: usize,
}

impl Interface {
    /// What it is, in one word.
    pub fn role(&self) -> String {
        if self.link.hw_type == ARPHRD_LOOPBACK {
            "loopback".into()
        } else if self.hw.wireless {
            "wifi".into()
        } else if !self.link.kind.is_empty() {
            self.link.kind.clone()
        } else if self.physical() {
            "ethernet".into()
        } else {
            "virtual".into()
        }
    }
    pub fn physical(&self) -> bool {
        !self.hw.bus.is_empty()
    }
    pub fn admin_up(&self) -> bool {
        self.link.flags & IFF_UP != 0
    }
    /// The MAC this interface is known by: the burned-in one when reported.
    pub fn identity_mac(&self) -> &str {
        if self.link.perm_mac.is_empty() { &self.link.mac } else { &self.link.perm_mac }
    }
    /// A wired port a switch could be talking LLDP to.
    pub fn wired(&self) -> bool {
        self.physical() && !self.hw.wireless && self.link.hw_type == 1
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct NeighbourRow {
    pub mac: String,
    pub ips: BTreeSet<IpAddr>,
    pub interface: String,
    pub interface_key: String,
    pub state: &'static str,
    pub router: bool,
    pub gateway: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Survey {
    pub interfaces: Vec<Interface>,
    pub neighbours: Vec<NeighbourRow>,
    pub dns: Vec<String>,
    /// Which tables could not be read, and why.
    pub errors: Vec<String>,
}

fn zero_mac(mac: &str) -> bool {
    mac.is_empty() || mac.chars().all(|c| c == '0' || c == ':')
}

fn multicast_mac(mac: &str) -> bool {
    u8::from_str_radix(mac.get(..2).unwrap_or("01"), 16).map(|b| b & 1 == 1).unwrap_or(true)
}

/// The pure join. `hw` and `partner` are per interface NAME / INDEX.
#[allow(clippy::too_many_arguments)]
pub fn assemble(
    links: Vec<Link>,
    hw: &HashMap<String, Hardware>,
    addresses: Vec<Address>,
    routes: Vec<Route>,
    neighbours: Vec<Neighbour>,
    partner: &dyn Fn(i32) -> Option<Partner>,
    ignore_kinds: &[String],
    dns: Vec<String>,
) -> Survey {
    let names: HashMap<i32, String> = links.iter().map(|l| (l.index, l.name.clone())).collect();
    let mut interfaces = Vec::new();
    let mut taken = BTreeSet::new();
    // Physical first, so a NIC keeps its MAC as its key when a bridge or VLAN
    // on top of it borrows the same address.
    let mut ordered = links;
    ordered.sort_by_key(|l| (hw.get(&l.name).is_none_or(|h| h.bus.is_empty()), l.index));
    for link in ordered {
        if ignore_kinds.iter().any(|k| k.eq_ignore_ascii_case(&link.kind)) {
            continue;
        }
        let h = hw.get(&link.name).cloned().unwrap_or_default();
        let mac = if link.perm_mac.is_empty() { link.mac.clone() } else { link.perm_mac.clone() };
        let by_mac = !h.bus.is_empty() && !zero_mac(&mac);
        let mut key = apkaudio_contracts::topics::sanitize_segment(if by_mac { &mac } else { &link.name });
        if !taken.insert(key.clone()) {
            key = apkaudio_contracts::topics::sanitize_segment(&format!("{}-{}", link.name, mac));
            taken.insert(key.clone());
        }
        let index = link.index;
        interfaces.push(Interface {
            key,
            master: link.master.and_then(|m| names.get(&m).cloned()).unwrap_or_default(),
            lower: link.link.filter(|l| *l != index).and_then(|l| names.get(&l).cloned()).unwrap_or_default(),
            addresses: addresses.iter().filter(|a| a.index == index).cloned().collect(),
            gateways: routes.iter().filter(|r| r.dst_len == 0 && r.gateway.is_some() && r.oif == Some(index) && r.table == 254).cloned().collect(),
            partner: partner(index),
            hw: h,
            link,
            neighbour_count: 0,
        });
    }
    interfaces.sort_by(|a, b| a.link.name.cmp(&b.link.name));

    let by_index: HashMap<i32, usize> = interfaces.iter().enumerate().map(|(i, f)| (f.link.index, i)).collect();
    let gateways: BTreeSet<IpAddr> = routes.iter().filter(|r| r.dst_len == 0).filter_map(|r| r.gateway).collect();
    // One row per (MAC, interface): a host answers ARP and NDP from one MAC.
    let mut rows: BTreeMap<(String, i32), NeighbourRow> = BTreeMap::new();
    for n in neighbours {
        let Some(mac) = n.mac.clone() else { continue };
        if zero_mac(&mac) || multicast_mac(&mac) || n.state & (netlink::NUD_FAILED | netlink::NUD_INCOMPLETE | netlink::NUD_NOARP) != 0 {
            continue;
        }
        let Some(&at) = by_index.get(&n.index) else { continue };
        let f = &interfaces[at];
        let row = rows.entry((mac.clone(), n.index)).or_insert_with(|| NeighbourRow {
            mac,
            ips: BTreeSet::new(),
            interface: f.link.name.clone(),
            interface_key: f.key.clone(),
            state: netlink::nud_word(n.state),
            router: false,
            gateway: false,
        });
        row.ips.insert(n.ip);
        row.router |= n.router;
        row.gateway |= gateways.contains(&n.ip);
        // The liveliest state any of its addresses is in.
        if n.state & 0x02 != 0 {
            row.state = "reachable";
        }
    }
    let neighbours: Vec<NeighbourRow> = rows.into_values().collect();
    for f in &mut interfaces {
        f.neighbour_count = neighbours.iter().filter(|n| n.interface == f.link.name).count();
    }
    Survey { interfaces, neighbours, dns, errors: Vec::new() }
}

/// `nameserver` lines of a resolv.conf.
pub fn nameservers(text: &str) -> Vec<String> {
    text.lines().filter_map(|l| l.trim().strip_prefix("nameserver")).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
}

/// Read everything and join it.
pub fn take(sysfs_root: &Path, resolv: &Path, ignore_kinds: &[String], partner: &dyn Fn(i32) -> Option<Partner>) -> Survey {
    let mut errors = Vec::new();
    fn ok<T>(errors: &mut Vec<String>, what: &str, r: Result<Vec<T>, String>) -> Vec<T> {
        r.unwrap_or_else(|e| {
            errors.push(format!("{what}: {e}"));
            Vec::new()
        })
    }
    let links = ok(&mut errors, "links", netlink::links());
    let addresses = ok(&mut errors, "addresses", netlink::addresses());
    let routes = ok(&mut errors, "routes", netlink::routes());
    let neighbours = ok(&mut errors, "neighbours", netlink::neighbours());
    let hw: HashMap<String, Hardware> = links.iter().map(|l| (l.name.clone(), sysfs::hardware(sysfs_root, &l.name))).collect();
    let dns = std::fs::read_to_string(resolv).map(|t| nameservers(&t)).unwrap_or_default();
    let mut s = assemble(links, &hw, addresses, routes, neighbours, partner, ignore_kinds, dns);
    s.errors = errors;
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(index: i32, name: &str, mac: &str, kind: &str) -> Link {
        Link { index, name: name.into(), mac: mac.into(), hw_type: 1, flags: 1, kind: kind.into(), ..Link::default() }
    }

    #[test]
    fn a_nic_is_keyed_by_mac_its_vlan_by_name_and_veths_are_left_out() {
        let mut eth = link(2, "eth0", "00:1b:21:aa:bb:cc", "");
        eth.perm_mac = "00:1b:21:aa:bb:cd".into();
        let mut vlan = link(5, "eth0.20", "00:1b:21:aa:bb:cc", "vlan");
        vlan.link = Some(2);
        let links = vec![vlan, link(9, "veth1", "aa:aa:aa:aa:aa:aa", "veth"), eth];
        let hw = HashMap::from([("eth0".to_string(), Hardware { bus: "pci".into(), ..Hardware::default() })]);
        let gw: IpAddr = "192.168.1.1".parse().unwrap();
        let routes = vec![Route { family_v6: false, dst: None, dst_len: 0, gateway: Some(gw), oif: Some(2), metric: Some(100), table: 254, protocol: 16, prefsrc: None }];
        let neighbours = vec![
            Neighbour { index: 2, ip: gw, mac: Some("a0:36:9f:01:02:03".into()), state: 0x04, router: false },
            Neighbour { index: 2, ip: "fe80::1".parse().unwrap(), mac: Some("a0:36:9f:01:02:03".into()), state: 0x02, router: true },
            Neighbour { index: 2, ip: "192.168.1.9".parse().unwrap(), mac: None, state: 0x20, router: false },
            Neighbour { index: 2, ip: "224.0.0.251".parse().unwrap(), mac: Some("01:00:5e:00:00:fb".into()), state: 0x40, router: false },
        ];
        let s = assemble(links, &hw, vec![], routes, neighbours, &|_| None, &["veth".to_string()], vec![]);
        let keys: Vec<_> = s.interfaces.iter().map(|f| (f.link.name.as_str(), f.key.as_str(), f.role())).collect();
        assert_eq!(keys, vec![("eth0", "00_1b_21_aa_bb_cd", "ethernet".to_string()), ("eth0.20", "eth0_20", "vlan".to_string())]);
        assert_eq!(s.interfaces[1].lower, "eth0");
        assert_eq!(s.interfaces[0].gateways.len(), 1);
        assert_eq!(s.neighbours.len(), 1, "one host, two addresses, one row; failed and multicast are not neighbours");
        let n = &s.neighbours[0];
        assert_eq!((n.state, n.router, n.gateway, n.ips.len()), ("reachable", true, true, 2));
        assert_eq!(s.interfaces[0].neighbour_count, 1);
    }

    #[test]
    fn nameservers_are_read_and_comments_are_not() {
        assert_eq!(nameservers("# x\nnameserver 1.1.1.1\nsearch lan\nnameserver  fd00::53\n"), vec!["1.1.1.1", "fd00::53"]);
    }
}
