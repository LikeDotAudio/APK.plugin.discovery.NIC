# APK:plugin:NIC

**Documentation:** [Manual](Documentation/%F0%9F%A7%A9Manual%20and%20Artifacts/MANUAL.md) · [Contracts](Documentation/%F0%9F%A4%9DStandards%20and%20Protocols/CONTRACTS.md) · [Character](Documentation/%F0%9F%8F%9BPhilosophy/CHARACTER.md) · [Development ideas](Documentation/%F0%9F%92%A1Notes%20and%20Ideas/DEVELOPMENT-IDEAS.md)

This machine's network interfaces on the bus: **what is there, what is plugged into it, which MAC,
which IP** — every interface, every address, the gateways and resolvers, the ARP/NDP neighbours, and
the switch and port at the far end of each wired port (LLDP/CDP, heard passively). Read-only.

**Wiki:** [Documentation/README.md](Documentation/README.md) — principles, architecture, delivery.

| | |
|---|---|
| **Recipe** | `Docker/docker-compose.yml` — no Dockerfile: it runs a binary from the shared plugin image built by `PODS/POD.THICK/DISCOVERY.Engine/Docker/Dockerfile`, extending `plugin-host` in `DISCOVERY.Engine/Docker/plugin-base.yml` |
| **Source** | `SRC/` — crate `apkaudio-nic`, a member of the `DISCOVERY.Engine/SRC` workspace (as `members/PLUGIN.NIC`) that also builds from this repository alone; bins `apk-nic` (`main!(token = "nic", run = [run_nic_agent], panels = [nic])`) and `apk-nic-list` (one survey as JSON, no broker) |
| **Container** | `Plugin-NIC`, command `apk-nic` |
| **Profile** | `discovery` |
| **Network** | host — the host's netns is what netlink and `/sys/class/net` describe |
| **Capability** | `NET_RAW`, for the LLDP/CDP listen only; without it everything else still publishes and `detail` says why no partner is heard |
| **Talks to** | the broker; the kernel (rtnetlink dumps, sysfs); listens — never sends — on each wired port |
| **Bus token** | `nic` |
| **CI** | `.github/workflows/ci.yml` → `LikeDotAudio/APK.plugin.SDK` `plugin-ci.yml@sdk-v0.9` (cargo test + clippy alone, api shape, compose config) |

## On the bus

Under `APK.audio/System/Protocols/nic`, every leaf QoS 0, **never retained**, restated every
`interval_s` (10 s):

| Topic | What |
|---|---|
| `Device/Interface/<key>/<field>` | one per interface. `<key>` is the MAC (the burned-in one when the driver reports it) for hardware, the interface name for virtual links. Fields: `name model role physical mac perm_mac mtu admin operstate carrier speed duplex bus driver slot hw_ids product alias master lower vlan ipv4 ipv6 addresses gateway4 gateway6 dns neighbours partner partner_protocol partner_system partner_port partner_vlan partner_mgmt rx_/tx_ bytes packets errors dropped last_online online_since`. `addresses` is a JSON array (ip, prefix, scope, flags, lifetimes, `dynamic`). |
| `Device/Neighbor/<mac>/<field>` | every ARP/NDP neighbour with a MAC (`failed`, `incomplete`, `noarp` and multicast left out), one row per MAC per interface: `mac ips interface interface_key state router gateway name last_online`. |
| `Device/Partner/<chassis>/<field>` | the far end of a cable, from LLDP or CDP: `protocol chassis_id name system_description platform port_id port_description vlan management capabilities ttl_s source_mac interface interface_key last_online`, kept for the partner's TTL (at least `lldp_hold_s`). |
| `outgoing/command` | `refresh` (not retained): sweep now. The only thing it can be asked. |
| `incoming/state`, `Agent/*` | `listening` (`partial` when a netlink table could not be read), with a `detail` such as `19 interfaces, 26 neighbours, 0 link partners; LLDP/CDP listening`. |
| `APK.audio/System/Gui/Panels/nic-<key>` | one panel per interface (`gui/nic/nic.json`, `device_path` `Interface/+`), Device Consoles. |
| `APK.audio/Discovery/nic/<id>`, `…/lldp/<id>` | presence: neighbours (identity = MAC) and link partners (identity = chassis id); a neighbour leaving the kernel table, or a partner whose TTL runs out, is said gone. |

`ignore_kinds` (config.ini, default `veth`) keeps container plumbing off the bus.

## Try it

```sh
cd PODS/POD.THICK/DISCOVERY.Engine/SRC
cargo test -p apkaudio-nic
cargo run -q -p apkaudio-nic --bin apk-nic-list            # one survey as JSON
# hear the switch (needs CAP_NET_RAW; a switch speaks every 30 s):
docker run --rm --network host --cap-drop ALL --cap-add NET_RAW -v "$PWD/target/debug/apk-nic-list:/x:ro" rust:1-slim /x --lldp 35
```

Self test over the bus: publish `engaged` (retained) to `outgoing/selftest`, then `all` to
`outgoing/selftest_run`. `Own` depth proves the config, the mailbox, a baked LLDP frame and the
netlink bounds check; `Device` depth asks the kernel for its links.

<!-- wiki:smoke -->
**Smoke test** — ✅ PASS 2/2 since 2026-10-31 12:49 EDT — [results](Documentation/%F0%9F%A7%A9Manual%20and%20Artifacts/SMOKE.md)
<!-- /wiki:smoke -->
