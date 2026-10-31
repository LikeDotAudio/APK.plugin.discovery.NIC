# Principles PLUGIN.NIC keeps

Each rule is pointed at the code that keeps it; where the code bends one, it says so. Ecosystem
rules live in the root: [Doctrine](../../../../../../Documentation/%F0%9F%8F%9BPhilosophy/Doctrine/readme.Doctrine.md),
[Dockers](../../../../../../Documentation/%F0%9F%8F%9BPhilosophy/Dockers/readme.Dockers.md).

← [Philosophy](INDEX.md) · [Repo README](../../README.md)

| Principle | Kept by |
|---|---|
| **Builds from its own repository.** No `../` path, no inherited field; the SDK by tag. | [`SRC/Cargo.toml`](../../SRC/Cargo.toml); CI `.github/workflows/ci.yml`. |
| **Tunables live in `config.ini`**, and only keys a named function reads. | [`SRC/config.ini`](../../SRC/config.ini); `Settings::from_ini` in [`lib.rs`](../../SRC/src/lib.rs); test `a_missing_or_wrong_tunable_is_named_not_guessed`. |
| **A self test is a floor.** The crate proves its own mailbox and config section without a broker. | [`self_test.rs`](../../SRC/src/self_test.rs). |
| **Least privilege.** One capability, `NET_RAW`, for the passive LLDP/CDP listen; everything else needs none, and its absence degrades to a sentence in `detail`, not a failure. | [`Docker/docker-compose.yml`](../../Docker/docker-compose.yml); `lldp::Listener::start`. |
| **Read-only.** It sets no address, moves no link, sends no frame; `refresh` is the only verb. | `run_nic_agent`, `COMMAND_REFRESH` in [`lib.rs`](../../SRC/src/lib.rs). |
| **Identity is the MAC, never the IP.** Hardware is keyed by its burned-in MAC, neighbours by MAC, switches by chassis id. | `survey::assemble`; test `a_nic_is_keyed_by_mac_its_vlan_by_name_and_veths_are_left_out`. |
| **Unreachable is dead.** A neighbour out of the kernel table or a partner past its TTL is said gone and no longer restated. | `run_nic_agent`; `lldp::Listener::partner`. |
| **Nothing kept.** Every leaf QoS 0, unretained, restated each sweep. | test `nothing_this_agent_publishes_is_kept`. |
| **A plugin says what it is.** `audio.apk.purpose` labels, read by DockTor. | `labels:` in the compose file. |
