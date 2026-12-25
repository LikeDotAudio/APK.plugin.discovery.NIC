# Development ideas in PLUGIN.NIC

← [Notes and Ideas](INDEX.md) · [Wiki home](../README.md) · [Repo README](../../README.md)

These are directions that the code and its history show. This page holds no to-do list. Roadmap items live only in the monorepo `roadmap.htm`.

## The wiring as data

The plugin puts the far end of each cable on the bus, with switch name, port and VLAN. The panel line reads like `core-sw-1 gi1/0/7 (vlan 20)` (`partner_line`).

## Listen, do not probe

LLDP, CDP and the kernel neighbour table give the answer with no packet sent.

## A tool and an agent from one survey

`apk-nic-list` and the agent use the same pure join, so a command line and the bus say the same thing.

*Part of APK.audio. MIT Licence.*
