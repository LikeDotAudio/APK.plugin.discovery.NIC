// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! `apk-nic` — this machine's network interfaces as its own container
//! (`Plugin-NIC`). The runner connects with a last will, publishes config.ini
//! and `incoming/api` retained, answers `outgoing/selftest_run`, keeps the
//! health file, stops on SIGTERM, and presents one panel per interface
//! (`panels = [nic]`, `device_path` Interface/+).
//!
//! `manifest = "agent.toml"` (ROAD-3472): the manifest is compiled in, and the
//! runner serves `GET /status` / `GET /telemetry` on 127.0.0.1:8205 — `running`
//! until the first survey or LLDP/CDP frame, `serving` after.

apk_plugin_runner::main!(token = "nic", lib = apkaudio_nic, run = [run_nic_agent], panels = [nic], manifest = "agent.toml");
