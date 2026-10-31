// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! `apk-nic` — this machine's network interfaces as its own container
//! (`Plugin-NIC`). The runner connects with a last will, publishes config.ini
//! and `incoming/api` retained, answers `outgoing/selftest_run`, keeps the
//! health file, stops on SIGTERM, and presents one panel per interface
//! (`panels = [nic]`, `device_path` Interface/+).

apk_plugin_runner::main!(token = "nic", lib = apkaudio_nic, run = [run_nic_agent], panels = [nic]);
