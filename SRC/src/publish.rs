// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The publisher — pure. A [`Survey`] becomes `(topic, value)` leaves and
//! presence sightings; nothing here holds a client.
//!
//! ```text
//! APK.audio/System/Protocols/nic/Device/Interface/{mac|name}/{field}   this box's interfaces
//! APK.audio/System/Protocols/nic/Device/Neighbor/{mac}/{field}         who answers on them (ARP/NDP)
//! APK.audio/System/Protocols/nic/Device/Partner/{chassis}/{field}      the switch at the other end (LLDP/CDP)
//! ```
//!
//! Every leaf QoS 0, never retained (the runner's `unkept::say`), restated
//! every sweep. The panel `gui/nic/nic.json` binds the Interface leaves; a
//! test holds every binding to [`INTERFACE_KEYS`].

use apkaudio_contracts::device_publish::Sighting;
use apkaudio_contracts::device_record::{DeviceRecordExtra, DeviceRecordExtraNicInterface, DeviceRecordExtraNicNeighbor, DeviceRecordExtraNicPartner};
use apkaudio_contracts::presence;
use apkaudio_contracts::topics::{self, sanitize_segment};
use serde_json::json;

use crate::lldp::Partner;
use crate::netlink::{address_flag_words, operstate_word, route_protocol_word, scope_word};
use crate::survey::{Interface, NeighbourRow, Survey};

pub const PROTO: &str = "nic";

/// The protocol this host's OWN interfaces are reported under — not `nic`,
/// which the neighbours it hears use: a box whose interface MAC is also heard
/// as another interface's neighbour (a bridge, a second NIC on the same LAN)
/// would otherwise be one device id for two things (ROAD-3461). The engine
/// files both by their `extra` variant, and judges them by the proof's `by`
/// (this plugin's token), so the split moves no table row.
pub const INTERFACE_PROTO: &str = "nic_interface";

pub const INTERFACE_KEYS: [&str; 44] = [
    "name", "model", "role", "physical", "mac", "perm_mac", "mtu", "admin", "operstate", "carrier",
    "speed", "duplex", "bus", "driver", "slot", "hw_ids", "product", "alias", "master", "lower", "vlan",
    "ipv4", "ipv6", "addresses", "gateway4", "gateway6", "dns", "neighbours",
    "partner", "partner_protocol", "partner_system", "partner_port", "partner_vlan", "partner_mgmt",
    "rx_bytes", "tx_bytes", "rx_packets", "tx_packets", "rx_errors", "tx_errors", "rx_dropped", "tx_dropped",
    "last_online", "online_since",
];

pub const NEIGHBOUR_KEYS: [&str; 9] = ["mac", "ips", "interface", "interface_key", "state", "router", "gateway", "name", "last_online"];

pub const PARTNER_KEYS: [&str; 15] = [
    "protocol", "chassis_id", "name", "system_description", "platform", "port_id", "port_description", "vlan",
    "management", "capabilities", "ttl_s", "source_mac", "interface", "interface_key", "last_online",
];

pub fn prefix(category: &str, key: &str) -> String {
    topics::protocols(PROTO, &["Device", category, &sanitize_segment(key)]).expect("sanitized segments are topic segments")
}

fn dash(s: impl Into<String>) -> String {
    let s = s.into();
    if s.is_empty() { "-".into() } else { s }
}

fn yes(b: bool) -> String {
    if b { "yes" } else { "no" }.into()
}

fn join<T: ToString>(items: impl IntoIterator<Item = T>) -> String {
    dash(items.into_iter().map(|i| i.to_string()).collect::<Vec<_>>().join(", "))
}

/// `core-sw-1 gi1/0/7 (vlan 20)` — the one line an operator wants.
pub fn partner_line(p: &Partner) -> String {
    let mut s = format!("{} {}", dash(p.system_name.clone()), dash(p.port_id.clone()));
    if let Some(v) = p.vlan {
        s.push_str(&format!(" (vlan {v})"));
    }
    s
}

pub fn interface_fields(f: &Interface, dns: &[String], online_since: u64) -> Vec<(String, String)> {
    let v4: Vec<String> = f.addresses.iter().filter(|a| a.ip.is_ipv4()).map(|a| format!("{}/{}", a.ip, a.prefix)).collect();
    let v6: Vec<String> = f.addresses.iter().filter(|a| a.ip.is_ipv6()).map(|a| format!("{}/{} {}", a.ip, a.prefix, scope_word(a.scope))).collect();
    let addresses = json!(f.addresses.iter().map(|a| json!({
        "ip": a.ip.to_string(), "prefix": a.prefix, "scope": scope_word(a.scope),
        "flags": address_flag_words(a.flags, a.ip.is_ipv6()), "label": a.label,
        "broadcast": a.broadcast.map(|b| b.to_string()),
        "valid_s": a.valid_s, "preferred_s": a.preferred_s,
        "dynamic": a.valid_s.is_some(),
    })).collect::<Vec<_>>())
    .to_string();
    let gw = |v6: bool| {
        join(f.gateways.iter().filter(|r| r.family_v6 == v6).map(|r| {
            format!("{} ({}{})", r.gateway.map(|g| g.to_string()).unwrap_or_default(), route_protocol_word(r.protocol), r.metric.map(|m| format!(", metric {m}")).unwrap_or_default())
        }))
    };
    let stat = |k: &str| f.hw.stats.iter().find(|(n, _)| *n == k).map(|(_, v)| v.to_string()).unwrap_or_else(|| "-".into());
    let model = [f.hw.product.as_str(), f.hw.driver.as_str()].into_iter().find(|s| !s.is_empty()).map(|d| format!("{} — {d}", f.link.name)).unwrap_or_else(|| f.link.name.clone());
    let p = f.partner.as_ref();
    let values: Vec<String> = vec![
        f.link.name.clone(),
        model,
        f.role(),
        yes(f.physical()),
        dash(f.link.mac.clone()),
        dash(f.link.perm_mac.clone()),
        f.link.mtu.to_string(),
        if f.admin_up() { "up" } else { "down" }.into(),
        operstate_word(f.link.operstate).into(),
        f.link.carrier.map(yes).unwrap_or_else(|| "-".into()),
        // A driver keeps answering its last negotiated speed after the cable
        // is pulled; without carrier there is no speed.
        f.hw.speed_mbps.filter(|_| f.link.carrier != Some(false)).map(|s| format!("{s} Mb/s")).unwrap_or_else(|| "-".into()),
        dash(f.hw.duplex.clone()),
        dash(f.hw.bus.clone()),
        dash(f.hw.driver.clone()),
        dash(f.hw.slot.clone()),
        dash(f.hw.ids.clone()),
        dash([f.hw.manufacturer.as_str(), f.hw.product.as_str()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" ")),
        dash(f.hw.ifalias.clone()),
        dash(f.master.clone()),
        dash(f.lower.clone()),
        f.link.vlan_id.map(|v| v.to_string()).unwrap_or_else(|| "-".into()),
        join(v4),
        join(v6),
        addresses,
        gw(false),
        gw(true),
        join(dns.iter()),
        f.neighbour_count.to_string(),
        p.map(partner_line).unwrap_or_else(|| "-".into()),
        p.map(|p| p.protocol.to_string()).unwrap_or_else(|| "-".into()),
        p.map(|p| dash(p.system_name.clone())).unwrap_or_else(|| "-".into()),
        p.map(|p| dash(p.port_id.clone())).unwrap_or_else(|| "-".into()),
        p.and_then(|p| p.vlan).map(|v| v.to_string()).unwrap_or_else(|| "-".into()),
        p.map(|p| join(p.management.iter())).unwrap_or_else(|| "-".into()),
        stat("rx_bytes"),
        stat("tx_bytes"),
        stat("rx_packets"),
        stat("tx_packets"),
        stat("rx_errors"),
        stat("tx_errors"),
        stat("rx_dropped"),
        stat("tx_dropped"),
        // Present on the box is online: the panel stays while the interface
        // exists, link down or not — `operstate` says the link.
        presence::ONLINE_NOW.into(),
        online_since.to_string(),
    ];
    let pre = prefix("Interface", &f.key);
    INTERFACE_KEYS.iter().zip(values).map(|(k, v)| (format!("{pre}/{k}"), v)).collect()
}

pub fn neighbour_key(n: &NeighbourRow) -> String {
    n.mac.clone()
}

pub fn neighbour_fields(n: &NeighbourRow) -> Vec<(String, String)> {
    let values = [
        n.mac.clone(),
        join(n.ips.iter()),
        n.interface.clone(),
        n.interface_key.clone(),
        n.state.to_string(),
        yes(n.router),
        yes(n.gateway),
        n.ips.iter().next().map(|i| i.to_string()).unwrap_or_else(|| n.mac.clone()),
        presence::ONLINE_NOW.into(),
    ];
    let pre = prefix("Neighbor", &neighbour_key(n));
    NEIGHBOUR_KEYS.iter().zip(values).map(|(k, v)| (format!("{pre}/{k}"), v)).collect()
}

pub fn partner_fields(p: &Partner, f: &Interface) -> Vec<(String, String)> {
    let values = [
        p.protocol.to_string(),
        p.chassis_id.clone(),
        dash(p.system_name.clone()),
        dash(p.system_description.clone()),
        dash(p.platform.clone()),
        dash(p.port_id.clone()),
        dash(p.port_description.clone()),
        p.vlan.map(|v| v.to_string()).unwrap_or_else(|| "-".into()),
        join(p.management.iter()),
        join(p.capabilities.iter()),
        p.ttl_s.to_string(),
        p.source_mac.clone(),
        f.link.name.clone(),
        f.key.clone(),
        presence::ONLINE_NOW.into(),
    ];
    let pre = prefix("Partner", &p.key());
    PARTNER_KEYS.iter().zip(values).map(|(k, v)| (format!("{pre}/{k}"), v)).collect()
}

/// The value of the leaf named `leaf` (the last topic segment) in a field
/// list — so a record's extra carries exactly what the private leaf says.
fn leaf(fields: &[(String, String)], leaf: &str) -> Option<String> {
    fields.iter().find(|(t, _)| t.rsplit('/').next() == Some(leaf)).map(|(_, v)| v.clone())
}

/// The topic segment a field list is filed under (`…/Device/{category}/{key}/{field}`).
fn filed_under(fields: &[(String, String)]) -> String {
    fields.first().and_then(|(t, _)| t.rsplit('/').nth(1)).unwrap_or_default().to_string()
}

/// An interface as presence (ROAD-3437 step 3): identity is its MAC when the
/// survey keyed it by that MAC (a physical NIC), else its name — a bridge or
/// VLAN borrows its parent's MAC and must not share its id. The record's
/// `extra.nicInterface` carries the panel's leaves verbatim; counters are left
/// out so the record does not tick every sweep.
pub fn interface_sighting(f: &Interface, dns: &[String]) -> Sighting {
    let fields = interface_fields(f, dns, 0);
    let mac = if f.link.perm_mac.is_empty() { f.link.mac.as_str() } else { f.link.perm_mac.as_str() };
    let by_mac = !mac.is_empty() && f.key == sanitize_segment(mac);
    let get = |k: &str| leaf(&fields, k);
    let extra = DeviceRecordExtraNicInterface {
        key: filed_under(&fields),
        name: get("name"),
        role: get("role"),
        mac: get("mac"),
        ipv4: get("ipv4"),
        ipv6: get("ipv6"),
        gateway4: get("gateway4"),
        operstate: get("operstate"),
        speed: get("speed"),
        driver: get("driver"),
        neighbours: get("neighbours"),
        partner_system: get("partner_system"),
        partner_port: get("partner_port"),
    };
    Sighting::new(INTERFACE_PROTO, if by_mac { mac } else { &f.link.name })
        .class("Network Interface")
        .made_by("", &get("model").unwrap_or_default())
        .serial(if by_mac { mac } else { &f.link.name })
        .extra(DeviceRecordExtra { nic_interface: Some(extra), ..Default::default() })
}

/// A neighbour as presence: identity is its MAC (carried as the serial),
/// reached at its first IP; `extra.nicNeighbor` is its leaves verbatim (the
/// ARP `state` is left out — it flips every few seconds).
pub fn neighbour_sighting(n: &NeighbourRow) -> Sighting {
    let fields = neighbour_fields(n);
    let get = |k: &str| leaf(&fields, k);
    let extra = DeviceRecordExtraNicNeighbor {
        key: filed_under(&fields),
        mac: get("mac"),
        ips: get("ips"),
        name: get("name"),
        interface: get("interface"),
        gateway: get("gateway"),
    };
    let address = n.ips.iter().next().map(|i| i.to_string()).unwrap_or_else(|| n.mac.clone());
    Sighting::new("nic", &address)
        .class(if n.gateway || n.router { "Router" } else { "Network host" })
        .serial(&n.mac)
        .notes(&format!("on {}", n.interface))
        .extra(DeviceRecordExtra { nic_neighbor: Some(extra), ..Default::default() })
}

pub fn neighbour_gone_id(mac: &str) -> String {
    Sighting::new("nic", "").serial(mac).device_id()
}

/// The switch at the far end: identity is its chassis id; `extra.nicPartner`
/// is its leaves verbatim, `interface` being ours that hears it.
pub fn partner_sighting(p: &Partner, f: &Interface) -> Sighting {
    let fields = partner_fields(p, f);
    let get = |k: &str| leaf(&fields, k);
    let extra = DeviceRecordExtraNicPartner {
        key: filed_under(&fields),
        name: get("name"),
        port_id: get("port_id"),
        port_description: get("port_description"),
        protocol: get("protocol"),
        management: get("management"),
        vlan: get("vlan"),
        interface: get("interface"),
        chassis_id: get("chassis_id"),
    };
    let address = p.management.first().map(|i| i.to_string()).unwrap_or_else(|| p.source_mac.clone());
    let class = if p.capabilities.iter().any(|c| matches!(*c, "bridge" | "switch")) {
        "Switch"
    } else if p.capabilities.contains(&"router") {
        "Router"
    } else {
        "Network device"
    };
    Sighting::new("lldp", &address)
        .class(class)
        .made_by("", if p.platform.is_empty() { &p.system_description } else { &p.platform })
        .serial(&p.key())
        .notes(&p.system_name)
        .extra(DeviceRecordExtra { nic_partner: Some(extra), ..Default::default() })
}

pub fn partner_gone_id(key: &str) -> String {
    Sighting::new("lldp", "").serial(key).device_id()
}

/// The whole survey as one JSON document — `apk-nic-list`'s output.
pub fn document(s: &Survey) -> serde_json::Value {
    let leaves = |pairs: Vec<(String, String)>| -> serde_json::Value {
        serde_json::Value::Object(pairs.into_iter().map(|(t, v)| (t.rsplit('/').next().unwrap_or_default().to_string(), serde_json::Value::String(v))).collect())
    };
    json!({
        "interfaces": s.interfaces.iter().map(|f| {
            let mut doc = leaves(interface_fields(f, &s.dns, 0));
            doc["key"] = json!(f.key);
            doc
        }).collect::<Vec<_>>(),
        "neighbours": s.neighbours.iter().map(|n| leaves(neighbour_fields(n))).collect::<Vec<_>>(),
        "partners": s.interfaces.iter().filter_map(|f| f.partner.as_ref().map(|p| leaves(partner_fields(p, f)))).collect::<Vec<_>>(),
        "dns": s.dns,
        "errors": s.errors,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::netlink::Link;
    use crate::sysfs::Hardware;

    fn eth0() -> Interface {
        Interface {
            key: "00_1b_21_aa_bb_cc".into(),
            link: Link { index: 2, name: "eth0".into(), mac: "00:1b:21:aa:bb:cc".into(), mtu: 1500, flags: 1, hw_type: 1, operstate: Some(6), carrier: Some(true), ..Link::default() },
            hw: Hardware { bus: "pci".into(), driver: "igb".into(), speed_mbps: Some(1000), duplex: "full".into(), ..Hardware::default() },
            addresses: vec![],
            gateways: vec![],
            master: String::new(),
            lower: String::new(),
            partner: Some(Partner { protocol: "lldp", chassis_id: "00:1e:13:01:02:03".into(), system_name: "core-sw-1".into(), port_id: "gi1/0/7".into(), vlan: Some(20), capabilities: vec!["bridge"], ..Partner::default() }),
            neighbour_count: 0,
        }
    }

    #[test]
    fn an_interface_is_every_key_once_under_its_prefix() {
        let f = interface_fields(&eth0(), &["1.1.1.1".into()], 7);
        assert_eq!(f.len(), INTERFACE_KEYS.len());
        for ((topic, _), key) in f.iter().zip(INTERFACE_KEYS) {
            assert_eq!(topic, &format!("{}/{key}", prefix("Interface", "00_1b_21_aa_bb_cc")));
        }
        let v: std::collections::HashMap<_, _> = f.iter().map(|(t, v)| (t.rsplit('/').next().unwrap(), v.as_str())).collect();
        assert_eq!((v["role"], v["speed"], v["operstate"], v["carrier"]), ("ethernet", "1000 Mb/s", "up", "yes"));
        assert_eq!((v["partner"], v["partner_vlan"], v["dns"]), ("core-sw-1 gi1/0/7 (vlan 20)", "20", "1.1.1.1"));
        assert_eq!(v["model"], "eth0 — igb");
    }

    #[test]
    fn a_switch_is_sighted_by_chassis_and_its_departure_names_the_same_id() {
        let p = eth0().partner.unwrap();
        let s = partner_sighting(&p, &eth0());
        assert_eq!(s.device_class, "Switch");
        assert_eq!(s.device_id(), partner_gone_id(&p.key()));
        assert_eq!(partner_fields(&p, &eth0()).len(), PARTNER_KEYS.len());
    }

    /// ROAD-3437 step 3: each record's extra is the private leaves verbatim,
    /// keyed by the very segment the private tree files the thing under.
    #[test]
    fn every_record_extra_carries_the_leaves_and_key_verbatim() {
        let f = eth0();
        let dns = vec!["1.1.1.1".to_string()];
        let fields = interface_fields(&f, &dns, 7);
        let v = |fields: &[(String, String)], k: &str| fields.iter().find(|(t, _)| t.ends_with(&format!("/{k}"))).map(|(_, v)| v.clone());
        let s = interface_sighting(&f, &dns);
        let x = s.extra.as_ref().and_then(|e| e.nic_interface.clone()).expect("nicInterface");
        assert_eq!(fields[0].0, format!("{}/name", prefix("Interface", &x.key)));
        assert_eq!(x.key, "00_1b_21_aa_bb_cc");
        for (got, k) in [
            (&x.name, "name"), (&x.role, "role"), (&x.mac, "mac"), (&x.ipv4, "ipv4"), (&x.ipv6, "ipv6"),
            (&x.gateway4, "gateway4"), (&x.operstate, "operstate"), (&x.speed, "speed"), (&x.driver, "driver"),
            (&x.neighbours, "neighbours"), (&x.partner_system, "partner_system"), (&x.partner_port, "partner_port"),
        ] {
            assert_eq!(got, &v(&fields, k), "nicInterface.{k}");
        }
        assert_eq!((x.partner_system.as_deref(), x.partner_port.as_deref()), (Some("core-sw-1"), Some("gi1/0/7")));
        assert_eq!((s.device_class.as_str(), s.model.clone(), s.address.as_str()), ("Network Interface", v(&fields, "model").unwrap(), "00:1b:21:aa:bb:cc"));
        // The id the loop says gone under is the id it was sighted under,
        // and a VLAN borrowing the NIC's MAC gets its own (by name).
        assert_eq!(s.device_id(), "nic_interface:00:1b:21:aa:bb:cc");
        // ROAD-3461: the same MAC heard as a neighbour is a different thing.
        assert_ne!(s.device_id(), neighbour_gone_id("00:1b:21:aa:bb:cc"));
        let mut vlan = eth0();
        vlan.key = "eth0_20".into();
        vlan.link.name = "eth0.20".into();
        let vs = interface_sighting(&vlan, &dns);
        assert_ne!(vs.device_id(), s.device_id());
        assert_eq!(vs.device_id(), interface_sighting(&vlan, &[]).device_id());
        // Counters are not in the record: two sweeps that differ only there agree.
        let mut busier = eth0();
        busier.hw.stats = vec![("rx_bytes", 99)];
        assert_eq!(serde_json::to_value(&interface_sighting(&busier, &dns).extra).unwrap(), serde_json::to_value(&s.extra).unwrap());

        let p = f.partner.clone().unwrap();
        let pf = partner_fields(&p, &f);
        let y = partner_sighting(&p, &f).extra.and_then(|e| e.nic_partner).expect("nicPartner");
        assert_eq!(pf[0].0, format!("{}/protocol", prefix("Partner", &y.key)));
        for (got, k) in [
            (&y.name, "name"), (&y.port_id, "port_id"), (&y.port_description, "port_description"), (&y.protocol, "protocol"),
            (&y.management, "management"), (&y.vlan, "vlan"), (&y.interface, "interface"), (&y.chassis_id, "chassis_id"),
        ] {
            assert_eq!(got, &v(&pf, k), "nicPartner.{k}");
        }
        assert_eq!(y.interface.as_deref(), Some("eth0"));

        let n = NeighbourRow {
            mac: "52:54:00:12:34:56".into(),
            ips: ["192.168.1.1".parse().unwrap()].into_iter().collect(),
            interface: "eth0".into(),
            interface_key: f.key.clone(),
            state: "reachable",
            router: false,
            gateway: true,
        };
        let nf = neighbour_fields(&n);
        let z = neighbour_sighting(&n).extra.and_then(|e| e.nic_neighbor).expect("nicNeighbor");
        assert_eq!(nf[0].0, format!("{}/mac", prefix("Neighbor", &z.key)));
        assert_eq!(z.key, "52_54_00_12_34_56");
        for (got, k) in [(&z.mac, "mac"), (&z.ips, "ips"), (&z.name, "name"), (&z.interface, "interface"), (&z.gateway, "gateway")] {
            assert_eq!(got, &v(&nf, k), "nicNeighbor.{k}");
        }
        assert_eq!((z.ips.as_deref(), z.gateway.as_deref()), (Some("192.168.1.1"), Some("yes")));
    }

    #[test]
    fn the_panel_binds_only_leaves_this_publisher_writes() {
        let panel = include_str!("../gui/nic/nic.json");
        let doc: serde_json::Value = serde_json::from_str(panel).expect("nic.json is JSON");
        let mut bound = Vec::new();
        fn walk(v: &serde_json::Value, out: &mut Vec<String>) {
            match v {
                serde_json::Value::Object(m) => {
                    if let Some(serde_json::Value::String(s)) = m.get("device_state") {
                        out.push(s.clone());
                    }
                    m.values().for_each(|x| walk(x, out));
                }
                serde_json::Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
                _ => {}
            }
        }
        walk(&doc, &mut bound);
        assert!(!bound.is_empty());
        for b in bound {
            assert!(INTERFACE_KEYS.contains(&b.as_str()), "the panel binds {b}, which nothing publishes");
        }
    }
}
