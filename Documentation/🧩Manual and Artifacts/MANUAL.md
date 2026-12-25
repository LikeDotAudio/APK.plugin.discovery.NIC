# PLUGIN.NIC operator manual

← [Manual and Artifacts](INDEX.md) · [Wiki home](../README.md) · [Repo README](../../README.md)

This manual is in ASD-STE100 Simplified Technical English.

## Purpose

This plugin shows the network interfaces of this computer. It shows what is plugged in, the addresses, the neighbours and the switch port at the far end of each cable. It sends nothing on the wire to find them.

## Before you start

- The broker must run on the node.
- The computer must run Linux.
- The node must have the `discovery` role.
- LLDP and CDP need the capability `CAP_NET_RAW`. The compose file grants it.

## Start the plugin

1. Open a terminal in the APK.audio monorepo.
2. Start the container:

```sh
COMPOSE_PROFILES=discovery docker compose -f 'PODS/POD.THICK/PLUGINS/PLUGIN.NIC/Docker/docker-compose.yml' up -d
```

3. Wait 10 seconds.
4. Read `APK.audio/System/Protocols/nic/Device/Interface/#`.

## Screen description

Each interface presents one panel.

![Shipped NIC panel template](../%F0%9F%93%B8Shots/panel-interface.png)

The picture shows the shipped panel template with no device. The Touch Panel Builder draws it. The panel has three pages.

## Operate

### Read the wiring

1. Open the panel of an interface.
2. Read `partner` for the switch and the port at the far end.
3. Wait up to 35 seconds after a cable change. A switch announces itself about every 30 seconds.

### Update at once

1. Publish `refresh` to `APK.audio/System/Protocols/nic/outgoing/command`. Do not retain it.

### Read without the broker

1. Run `apk-nic-list`.
2. Add `--lldp 35` to hear a switch first. This needs `CAP_NET_RAW`.

## Troubleshooting

| Problem | Cause | Action |
|---|---|---|
| `partner` shows `-` | The switch does not announce LLDP or CDP | Enable it on the switch |
| `dns` shows `127.0.0.53` | The host uses systemd-resolved | Read the upstream servers on the host |
| A panel goes away | The interface is gone for 30 seconds | Plug the adapter again |
| A virtual interface is missing | `ignore_kinds` removes it | Change `ignore_kinds` |
| No LLDP data | No `CAP_NET_RAW`, or `lldp = off` | Check the compose file and the config |

## Limits

- The plugin sends no LLDP. The switch does not learn this computer from it.
- The plugin does not name the maker of a MAC.
- Wi-Fi interfaces appear with role `wifi`. PLUGIN.WIFI owns the radio data.
- The messages are not retained.

*Part of APK.audio. MIT Licence.*
