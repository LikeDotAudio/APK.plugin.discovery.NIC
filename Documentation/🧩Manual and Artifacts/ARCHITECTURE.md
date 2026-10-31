# Architecture of PLUGIN.NIC

← [Manual and Artifacts](INDEX.md) · [Repo README](../../README.md)

| Part | File | What |
|---|---|---|
| Entry point | `SRC/src/bin/apk-nic.rs` | `apk_plugin_runner::main!(…, panels = [nic])` — the runner owns the session, last will, `config`, `incoming/api`, self test, health file and the interface panels. |
| Survey CLI | `SRC/src/bin/apk-nic-list.rs` | One survey printed as JSON; `--lldp N` listens N seconds first. No broker. |
| Agent | `SRC/src/lib.rs` `run_nic_agent` | Sweeps every `interval_s` (or at once on `outgoing/command` = `refresh`), says every leaf unkept, sights neighbours and partners for presence and says them gone when they leave. |
| rtnetlink | `SRC/src/netlink.rs` | Hand-rolled on libc: `RTM_GETLINK/GETADDR/GETROUTE/GETNEIGH` dumps and pure parsers (tested on byte vectors). No capability. |
| sysfs | `SRC/src/sysfs.rs` | `/sys/class/net/<if>`: bus, driver, slot, PCI/USB ids, speed, duplex, wireless, counters. |
| LLDP/CDP | `SRC/src/lldp.rs` | Two `AF_PACKET` sockets (0x88cc, 802.2) + multicast memberships per wired port; TLV parsers. Listens only. Needs `NET_RAW`. |
| Join | `SRC/src/survey.rs` | Interfaces keyed by MAC (hardware) or name (virtual); addresses, default routes (main table) and neighbours joined per interface. |
| Publisher | `SRC/src/publish.rs` | Pure: survey → leaves, presence sightings, the `apk-nic-list` document. A test holds every panel binding to `INTERFACE_KEYS`. |
| Panel | `SRC/gui/manifest.json`, `SRC/gui/nic/nic.json` | Family `nic`, `device_path` `Interface/+`, tab `9_NIC`, tree `7_Device_Consoles`. |
| Settings | `SRC/config.ini` `[nic]`, `Settings::from_ini` | `interval_s`, `ignore_kinds`, `sysfs_root`, `resolv_conf`, `lldp`, `lldp_hold_s`; presence and panel keys read by the runner. |
| Self test | `SRC/src/self_test.rs` | Own: mailbox, config, LLDP frame, netlink bounds. Device: the kernel answers `RTM_GETLINK`. |
| Container | `Docker/docker-compose.yml` | `extends: plugin-host`, profile `discovery`, `cap_add: [NET_RAW]`. |

## Bus

Token `nic`: `APK.audio/System/Protocols/nic/Device/{Interface,Neighbor,Partner}/<key>/<field>`,
unkept, restated each sweep; `outgoing/command` `refresh`. The full field list is in the
[repo README](../../README.md#on-the-bus).

## Known gaps

* `dns` is the resolver file the container sees; on a systemd-resolved host that is the stub
  `127.0.0.53`, not the upstream servers.
* LLDP/CDP is passive: a switch that does not announce (or a port that filters 01:80:c2:00:00:0e)
  leaves `partner` at `-`. No LLDP is sent, so the switch does not learn this host from it.
* No MAC vendor lookup yet (LIB.MAC_LOOKUP is not a dependency of this crate).
* Wi-Fi interfaces are listed (role `wifi`) but their radio, SSID and signal belong to PLUGIN.WIFI.
