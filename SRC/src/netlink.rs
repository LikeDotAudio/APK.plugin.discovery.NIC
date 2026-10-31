// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! rtnetlink, by hand on libc: the four dumps this agent asks the kernel for.
//!
//! Owns: one `NETLINK_ROUTE` socket per dump, the request, the multi-part
//! reply, and pure parsers from reply bytes to [`Link`], [`Address`],
//! [`Route`] and [`Neighbour`]. No crate: the wire is a 16-byte header, a
//! fixed family struct and 4-aligned attributes — fewer lines than a
//! dependency's feature list, and the parsers are tested on byte vectors.
//!
//! Dumps need no capability: an unprivileged process may read every table it
//! can see, and with `network_mode: host` that is the host's.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

// Message types (linux/rtnetlink.h, linux/netlink.h).
pub const NLMSG_ERROR: u16 = 2;
pub const NLMSG_DONE: u16 = 3;
pub const RTM_NEWLINK: u16 = 16;
pub const RTM_GETLINK: u16 = 18;
pub const RTM_NEWADDR: u16 = 20;
pub const RTM_GETADDR: u16 = 22;
pub const RTM_NEWROUTE: u16 = 24;
pub const RTM_GETROUTE: u16 = 26;
pub const RTM_NEWNEIGH: u16 = 28;
pub const RTM_GETNEIGH: u16 = 30;
const NLM_F_REQUEST: u16 = 0x01;
const NLM_F_DUMP: u16 = 0x300;
const HDR: usize = 16;

fn align4(n: usize) -> usize {
    (n + 3) & !3
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_ne_bytes(b.get(at..at + 2)?.try_into().ok()?))
}
fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_ne_bytes(b.get(at..at + 4)?.try_into().ok()?))
}
fn i32_at(b: &[u8], at: usize) -> Option<i32> {
    Some(i32::from_ne_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// One netlink message out of a reply buffer: `(type, payload)`. Stops at a
/// truncated or zero-length header rather than looping on it.
pub fn messages(buf: &[u8]) -> Vec<(u16, &[u8])> {
    let mut out = Vec::new();
    let mut at = 0;
    while at + HDR <= buf.len() {
        let Some(len) = u32_at(buf, at).map(|l| l as usize) else { break };
        let Some(kind) = u16_at(buf, at + 4) else { break };
        if len < HDR || at + len > buf.len() {
            break;
        }
        out.push((kind, &buf[at + HDR..at + len]));
        at += align4(len);
    }
    out
}

/// Attributes `(type, value)` from `b`, nested-flag bit stripped.
pub fn attributes(b: &[u8]) -> Vec<(u16, &[u8])> {
    let mut out = Vec::new();
    let mut at = 0;
    while at + 4 <= b.len() {
        let (Some(len), Some(kind)) = (u16_at(b, at), u16_at(b, at + 2)) else { break };
        let len = len as usize;
        if len < 4 || at + len > b.len() {
            break;
        }
        out.push((kind & 0x3fff, &b[at + 4..at + len]));
        at += align4(len);
    }
    out
}

fn string_of(v: &[u8]) -> String {
    String::from_utf8_lossy(v.split(|c| *c == 0).next().unwrap_or_default()).into_owned()
}

/// `aa:bb:cc:dd:ee:ff`, lower case; any length (an InfiniBand address is 20).
pub fn mac_text(v: &[u8]) -> String {
    v.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(":")
}

fn ip_of(family: u8, v: &[u8]) -> Option<IpAddr> {
    match (family as i32, v.len()) {
        (libc::AF_INET, 4) => Some(IpAddr::V4(Ipv4Addr::new(v[0], v[1], v[2], v[3]))),
        (libc::AF_INET6, 16) => Some(IpAddr::V6(Ipv6Addr::from(<[u8; 16]>::try_from(v).ok()?))),
        _ => None,
    }
}

// ─── links ──────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Link {
    pub index: i32,
    pub name: String,
    /// ARPHRD_* (1 ethernet, 772 loopback, 65534 none/tun, 801 wifi monitor…).
    pub hw_type: u16,
    pub flags: u32,
    pub mac: String,
    pub perm_mac: String,
    pub mtu: u32,
    pub master: Option<i32>,
    /// The lower device of a VLAN/macvlan (IFLA_LINK).
    pub link: Option<i32>,
    pub operstate: Option<u8>,
    pub carrier: Option<bool>,
    /// IFLA_INFO_KIND: vlan, bridge, bond, veth, tun, wireguard, macvlan…
    pub kind: String,
    /// IFLA_INFO_SLAVE_KIND: what the master is (bridge, bond).
    pub slave_kind: String,
    pub vlan_id: Option<u16>,
}

const IFLA_ADDRESS: u16 = 1;
const IFLA_IFNAME: u16 = 3;
const IFLA_MTU: u16 = 4;
const IFLA_LINK: u16 = 5;
const IFLA_MASTER: u16 = 10;
const IFLA_OPERSTATE: u16 = 16;
const IFLA_LINKINFO: u16 = 18;
const IFLA_CARRIER: u16 = 33;
const IFLA_PERM_ADDRESS: u16 = 54;
const IFLA_INFO_KIND: u16 = 1;
const IFLA_INFO_DATA: u16 = 2;
const IFLA_INFO_SLAVE_KIND: u16 = 4;
const IFLA_VLAN_ID: u16 = 1;

/// RTM_NEWLINK payload → [`Link`]. ifinfomsg is 16 bytes.
pub fn parse_link(p: &[u8]) -> Option<Link> {
    let mut l = Link { hw_type: u16_at(p, 2)?, index: i32_at(p, 4)?, flags: u32_at(p, 8)?, ..Link::default() };
    for (kind, v) in attributes(p.get(16..)?) {
        match kind {
            IFLA_IFNAME => l.name = string_of(v),
            IFLA_ADDRESS => l.mac = mac_text(v),
            IFLA_PERM_ADDRESS => l.perm_mac = mac_text(v),
            IFLA_MTU => l.mtu = u32_at(v, 0).unwrap_or(0),
            IFLA_MASTER => l.master = i32_at(v, 0),
            IFLA_LINK => l.link = i32_at(v, 0),
            IFLA_OPERSTATE => l.operstate = v.first().copied(),
            IFLA_CARRIER => l.carrier = v.first().map(|c| *c != 0),
            IFLA_LINKINFO => {
                for (ik, iv) in attributes(v) {
                    match ik {
                        IFLA_INFO_KIND => l.kind = string_of(iv),
                        IFLA_INFO_SLAVE_KIND => l.slave_kind = string_of(iv),
                        IFLA_INFO_DATA => {
                            // Only a VLAN's data is read; other kinds number
                            // their attributes differently.
                            if l.kind == "vlan" {
                                l.vlan_id = attributes(iv).into_iter().find(|(k, _)| *k == IFLA_VLAN_ID).and_then(|(_, d)| u16_at(d, 0));
                            }
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    Some(l)
}

/// RFC 2863 operstate, as the kernel numbers it.
pub fn operstate_word(s: Option<u8>) -> &'static str {
    match s {
        Some(1) => "notpresent",
        Some(2) => "down",
        Some(3) => "lowerlayerdown",
        Some(4) => "testing",
        Some(5) => "dormant",
        Some(6) => "up",
        _ => "unknown",
    }
}

// ─── addresses ──────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
pub struct Address {
    pub index: i32,
    pub ip: IpAddr,
    pub prefix: u8,
    pub scope: u8,
    pub flags: u32,
    pub label: String,
    pub broadcast: Option<IpAddr>,
    /// Valid lifetime in seconds; `None` is forever (0xffffffff).
    pub valid_s: Option<u32>,
    pub preferred_s: Option<u32>,
}

const IFA_ADDRESS: u16 = 1;
const IFA_LOCAL: u16 = 2;
const IFA_LABEL: u16 = 3;
const IFA_BROADCAST: u16 = 4;
const IFA_CACHEINFO: u16 = 6;
const IFA_FLAGS: u16 = 8;

/// RTM_NEWADDR payload → [`Address`]. ifaddrmsg is 8 bytes. On a
/// point-to-point link IFA_ADDRESS is the PEER; IFA_LOCAL is ours, so it wins.
pub fn parse_address(p: &[u8]) -> Option<Address> {
    let family = *p.first()?;
    let (prefix, flags8, scope, index) = (*p.get(1)?, *p.get(2)?, *p.get(3)?, i32_at(p, 4)?);
    let (mut local, mut address, mut broadcast) = (None, None, None);
    let (mut label, mut flags, mut valid_s, mut preferred_s) = (String::new(), flags8 as u32, None, None);
    let forever = |x: u32| if x == u32::MAX { None } else { Some(x) };
    for (kind, v) in attributes(p.get(8..)?) {
        match kind {
            IFA_LOCAL => local = ip_of(family, v),
            IFA_ADDRESS => address = ip_of(family, v),
            IFA_BROADCAST => broadcast = ip_of(family, v),
            IFA_LABEL => label = string_of(v),
            IFA_FLAGS => flags = u32_at(v, 0).unwrap_or(flags),
            IFA_CACHEINFO => {
                preferred_s = u32_at(v, 0).and_then(forever);
                valid_s = u32_at(v, 4).and_then(forever);
            }
            _ => {}
        }
    }
    Some(Address { index, ip: local.or(address)?, prefix, scope, flags, label, broadcast, valid_s, preferred_s })
}

pub fn scope_word(scope: u8) -> &'static str {
    match scope {
        0 => "global",
        200 => "site",
        253 => "link",
        254 => "host",
        _ => "other",
    }
}

/// The IFA_F_* flags that say something an operator acts on.
pub fn address_flag_words(flags: u32, family_v6: bool) -> Vec<&'static str> {
    let mut out = Vec::new();
    for (bit, word) in [
        (0x01, if family_v6 { "temporary" } else { "secondary" }),
        (0x02, "nodad"),
        (0x04, "optimistic"),
        (0x08, "dadfailed"),
        (0x20, "deprecated"),
        (0x40, "tentative"),
        (0x80, "permanent"),
        (0x100, "mngtmpaddr"),
        (0x800, "stable-privacy"),
    ] {
        if flags & bit != 0 {
            out.push(word);
        }
    }
    out
}

// ─── routes ─────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
pub struct Route {
    pub family_v6: bool,
    pub dst: Option<IpAddr>,
    pub dst_len: u8,
    pub gateway: Option<IpAddr>,
    pub oif: Option<i32>,
    pub metric: Option<u32>,
    pub table: u32,
    /// RTPROT_*: 2 kernel, 3 boot, 4 static, 9 ra, 16 dhcp.
    pub protocol: u8,
    pub prefsrc: Option<IpAddr>,
}

const RTA_DST: u16 = 1;
const RTA_OIF: u16 = 4;
const RTA_GATEWAY: u16 = 5;
const RTA_PRIORITY: u16 = 6;
const RTA_PREFSRC: u16 = 7;
const RTA_TABLE: u16 = 15;

/// RTM_NEWROUTE payload → [`Route`]. rtmsg is 12 bytes.
pub fn parse_route(p: &[u8]) -> Option<Route> {
    let family = *p.first()?;
    let mut r = Route {
        family_v6: family as i32 == libc::AF_INET6,
        dst: None,
        dst_len: *p.get(1)?,
        gateway: None,
        oif: None,
        metric: None,
        table: *p.get(4)? as u32,
        protocol: *p.get(5)?,
        prefsrc: None,
    };
    for (kind, v) in attributes(p.get(12..)?) {
        match kind {
            RTA_DST => r.dst = ip_of(family, v),
            RTA_GATEWAY => r.gateway = ip_of(family, v),
            RTA_OIF => r.oif = i32_at(v, 0),
            RTA_PRIORITY => r.metric = u32_at(v, 0),
            RTA_PREFSRC => r.prefsrc = ip_of(family, v),
            RTA_TABLE => r.table = u32_at(v, 0).unwrap_or(r.table),
            _ => {}
        }
    }
    Some(r)
}

pub fn route_protocol_word(p: u8) -> &'static str {
    match p {
        2 => "kernel",
        3 => "boot",
        4 => "static",
        9 => "ra",
        16 => "dhcp",
        _ => "other",
    }
}

// ─── neighbours ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
pub struct Neighbour {
    pub index: i32,
    pub ip: IpAddr,
    pub mac: Option<String>,
    pub state: u16,
    pub router: bool,
}

const NDA_DST: u16 = 1;
const NDA_LLADDR: u16 = 2;
pub const NUD_INCOMPLETE: u16 = 0x01;
pub const NUD_FAILED: u16 = 0x20;
pub const NUD_NOARP: u16 = 0x40;
const NTF_ROUTER: u8 = 0x80;

/// RTM_NEWNEIGH payload → [`Neighbour`]. ndmsg is 12 bytes.
pub fn parse_neighbour(p: &[u8]) -> Option<Neighbour> {
    let family = *p.first()?;
    let (index, state, flags) = (i32_at(p, 4)?, u16_at(p, 8)?, *p.get(10)?);
    let (mut ip, mut mac) = (None, None);
    for (kind, v) in attributes(p.get(12..)?) {
        match kind {
            NDA_DST => ip = ip_of(family, v),
            NDA_LLADDR if !v.is_empty() => mac = Some(mac_text(v)),
            _ => {}
        }
    }
    Some(Neighbour { index, ip: ip?, mac, state, router: flags & NTF_ROUTER != 0 })
}

/// NUD_* — the most significant bit set names it.
pub fn nud_word(state: u16) -> &'static str {
    for (bit, word) in [
        (0x80, "permanent"),
        (0x40, "noarp"),
        (0x20, "failed"),
        (0x10, "probe"),
        (0x08, "delay"),
        (0x04, "stale"),
        (0x02, "reachable"),
        (0x01, "incomplete"),
    ] {
        if state & bit != 0 {
            return word;
        }
    }
    "none"
}

// ─── the socket ─────────────────────────────────────────────────────────────

/// Ask for one dump and collect every payload of `want`. The family byte
/// leads every request struct; `len` is that struct's size, zero-filled.
fn dump(request: u16, family: u8, len: usize, want: u16) -> Result<Vec<Vec<u8>>, String> {
    // SAFETY: plain socket calls on a descriptor this function owns and closes.
    unsafe {
        let fd = libc::socket(libc::AF_NETLINK, libc::SOCK_RAW | libc::SOCK_CLOEXEC, libc::NETLINK_ROUTE);
        if fd < 0 {
            return Err(format!("netlink socket: {}", std::io::Error::last_os_error()));
        }
        let tv = libc::timeval { tv_sec: 2, tv_usec: 0 };
        libc::setsockopt(fd, libc::SOL_SOCKET, libc::SO_RCVTIMEO, &tv as *const _ as *const libc::c_void, std::mem::size_of::<libc::timeval>() as u32);
        let total = HDR + len;
        let mut msg = vec![0u8; total];
        msg[0..4].copy_from_slice(&(total as u32).to_ne_bytes());
        msg[4..6].copy_from_slice(&request.to_ne_bytes());
        msg[6..8].copy_from_slice(&(NLM_F_REQUEST | NLM_F_DUMP).to_ne_bytes());
        msg[8..12].copy_from_slice(&1u32.to_ne_bytes());
        msg[HDR] = family;
        let mut sa: libc::sockaddr_nl = std::mem::zeroed();
        sa.nl_family = libc::AF_NETLINK as u16;
        let sent = libc::sendto(fd, msg.as_ptr() as *const libc::c_void, total, 0, &sa as *const _ as *const libc::sockaddr, std::mem::size_of::<libc::sockaddr_nl>() as u32);
        if sent < 0 {
            let e = std::io::Error::last_os_error();
            libc::close(fd);
            return Err(format!("netlink send: {e}"));
        }
        let mut out = Vec::new();
        let mut buf = vec![0u8; 64 * 1024];
        'read: loop {
            let n = libc::recv(fd, buf.as_mut_ptr() as *mut libc::c_void, buf.len(), 0);
            if n <= 0 {
                let e = std::io::Error::last_os_error();
                libc::close(fd);
                return Err(format!("netlink recv: {e}"));
            }
            for (kind, payload) in messages(&buf[..n as usize]) {
                match kind {
                    NLMSG_DONE => break 'read,
                    NLMSG_ERROR => {
                        let code = i32_at(payload, 0).unwrap_or(0);
                        if code != 0 {
                            libc::close(fd);
                            return Err(format!("netlink error {}", std::io::Error::from_raw_os_error(-code)));
                        }
                        break 'read;
                    }
                    k if k == want => out.push(payload.to_vec()),
                    _ => {}
                }
            }
        }
        libc::close(fd);
        Ok(out)
    }
}

pub fn links() -> Result<Vec<Link>, String> {
    Ok(dump(RTM_GETLINK, libc::AF_UNSPEC as u8, 16, RTM_NEWLINK)?.iter().filter_map(|p| parse_link(p)).collect())
}
pub fn addresses() -> Result<Vec<Address>, String> {
    Ok(dump(RTM_GETADDR, libc::AF_UNSPEC as u8, 8, RTM_NEWADDR)?.iter().filter_map(|p| parse_address(p)).collect())
}
pub fn routes() -> Result<Vec<Route>, String> {
    let mut all = Vec::new();
    for family in [libc::AF_INET, libc::AF_INET6] {
        all.extend(dump(RTM_GETROUTE, family as u8, 12, RTM_NEWROUTE)?.iter().filter_map(|p| parse_route(p)));
    }
    Ok(all)
}
pub fn neighbours() -> Result<Vec<Neighbour>, String> {
    Ok(dump(RTM_GETNEIGH, libc::AF_UNSPEC as u8, 12, RTM_NEWNEIGH)?.iter().filter_map(|p| parse_neighbour(p)).collect())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn rta(kind: u16, v: &[u8]) -> Vec<u8> {
        let mut out = ((4 + v.len()) as u16).to_ne_bytes().to_vec();
        out.extend(kind.to_ne_bytes());
        out.extend(v);
        while !out.len().is_multiple_of(4) {
            out.push(0);
        }
        out
    }

    #[test]
    fn a_link_reads_name_macs_mtu_and_vlan() {
        let mut p = vec![0u8, 0];
        p.extend(1u16.to_ne_bytes()); // ARPHRD_ETHER
        p.extend(7i32.to_ne_bytes());
        p.extend(0x1043u32.to_ne_bytes()); // UP|BROADCAST|RUNNING|MULTICAST
        p.extend(0u32.to_ne_bytes());
        p.extend(rta(IFLA_IFNAME, b"eth0.20\0"));
        p.extend(rta(IFLA_ADDRESS, &[0x00, 0x1b, 0x21, 0xaa, 0xbb, 0xcc]));
        p.extend(rta(IFLA_PERM_ADDRESS, &[0x00, 0x1b, 0x21, 0xaa, 0xbb, 0xcd]));
        p.extend(rta(IFLA_MTU, &1500u32.to_ne_bytes()));
        p.extend(rta(IFLA_LINK, &2i32.to_ne_bytes()));
        p.extend(rta(IFLA_OPERSTATE, &[6]));
        p.extend(rta(IFLA_CARRIER, &[1]));
        let mut info = rta(IFLA_INFO_KIND, b"vlan\0");
        info.extend(rta(IFLA_INFO_DATA | 0x8000, &rta(IFLA_VLAN_ID, &20u16.to_ne_bytes())));
        p.extend(rta(IFLA_LINKINFO | 0x8000, &info));
        let l = parse_link(&p).unwrap();
        assert_eq!((l.index, l.name.as_str(), l.mtu, l.hw_type), (7, "eth0.20", 1500, 1));
        assert_eq!(l.mac, "00:1b:21:aa:bb:cc");
        assert_eq!(l.perm_mac, "00:1b:21:aa:bb:cd");
        assert_eq!((l.kind.as_str(), l.vlan_id, l.link), ("vlan", Some(20), Some(2)));
        assert_eq!((operstate_word(l.operstate), l.carrier), ("up", Some(true)));
    }

    #[test]
    fn a_point_to_point_address_is_ours_not_the_peers() {
        let mut p = vec![libc::AF_INET as u8, 24, 0, 0];
        p.extend(3i32.to_ne_bytes());
        p.extend(rta(IFA_ADDRESS, &[10, 0, 0, 1]));
        p.extend(rta(IFA_LOCAL, &[10, 0, 0, 2]));
        p.extend(rta(IFA_LABEL, b"eth0\0"));
        let mut cache = 100u32.to_ne_bytes().to_vec();
        cache.extend(u32::MAX.to_ne_bytes());
        cache.extend([0u8; 8]);
        p.extend(rta(IFA_CACHEINFO, &cache));
        let a = parse_address(&p).unwrap();
        assert_eq!(a.ip, "10.0.0.2".parse::<IpAddr>().unwrap());
        assert_eq!((a.prefix, a.index, a.label.as_str()), (24, 3, "eth0"));
        assert_eq!((a.preferred_s, a.valid_s), (Some(100), None));
    }

    #[test]
    fn a_v6_address_reads_scope_and_flags() {
        let mut p = vec![libc::AF_INET6 as u8, 64, 0, 253];
        p.extend(2i32.to_ne_bytes());
        let ip: Ipv6Addr = "fe80::21b:21ff:feaa:bbcc".parse().unwrap();
        p.extend(rta(IFA_ADDRESS, &ip.octets()));
        p.extend(rta(IFA_FLAGS, &0x880u32.to_ne_bytes()));
        let a = parse_address(&p).unwrap();
        assert_eq!(scope_word(a.scope), "link");
        assert_eq!(address_flag_words(a.flags, true), vec!["permanent", "stable-privacy"]);
    }

    #[test]
    fn a_default_route_names_its_gateway_interface_and_metric() {
        let mut p = vec![libc::AF_INET as u8, 0, 0, 0, 254, 16, 0, 1];
        p.extend(0u32.to_ne_bytes());
        p.extend(rta(RTA_GATEWAY, &[192, 168, 1, 1]));
        p.extend(rta(RTA_OIF, &2i32.to_ne_bytes()));
        p.extend(rta(RTA_PRIORITY, &100u32.to_ne_bytes()));
        let r = parse_route(&p).unwrap();
        assert_eq!((r.dst_len, r.oif, r.metric, r.table), (0, Some(2), Some(100), 254));
        assert_eq!(r.gateway, Some("192.168.1.1".parse().unwrap()));
        assert_eq!(route_protocol_word(r.protocol), "dhcp");
    }

    #[test]
    fn a_neighbour_reads_ip_mac_state_and_router_flag() {
        let mut p = vec![libc::AF_INET6 as u8, 0, 0, 0];
        p.extend(2i32.to_ne_bytes());
        p.extend(0x02u16.to_ne_bytes());
        p.extend([0x80, 1]);
        let ip: Ipv6Addr = "fe80::1".parse().unwrap();
        p.extend(rta(NDA_DST, &ip.octets()));
        p.extend(rta(NDA_LLADDR, &[0xa0, 0x36, 0x9f, 1, 2, 3]));
        let n = parse_neighbour(&p).unwrap();
        assert_eq!((n.index, n.router, nud_word(n.state)), (2, true, "reachable"));
        assert_eq!(n.mac.as_deref(), Some("a0:36:9f:01:02:03"));
    }

    #[test]
    fn messages_walk_a_multipart_reply_and_stop_on_a_truncated_one() {
        let mut buf = Vec::new();
        for (kind, body) in [(RTM_NEWNEIGH, vec![1u8, 2, 3]), (NLMSG_DONE, vec![0u8; 4])] {
            let len = (HDR + body.len()) as u32;
            buf.extend(len.to_ne_bytes());
            buf.extend(kind.to_ne_bytes());
            buf.extend([0u8; 10]);
            buf.extend(&body);
            while !buf.len().is_multiple_of(4) {
                buf.push(0);
            }
        }
        let m = messages(&buf);
        assert_eq!(m.len(), 2);
        assert_eq!(m[0], (RTM_NEWNEIGH, &[1u8, 2, 3][..]));
        assert_eq!(m[1].0, NLMSG_DONE);
        assert_eq!(messages(&buf[..10]).len(), 0);
        let mut bad = buf.clone();
        bad[0..4].copy_from_slice(&999u32.to_ne_bytes());
        assert!(messages(&bad).is_empty(), "a length past the buffer is not read past it");
    }
}
