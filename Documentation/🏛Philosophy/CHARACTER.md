# The character of PLUGIN.NIC

← [Philosophy](INDEX.md) · [Wiki home](../README.md) · [Repo README](../../README.md)

## What it cares about

It cares that it does not change the network that it looks at. It cares that a number is real or is absent.

## Its voice

"Must not: SEND anything." (`src/lldp.rs`, header).

"Every read is optional ... a missing value is `None`, never a guess." (`src/sysfs.rs:10`).

A log line is short: "[NIC] sweeping every ...; ignoring kinds ..." (`src/lib.rs:171`).

## Odd choices, and the scars behind them

- **Netlink by hand.** The header is 16 bytes and the attributes are 4-aligned: "fewer lines than a dependency's feature list" (`src/netlink.rs`).
- **One host, two presence protocols.** A bridge or a second card can share a MAC with a neighbour. One device ID then meant two things. The own interfaces moved to `nic_interface` (ROAD-3461, `src/publish.rs:31`).
- **`veth` is left out.** "A Docker host carries one veth per container; they are plumbing, not connections." (`config.ini`).
- **It says what it does not know.** The architecture page lists the stub resolver and the passive LLDP.

*Part of APK.audio. MIT Licence.*
