// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The far end of the cable: LLDP (IEEE 802.1AB) and CDP, heard passively.
//!
//! Owns: two `AF_PACKET` sockets — one for ethertype 0x88cc (LLDP), one for
//! 802.3 LLC frames (`ETH_P_802_2`, where CDP rides) — the multicast
//! memberships that let a NIC hand those frames up (01:80:c2:00:00:0e and
//! 01:00:0c:cc:cc:cc), and pure parsers from a frame to a [`Partner`].
//!
//! Must not: SEND anything. A switch announces itself every 30 s (LLDP) or
//! 60 s (CDP) on its own; this module only listens, so the wire is unchanged.
//!
//! NEEDS CAP_NET_RAW. Without it the sockets are refused; [`Listener::start`]
//! returns the reason, and the agent says it in its `detail` rather than
//! failing — interfaces, addresses and neighbours do not need it.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::netlink::mac_text;

pub const ETH_P_LLDP: u16 = 0x88cc;
const ETH_P_802_2: u16 = 0x0004;
pub const LLDP_GROUP: [u8; 6] = [0x01, 0x80, 0xc2, 0x00, 0x00, 0x0e];
pub const CDP_GROUP: [u8; 6] = [0x01, 0x00, 0x0c, 0xcc, 0xcc, 0xcc];

/// What a switch (or a host running lldpd) said about itself.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Partner {
    /// `lldp` or `cdp`.
    pub protocol: &'static str,
    pub chassis_id: String,
    pub port_id: String,
    pub port_description: String,
    pub system_name: String,
    pub system_description: String,
    pub management: Vec<IpAddr>,
    pub vlan: Option<u16>,
    pub capabilities: Vec<&'static str>,
    pub ttl_s: u16,
    /// The source MAC of the frame — the partner PORT's own address.
    pub source_mac: String,
    /// CDP's platform string (`cisco WS-C2960X-48TS-L`); LLDP has none.
    pub platform: String,
}

impl Partner {
    /// Identity of the far end: its chassis id, which LLDP makes stable per
    /// box (usually the base MAC); CDP's device id is its name.
    pub fn key(&self) -> String {
        if self.chassis_id.is_empty() { self.source_mac.clone() } else { self.chassis_id.clone() }
    }
}

fn ip_from(afi: u8, v: &[u8]) -> Option<IpAddr> {
    match (afi, v.len()) {
        (1, 4) => Some(IpAddr::V4(Ipv4Addr::new(v[0], v[1], v[2], v[3]))),
        (2, 16) => Some(IpAddr::V6(Ipv6Addr::from(<[u8; 16]>::try_from(v).ok()?))),
        _ => None,
    }
}

fn text(v: &[u8]) -> String {
    String::from_utf8_lossy(v).trim_matches(char::from(0)).trim().to_string()
}

/// Chassis/port id by subtype: a MAC is written as one, a network address as
/// an address, anything else (interface name, alias, locally assigned) as text.
fn id_value(subtype: u8, v: &[u8], mac_subtype: u8, addr_subtype: u8) -> String {
    if subtype == mac_subtype && v.len() == 6 {
        mac_text(v)
    } else if subtype == addr_subtype && !v.is_empty() {
        ip_from(v[0], &v[1..]).map(|ip| ip.to_string()).unwrap_or_else(|| text(v))
    } else {
        text(v)
    }
}

const CAP_WORDS: [&str; 11] = ["other", "repeater", "bridge", "wlan-ap", "router", "telephone", "docsis", "station", "c-vlan", "s-vlan", "tpmr"];

/// The payload after the ethertype → [`Partner`]. `None` without the three
/// mandatory TLVs' first (chassis id).
pub fn parse_lldp(payload: &[u8], source_mac: &str) -> Option<Partner> {
    let mut p = Partner { protocol: "lldp", source_mac: source_mac.to_string(), ..Partner::default() };
    let mut at = 0;
    while at + 2 <= payload.len() {
        let head = u16::from_be_bytes([payload[at], payload[at + 1]]);
        let (kind, len) = ((head >> 9) as u8, (head & 0x01ff) as usize);
        at += 2;
        let v = payload.get(at..at + len)?;
        at += len;
        match kind {
            0 => break,
            1 if !v.is_empty() => p.chassis_id = id_value(v[0], &v[1..], 4, 5),
            2 if !v.is_empty() => p.port_id = id_value(v[0], &v[1..], 3, 4),
            3 if v.len() >= 2 => p.ttl_s = u16::from_be_bytes([v[0], v[1]]),
            4 => p.port_description = text(v),
            5 => p.system_name = text(v),
            6 => p.system_description = text(v),
            7 if v.len() >= 4 => {
                let enabled = u16::from_be_bytes([v[2], v[3]]);
                p.capabilities = CAP_WORDS.iter().enumerate().filter(|(i, _)| enabled & (1 << i) != 0).map(|(_, w)| *w).collect();
            }
            8 if v.len() >= 2 => {
                // address string length (incl. subtype byte), subtype, address
                let alen = v[0] as usize;
                if alen >= 1
                    && let Some(addr) = v.get(2..1 + alen)
                    && let Some(ip) = ip_from(v[1], addr)
                {
                    p.management.push(ip);
                }
            }
            // IEEE 802.1 org TLV, subtype 1: the port's VLAN id.
            127 if v.len() >= 6 && v[..3] == [0x00, 0x80, 0xc2] && v[3] == 1 => p.vlan = Some(u16::from_be_bytes([v[4], v[5]])),
            _ => {}
        }
    }
    if p.chassis_id.is_empty() { None } else { Some(p) }
}

/// The CDP PDU after its LLC/SNAP header (version, ttl, checksum, TLVs).
pub fn parse_cdp(pdu: &[u8], source_mac: &str) -> Option<Partner> {
    let mut p = Partner { protocol: "cdp", source_mac: source_mac.to_string(), ttl_s: *pdu.get(1)? as u16, ..Partner::default() };
    let mut at = 4;
    while at + 4 <= pdu.len() {
        let kind = u16::from_be_bytes([pdu[at], pdu[at + 1]]);
        let len = u16::from_be_bytes([pdu[at + 2], pdu[at + 3]]) as usize;
        if len < 4 {
            break;
        }
        let v = pdu.get(at + 4..at + len)?;
        at += len;
        match kind {
            0x0001 => p.chassis_id = text(v),
            0x0003 => p.port_id = text(v),
            0x0005 => p.system_description = text(v),
            0x0006 => p.platform = text(v),
            0x000a if v.len() >= 2 => p.vlan = Some(u16::from_be_bytes([v[0], v[1]])),
            0x0004 if v.len() >= 4 => {
                let bits = u32::from_be_bytes([v[0], v[1], v[2], v[3]]);
                for (bit, word) in [(0x01, "router"), (0x02, "tb-bridge"), (0x04, "sr-bridge"), (0x08, "switch"), (0x10, "host"), (0x20, "igmp"), (0x40, "repeater"), (0x80, "phone")] {
                    if bits & bit != 0 {
                        p.capabilities.push(word);
                    }
                }
            }
            0x0002 | 0x0016 => p.management.extend(cdp_addresses(v)),
            _ => {}
        }
    }
    p.system_name = p.chassis_id.clone();
    if p.chassis_id.is_empty() { None } else { Some(p) }
}

/// CDP's address list: count, then (ptype, plen, proto, alen, addr) each.
fn cdp_addresses(v: &[u8]) -> Vec<IpAddr> {
    let mut out = Vec::new();
    let Some(count) = v.get(..4).map(|c| u32::from_be_bytes([c[0], c[1], c[2], c[3]])) else { return out };
    let mut at = 4;
    for _ in 0..count.min(16) {
        let Some(&plen) = v.get(at + 1) else { break };
        let proto = v.get(at + 2..at + 2 + plen as usize).unwrap_or_default();
        at += 2 + plen as usize;
        let Some(alen) = v.get(at..at + 2).map(|a| u16::from_be_bytes([a[0], a[1]]) as usize) else { break };
        let Some(addr) = v.get(at + 2..at + 2 + alen) else { break };
        at += 2 + alen;
        let afi = if proto == [0xcc] { 1 } else if alen == 16 { 2 } else { 0 };
        if let Some(ip) = ip_from(afi, addr) {
            out.push(ip);
        }
    }
    out
}

/// A whole Ethernet frame → [`Partner`]: LLDP by ethertype (an 802.1Q tag is
/// stepped over), CDP by LLC/SNAP `aa aa 03 00 00 0c 20 00`.
pub fn parse_frame(frame: &[u8]) -> Option<Partner> {
    let src = mac_text(frame.get(6..12)?);
    let mut at = 12;
    let mut ethertype = u16::from_be_bytes([*frame.get(at)?, *frame.get(at + 1)?]);
    if ethertype == 0x8100 {
        at += 4;
        ethertype = u16::from_be_bytes([*frame.get(at)?, *frame.get(at + 1)?]);
    }
    at += 2;
    if ethertype == ETH_P_LLDP {
        return parse_lldp(frame.get(at..)?, &src);
    }
    // An 802.3 length field, then LLC/SNAP with Cisco's OUI and the CDP pid.
    if ethertype <= 1500 && frame.get(at..at + 8)? == [0xaa, 0xaa, 0x03, 0x00, 0x00, 0x0c, 0x20, 0x00] {
        let end = (at + ethertype as usize).min(frame.len());
        return parse_cdp(frame.get(at + 8..end)?, &src);
    }
    None
}

/// What has been heard, per local interface index, and when.
pub type Heard = Arc<Mutex<HashMap<i32, (Partner, Instant)>>>;

pub struct Listener {
    pub heard: Heard,
    /// The reading sockets; memberships are per socket, so they join here.
    fds: Vec<i32>,
}

impl Listener {
    /// Open both sockets and start the reading thread. `Err` names why (no
    /// CAP_NET_RAW is the common one) and nothing is started.
    pub fn start() -> Result<Listener, String> {
        let lldp = raw_socket(ETH_P_LLDP)?;
        let cdp = raw_socket(ETH_P_802_2).ok();
        let heard: Heard = Arc::new(Mutex::new(HashMap::new()));
        let fds: Vec<i32> = std::iter::once(lldp).chain(cdp).collect();
        for &fd in &fds {
            let heard = heard.clone();
            std::thread::Builder::new()
                .name("nic:lldp".into())
                .spawn(move || read_loop(fd, heard))
                .map_err(|e| format!("lldp thread: {e}"))?;
        }
        Ok(Listener { heard, fds })
    }

    /// Join the LLDP and CDP groups on one interface, so its NIC hands those
    /// frames up even without promiscuous mode. Idempotent in the kernel.
    pub fn watch(&self, index: i32) {
        for &fd in &self.fds {
            for group in [LLDP_GROUP, CDP_GROUP] {
                // SAFETY: packet_mreq is plain data; fd lives as long as the process.
                unsafe {
                    let mut mr: libc::packet_mreq = std::mem::zeroed();
                    mr.mr_ifindex = index;
                    mr.mr_type = libc::PACKET_MR_MULTICAST as u16;
                    mr.mr_alen = 6;
                    mr.mr_address[..6].copy_from_slice(&group);
                    libc::setsockopt(fd, libc::SOL_PACKET, libc::PACKET_ADD_MEMBERSHIP, &mr as *const _ as *const libc::c_void, std::mem::size_of::<libc::packet_mreq>() as u32);
                }
            }
        }
    }

    /// The partner last heard on `index`, while its own TTL (or `max_age`,
    /// whichever is longer) has not run out.
    pub fn partner(&self, index: i32, max_age: Duration) -> Option<Partner> {
        let heard = self.heard.lock().ok()?;
        let (p, at) = heard.get(&index)?;
        let ttl = Duration::from_secs(p.ttl_s as u64).max(max_age);
        (at.elapsed() <= ttl).then(|| p.clone())
    }
}

fn raw_socket(protocol: u16) -> Result<i32, String> {
    // SAFETY: a socket call; the descriptor is owned by the reading thread.
    let fd = unsafe { libc::socket(libc::AF_PACKET, libc::SOCK_RAW | libc::SOCK_CLOEXEC, (protocol as i32).to_be()) };
    if fd < 0 {
        let e = std::io::Error::last_os_error();
        return Err(if e.raw_os_error() == Some(libc::EPERM) {
            "LLDP/CDP not heard: AF_PACKET refused (no CAP_NET_RAW)".to_string()
        } else {
            format!("LLDP/CDP socket: {e}")
        });
    }
    Ok(fd)
}

fn read_loop(fd: i32, heard: Heard) {
    let mut buf = vec![0u8; 9216];
    loop {
        // SAFETY: recvfrom into an owned buffer with a sockaddr_ll out-param.
        let (n, sll) = unsafe {
            let mut sll: libc::sockaddr_ll = std::mem::zeroed();
            let mut sl = std::mem::size_of::<libc::sockaddr_ll>() as u32;
            let n = libc::recvfrom(fd, buf.as_mut_ptr() as *mut libc::c_void, buf.len(), 0, &mut sll as *mut _ as *mut libc::sockaddr, &mut sl);
            (n, sll)
        };
        if n <= 0 {
            std::thread::sleep(Duration::from_millis(200));
            continue;
        }
        // Our own outgoing copies (PACKET_OUTGOING = 4) are not a partner.
        if sll.sll_pkttype == 4 {
            continue;
        }
        let Some(p) = parse_frame(&buf[..n as usize]) else { continue };
        // TRAFFIC, counted for the loopback telemetry (ROAD-3472): an LLDP or
        // CDP frame that parsed. The 802.2 socket also hears STP and other
        // LLC frames, which are not what this agent listens for.
        apk_plugin_runner::loopback::packet_received();
        if let Ok(mut h) = heard.lock() {
            h.insert(sll.sll_ifindex, (p, Instant::now()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tlv(kind: u8, v: &[u8]) -> Vec<u8> {
        let head = ((kind as u16) << 9) | v.len() as u16;
        let mut out = head.to_be_bytes().to_vec();
        out.extend(v);
        out
    }

    fn eth(src: [u8; 6], ethertype: u16, payload: &[u8]) -> Vec<u8> {
        let mut f = LLDP_GROUP.to_vec();
        f.extend(src);
        f.extend(ethertype.to_be_bytes());
        f.extend(payload);
        f
    }

    fn switch_lldp() -> Vec<u8> {
        let mut p = tlv(1, &[4, 0x00, 0x1e, 0x13, 0x01, 0x02, 0x03]);
        p.extend(tlv(2, &[5, b'g', b'i', b'1', b'/', b'0', b'/', b'7']));
        p.extend(tlv(3, &120u16.to_be_bytes()));
        p.extend(tlv(4, b"Studio B patch 7"));
        p.extend(tlv(5, b"core-sw-1"));
        p.extend(tlv(6, b"TEG-240WS v2"));
        p.extend(tlv(7, &[0x00, 0x14, 0x00, 0x04]));
        p.extend(tlv(8, &[5, 1, 10, 0, 0, 2, 2, 0, 0, 0, 1, 0]));
        p.extend(tlv(127, &[0x00, 0x80, 0xc2, 1, 0x00, 0x14]));
        p.extend(tlv(0, &[]));
        p
    }

    #[test]
    fn an_lldp_frame_names_the_switch_port_and_vlan() {
        let p = parse_frame(&eth([0, 0x1e, 0x13, 1, 2, 9], ETH_P_LLDP, &switch_lldp())).unwrap();
        assert_eq!(p.protocol, "lldp");
        assert_eq!(p.chassis_id, "00:1e:13:01:02:03");
        assert_eq!(p.port_id, "gi1/0/7");
        assert_eq!((p.system_name.as_str(), p.port_description.as_str()), ("core-sw-1", "Studio B patch 7"));
        assert_eq!((p.ttl_s, p.vlan), (120, Some(20)));
        assert_eq!(p.capabilities, vec!["bridge"]);
        assert_eq!(p.management, vec!["10.0.0.2".parse::<IpAddr>().unwrap()]);
        assert_eq!(p.source_mac, "00:1e:13:01:02:09");
        assert_eq!(p.key(), "00:1e:13:01:02:03");
    }

    #[test]
    fn an_lldp_frame_behind_a_vlan_tag_still_parses() {
        let mut tagged = vec![0x00, 0x14];
        tagged.extend(ETH_P_LLDP.to_be_bytes());
        tagged.extend(switch_lldp());
        assert_eq!(parse_frame(&eth([2; 6], 0x8100, &tagged)).unwrap().system_name, "core-sw-1");
    }

    #[test]
    fn a_truncated_or_chassisless_lldp_is_refused() {
        assert!(parse_lldp(&tlv(5, b"name-only"), "x").is_none());
        let mut cut = switch_lldp();
        cut.truncate(5);
        assert!(parse_lldp(&cut, "x").is_none());
    }

    #[test]
    fn a_cdp_frame_names_device_port_platform_vlan_and_address() {
        let tlv16 = |kind: u16, v: &[u8]| {
            let mut out = kind.to_be_bytes().to_vec();
            out.extend(((v.len() + 4) as u16).to_be_bytes());
            out.extend(v);
            out
        };
        let mut pdu = vec![2, 180, 0, 0];
        pdu.extend(tlv16(0x0001, b"edge-sw.lab"));
        let mut addrs = 1u32.to_be_bytes().to_vec();
        addrs.extend([1, 1, 0xcc, 0, 4, 192, 168, 7, 2]);
        pdu.extend(tlv16(0x0002, &addrs));
        pdu.extend(tlv16(0x0003, b"GigabitEthernet0/3"));
        pdu.extend(tlv16(0x0004, &0x28u32.to_be_bytes()));
        pdu.extend(tlv16(0x0006, b"cisco WS-C2960X-48TS-L"));
        pdu.extend(tlv16(0x000a, &30u16.to_be_bytes()));
        let mut llc = vec![0xaa, 0xaa, 0x03, 0x00, 0x00, 0x0c, 0x20, 0x00];
        llc.extend(&pdu);
        let mut f = CDP_GROUP.to_vec();
        f.extend([0, 0x1b, 0x0d, 1, 1, 1]);
        f.extend((llc.len() as u16).to_be_bytes());
        f.extend(&llc);
        let p = parse_frame(&f).unwrap();
        assert_eq!((p.protocol, p.chassis_id.as_str(), p.port_id.as_str()), ("cdp", "edge-sw.lab", "GigabitEthernet0/3"));
        assert_eq!((p.platform.as_str(), p.vlan, p.ttl_s), ("cisco WS-C2960X-48TS-L", Some(30), 180));
        assert_eq!(p.capabilities, vec!["switch", "igmp"]);
        assert_eq!(p.management, vec!["192.168.7.2".parse::<IpAddr>().unwrap()]);
    }

    #[test]
    fn ordinary_traffic_is_not_a_partner() {
        assert!(parse_frame(&eth([1; 6], 0x0800, &[0x45; 40])).is_none());
        assert!(parse_frame(&[0u8; 10]).is_none());
    }
}
