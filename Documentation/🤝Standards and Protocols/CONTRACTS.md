# PLUGIN.NIC contracts

← [Standards and Protocols](INDEX.md) · [Wiki home](../README.md) · [Repo README](../../README.md)

Every contract that this code keeps. Paths are under `SRC/`.

## MQTT topics

Under `APK.audio/System/Protocols/nic`, QoS 0, never retained, restated every `interval_s` (`src/publish.rs`).

| Topic | Fields |
|---|---|
| `Device/Interface/{mac or name}/{field}` | the 44 `INTERFACE_KEYS` (`src/publish.rs:36`) |
| `Device/Neighbor/{mac}/{field}` | `mac`, `ips`, `interface`, `interface_key`, `state`, `router`, `gateway`, `name`, `last_online` |
| `Device/Partner/{chassis}/{field}` | `protocol`, `chassis_id`, `name`, `system_description`, `platform`, `port_id`, `port_description`, `vlan`, `management`, `capabilities`, `ttl_s`, `source_mac`, `interface`, `interface_key`, `last_online` |
| `outgoing/command` (subscribe) | `refresh`, not retained (`src/lib.rs:37`, `:151`) |

An empty value is `-`. Identity is the permanent MAC, never an IP address (`src/survey.rs:7`).

Presence protocols: `nic` (neighbours), `nic_interface` (own interfaces, `src/publish.rs:34`), `lldp` (partners).

## Kernel and wire interfaces

| Interface | Use | Kept by |
|---|---|---|
| rtnetlink `RTM_GETLINK`, `GETADDR`, `GETROUTE`, `GETNEIGH` | read only, no capability | `src/netlink.rs` |
| `/sys/class/net/<if>` | hardware, speed, counters | `src/sysfs.rs` |
| LLDP ethertype `0x88cc`, group `01:80:c2:00:00:0e` | listen | `src/lldp.rs:24` |
| CDP group `01:00:0c:cc:cc:cc` over 802.3 LLC | listen | `src/lldp.rs:27` |

## Command line

`apk-nic-list [--lldp SECONDS]` prints one survey as JSON.

## Configuration keys (`config.ini`, `[nic]`)

`raise` = `compose`, `serves` = `nic, nic_interface, lldp`, `interval_s` = 10, `ignore_kinds` = `veth`, `sysfs_root` = `/sys`, `resolv_conf` = `/etc/resolv.conf`, `lldp` = `on`, `lldp_hold_s` = 120, `presence_protocols`, `presence_inactive_after_s` = 0, `panels_expire_after_s` = 30. A missing or bad key is named, never guessed (`src/lib.rs:51`).

## Shared runner contracts

The binary is built on `apk-plugin-runner` (the `APK.plugin.SDK` repository). The runner keeps these contracts for this module. File paths are those of the monorepo engine tree.

| Contract | Value | Kept by |
|---|---|---|
| Broker | `MQTT_HOST`, `MQTT_PORT`, `APK_MQTT_USERNAME`, `APK_MQTT_PASSWORD` | `DISCOVERY.Engine/SRC/RUNNER/src/lib.rs:363` (usage text), `Docker/plugin-base.yml` |
| Config, retained | `APK.audio/System/Protocols/nic/config` (the compiled-in `config.ini` as JSON), `/status` = `online`, `/host` on a broker the bench owns | `DISCOVERY.Engine/SRC/RUNNER/src/wire.rs:181` |
| Last will, retained | `APK.audio/System/Protocols/nic/incoming/state` = `unavailable` | `DISCOVERY.Engine/SRC/RUNNER/src/wire.rs:36` |
| Tick | `APK.audio/System/Protocols/nic/incoming/telemetry`: `uptime_s`, `pid`, `last_tick_age_s`, `image_rev`, `counters` | `DISCOVERY.Engine/SRC/RUNNER/src/lib.rs:409` |
| API description | `APK.audio/System/Protocols/nic/incoming/api` (retained); asked again on `APK.audio/System/Protocols/nic/outgoing/api_get` | `DISCOVERY.Engine/SRC/RUNNER/src/api.rs:262`, `wire.rs:152` |
| Self test | `APK.audio/System/Protocols/nic/outgoing/selftest` and `/outgoing/selftest_run`; the result comes back in the `incoming/` family | `DISCOVERY.Engine/SRC/RUNNER/src/wire.rs:159`, `wire.rs:337` |
| Override | `APK_PLUGIN_CONFIG` = a `config.ini` file that replaces the compiled-in one | `DISCOVERY.Engine/SRC/RUNNER/src/group.rs:34` |
| Watchdog | `APK_PLUGIN_STALL_SECS` (default 120), `APK_PLUGIN_DRAIN_SECS` (default 8), `APK_POD` | `DISCOVERY.Engine/SRC/RUNNER/src/lib.rs:369` |
| Command line | no arguments runs; `--help`, `--version` print and exit; anything else exits 2 | `DISCOVERY.Engine/SRC/RUNNER/src/lib.rs:355` |
| Disable | `enabled = false` in the module section: the process idles and reports `stub`, "disabled in config" | `DISCOVERY.Engine/SRC/RUNNER/src/lib.rs:446` |
| Health check | `apk-plugin-health` reads the file the tick writes | `DISCOVERY.Engine/Docker/plugin-base.yml` |
| Loopback telemetry | `GET /status` and `GET /telemetry` on `127.0.0.1:8205`; `APK_TELEMETRY_PORT` moves it, `0` turns it off | `SRC` `agent.toml` `[telemetry]`, `DISCOVERY.Engine/SRC/RUNNER/src/loopback.rs:53` |
| Presence, retained | `APK.audio/Discovery/nic/{deviceId}`, plus a `presence_topic` leaf beside each device | `DISCOVERY.Engine/SRC/RUNNER/src/presence/mod.rs:4` |
| Device panels, retained | `APK.audio/System/Gui/Panels/<key>`, built from `gui/manifest.json` and its template | `DISCOVERY.Engine/SRC/RUNNER/src/panels.rs:92` |

## Additions from the line-by-line audit

Paths follow the convention at the top of this page.

### Bus, host and container

| Contract | Detail | Kept at |
|---|---|---|
| Interface addresses | JSON with `ip`, `prefix`, `scope`, `flags`, `label`, `broadcast`, `valid_s`, `preferred_s`, `dynamic` | `src/publish.rs:81-87` |
| Presence | classes `Network Interface`, `Router`, `Network host`, `Switch`, `Network device`; extras `nic_interface`, `nic_neighbor`, `nic_partner` | `src/publish.rs:229-290` |
| Agent state | `AgentReport` | `src/lib.rs:239-244` |
| Panel | `device_path` `Interface/+` | `gui/manifest.json` |
| sysfs attributes | `speed`, `duplex`, `wireless`, `phy80211`, `ifalias`, `device/*`, `statistics/*`; `resolv.conf` `nameserver` lines | `src/sysfs.rs` |
| `apk-nic-list` | exit 2 on a usage error | `src/bin/apk-nic-list.rs` |
| Container | `cap_add: NET_RAW`, profile `discovery` | `Docker/docker-compose.yml` |

## Audit coverage

**Read line by line** (16 files): `.github/workflows/ci.yml`, `.gitignore`, `Docker/docker-compose.yml`, `SRC/Cargo.toml`, `SRC/agent.toml`, `SRC/config.ini`, `SRC/gui/manifest.json`, `SRC/src/bin/apk-nic-list.rs`, `SRC/src/bin/apk-nic.rs`, `SRC/src/lib.rs`, `SRC/src/lldp.rs`, `SRC/src/netlink.rs`, `SRC/src/publish.rs`, `SRC/src/self_test.rs`, `SRC/src/survey.rs`, `SRC/src/sysfs.rs`.

Limit of that reading: blank lines, comment-only `//` lines, lines that hold only a closing bracket, and inline `#[cfg(test)]` modules were left out. A line was cut at 300 characters.

**Scanned by script only** for widget types and topics: `SRC/gui/nic/nic.json`.

*Part of APK.audio. MIT Licence.*
