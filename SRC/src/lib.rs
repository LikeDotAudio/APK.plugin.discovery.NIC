// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! apkaudio-nic — this machine's network interfaces on the bus: what is there,
//! what is plugged into it, which MAC, which IP.
//!
//! * [`netlink`] — rtnetlink by hand: links, addresses, routes, neighbours.
//! * [`sysfs`] — the hardware under an interface, speed/duplex, counters.
//! * [`lldp`] — the switch at the far end of each wired port, heard passively.
//! * [`survey`] — the join, keyed by MAC (never IP).
//! * [`publish`] — pure: survey → unkept leaves and presence sightings.
//! * this file — the agent: settings, the sweep clock, `outgoing/command`.
//!
//! READ-ONLY. The one thing it can be asked is `refresh` (sweep now). It sets
//! no address, brings no link up or down, and sends no frame.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use apk_plugin_runner::session::Session;
use apk_plugin_runner::unkept::{report, restate, say};
use apkaudio_contracts::agent_state::AgentReport;
use apkaudio_contracts::presence;

pub mod lldp;
pub mod netlink;
pub mod publish;
pub mod self_test;
pub mod survey;
pub mod sysfs;

/// The compiled-in config.ini — a self test and the agent read the same text.
pub const CONFIG_INI: &str = include_str!("../config.ini");

/// The one verb `outgoing/command` takes.
pub const COMMAND_REFRESH: &str = "refresh";

/// Every tunable this agent reads, from `[nic]` in config.ini.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub interval: Duration,
    pub ignore_kinds: Vec<String>,
    pub sysfs_root: PathBuf,
    pub resolv_conf: PathBuf,
    pub lldp: bool,
    pub lldp_hold: Duration,
}

impl Settings {
    /// Parse `[nic]`. A missing or malformed key is named, never guessed.
    pub fn from_ini(text: &str) -> Result<Settings, String> {
        let config = apk_plugin_runner::ini_to_json(text);
        let section = config.get(self_test::MODULE).ok_or_else(|| format!("config.ini has no [{}] section", self_test::MODULE))?;
        let get = |k: &str| section.get(k).and_then(|v| v.as_str()).map(str::trim).ok_or_else(|| format!("config.ini declares no {k}"));
        let secs = |k: &str| -> Result<u64, String> {
            let raw = get(k)?;
            let n: u64 = raw.parse().map_err(|_| format!("{k} = {raw} is not whole seconds"))?;
            if n == 0 { Err(format!("{k} = 0 would spin")) } else { Ok(n) }
        };
        let lldp = match get("lldp")? {
            "on" => true,
            "off" => false,
            other => return Err(format!("lldp = {other} is neither on nor off")),
        };
        Ok(Settings {
            interval: Duration::from_secs(secs("interval_s")?),
            ignore_kinds: get("ignore_kinds")?.split(',').map(|k| k.trim().to_string()).filter(|k| !k.is_empty()).collect(),
            sysfs_root: PathBuf::from(get("sysfs_root")?),
            resolv_conf: PathBuf::from(get("resolv_conf")?),
            lldp,
            lldp_hold: Duration::from_secs(secs("lldp_hold_s")?),
        })
    }
}

/// Start the LLDP listener when asked for; `Err` is the sentence to say.
fn listener(settings: &Settings) -> Result<Option<lldp::Listener>, String> {
    if settings.lldp { lldp::Listener::start().map(Some) } else { Ok(None) }
}

fn take(settings: &Settings, ears: Option<&lldp::Listener>, watched: &mut HashSet<i32>) -> survey::Survey {
    let hold = settings.lldp_hold;
    let s = survey::take(&settings.sysfs_root, &settings.resolv_conf, &settings.ignore_kinds, &|index| ears.and_then(|l| l.partner(index, hold)));
    if let Some(l) = ears {
        for f in s.interfaces.iter().filter(|f| f.wired()) {
            if watched.insert(f.link.index) {
                l.watch(f.link.index);
            }
        }
    }
    s
}

/// One survey with no broker — `apk-nic-list`. `listen` > 0 hears LLDP/CDP
/// for that long first.
pub fn survey_once(settings: &Settings, listen: Duration) -> survey::Survey {
    let ears = if listen.is_zero() { None } else { listener(settings).unwrap_or_else(|e| { apk_plugin_runner::elog!(warn, "⚠️  {e}"); None }) };
    let mut watched = HashSet::new();
    if ears.is_some() {
        take(settings, ears.as_ref(), &mut watched);
        std::thread::sleep(listen);
    }
    take(settings, ears.as_ref(), &mut watched)
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// What the agent says in `detail`: counts, and every table it could not read.
pub fn detail(s: &survey::Survey, lldp: &Result<bool, String>) -> String {
    let partners = s.interfaces.iter().filter(|f| f.partner.is_some()).count();
    let mut d = format!("{} interfaces, {} neighbours, {} link partners", s.interfaces.len(), s.neighbours.len(), partners);
    match lldp {
        Ok(true) => d.push_str("; LLDP/CDP listening"),
        Ok(false) => d.push_str("; LLDP/CDP off (config)"),
        Err(why) => d.push_str(&format!("; {why}")),
    }
    for e in &s.errors {
        d.push_str(&format!("; {e}"));
    }
    d
}

/// The agent: blocking, run on its own thread by the runner.
pub fn run_nic_agent(mqtt_host: &str, mqtt_port: u16) {
    let settings = match Settings::from_ini(CONFIG_INI) {
        Ok(s) => s,
        Err(why) => {
            apk_plugin_runner::elog!(error, "🛑 [NIC] {why}");
            apk_plugin_runner::loopback::fatal(why);
            return;
        }
    };
    let command = apkaudio_contracts::baremetal_io::module_outgoing(self_test::MODULE, "command").expect("`command` is a contract outgoing leaf").0;
    let (poke, pokes) = mpsc::sync_channel::<()>(1);
    let client = {
        let topic = command.clone();
        let poke = poke.clone();
        let subscriber: std::sync::Arc<std::sync::Mutex<Option<rumqttc::Client>>> = Default::default();
        let sub = subscriber.clone();
        let client = Session::new(self_test::MODULE, "agent").to(mqtt_host, mqtt_port).capacity(256).spawn_drained_with(move |event| match event {
            rumqttc::Event::Incoming(rumqttc::Packet::ConnAck(_)) => {
                if let Some(c) = sub.lock().ok().and_then(|c| c.clone()) {
                    let _ = c.try_subscribe(topic.clone(), rumqttc::QoS::AtLeastOnce);
                }
                let _ = poke.try_send(());
            }
            // A retained command is a stale one: only a live `refresh` counts.
            rumqttc::Event::Incoming(rumqttc::Packet::Publish(p)) if p.topic == topic && !p.retain && p.payload.as_ref().trim_ascii() == COMMAND_REFRESH.as_bytes() => {
                let _ = poke.try_send(());
            }
            _ => {}
        });
        if let Ok(mut s) = subscriber.lock() {
            *s = Some(client.clone());
        }
        let _ = client.try_subscribe(command, rumqttc::QoS::AtLeastOnce);
        client
    };

    let (ears, lldp_state) = match listener(&settings) {
        Ok(Some(l)) => (Some(l), Ok(true)),
        Ok(None) => (None, Ok(false)),
        Err(why) => {
            apk_plugin_runner::elog!(warn, "⚠️  [NIC] {why}");
            (None, Err(why))
        }
    };
    println!("🔌 [NIC] sweeping every {:?}; ignoring kinds {:?}; broker {mqtt_host}:{mqtt_port}", settings.interval, settings.ignore_kinds);

    let mut watched = HashSet::new();
    let mut since = presence::Presence::new();
    let mut neighbours_known: HashSet<String> = HashSet::new();
    let mut partners_known: HashSet<String> = HashSet::new();
    let mut interfaces_known: HashSet<String> = HashSet::new();
    let mut last_detail = String::new();
    let mut state: Vec<(String, Vec<u8>)> = Vec::new();
    loop {
        apk_plugin_runner::tick();
        let s = take(&settings, ears.as_ref(), &mut watched);
        // TRAFFIC, counted for the loopback telemetry (ROAD-3472): this agent
        // watches the host, so a survey that read an interface is a packet.
        if !s.interfaces.is_empty() {
            apk_plugin_runner::loopback::packet_received();
        }
        let now = now_secs();
        let mut this: HashMap<String, String> = HashMap::new();

        // Every interface is sighted every sweep (ROAD-3437 step 3): the
        // engine builds its Network tab from Discovery/nic_interface/+/record. No
        // detail prefix — the runner's retained `name`/`model` would sit on
        // the panel's own leaves of those names.
        let mut interfaces_now = HashSet::new();
        for f in &s.interfaces {
            this.extend(publish::interface_fields(f, &s.dns, since.since(&format!("if:{}", f.key), now)));
            let sighting = publish::interface_sighting(f, &s.dns);
            apk_plugin_runner::presence::seen(&sighting, None);
            interfaces_now.insert(sighting.device_id());
        }
        let mut neighbours_now = HashSet::new();
        for n in &s.neighbours {
            let key = publish::neighbour_key(n);
            apk_plugin_runner::presence::seen(&publish::neighbour_sighting(n), Some(&publish::prefix("Neighbor", &key)));
            this.extend(publish::neighbour_fields(n));
            neighbours_now.insert(key);
        }
        let mut partners_now = HashSet::new();
        for f in &s.interfaces {
            if let Some(p) = &f.partner {
                apk_plugin_runner::presence::seen(&publish::partner_sighting(p, f), Some(&publish::prefix("Partner", &p.key())));
                this.extend(publish::partner_fields(p, f));
                partners_now.insert(p.key());
            }
        }
        // Unreachable is dead: out of the kernel's table (or past its TTL)
        // is gone, said once, and no longer restated.
        for gone in neighbours_known.difference(&neighbours_now) {
            apk_plugin_runner::presence::gone(&publish::neighbour_gone_id(gone));
        }
        for gone in partners_known.difference(&partners_now) {
            apk_plugin_runner::presence::gone(&publish::partner_gone_id(gone));
        }
        for gone in interfaces_known.difference(&interfaces_now) {
            apk_plugin_runner::presence::gone(gone);
        }
        neighbours_known = neighbours_now;
        interfaces_known = interfaces_now;
        partners_known = partners_now;

        for (topic, value) in this {
            say(&client, topic, value.into_bytes());
        }

        let d = detail(&s, &lldp_state);
        if d != last_detail {
            println!("   📡 [NIC] {d}");
            let account = if s.errors.is_empty() { AgentReport::listening(self_test::MODULE, &d) } else { AgentReport::partial(self_test::MODULE, &d) };
            state = report(&client, "NIC", account);
            last_detail = d;
        } else {
            restate(&client, &state);
        }

        // Sleep a sweep, or less when someone asks for `refresh`.
        let _ = pokes.recv_timeout(settings.interval);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The manifest the binary compiles in parses, declares the loopback port
    /// and lists every key of config.ini's [nic] as read (ROAD-3472).
    #[test]
    fn the_compiled_in_manifest_parses_and_reads_every_config_key() {
        let manifest = apkaudio_contracts::embedded_manifest!().expect("agent.toml parses");
        assert_eq!(manifest.name, "nic");
        assert_eq!(manifest.telemetry_port, 8205);
        let config = apk_plugin_runner::ini_to_json(include_str!("../config.ini"));
        let keys: Vec<&str> = config["nic"].as_object().unwrap().keys().map(String::as_str).collect();
        assert_eq!(manifest.unread_config_keys(keys), Some(0), "a [nic] key nothing reads");
    }

    #[test]
    fn the_compiled_in_config_parses() {
        let s = Settings::from_ini(CONFIG_INI).unwrap();
        assert_eq!(s.interval, Duration::from_secs(10));
        assert_eq!(s.ignore_kinds, vec!["veth"]);
        assert!(s.lldp);
    }

    #[test]
    fn a_missing_or_wrong_tunable_is_named_not_guessed() {
        let base = CONFIG_INI.to_string();
        assert!(Settings::from_ini(&base.replace("interval_s = 10", "interval_s = soon")).unwrap_err().contains("interval_s"));
        assert!(Settings::from_ini(&base.replace("interval_s = 10", "interval_s = 0")).is_err());
        assert!(Settings::from_ini(&base.replace("lldp = on", "lldp = maybe")).unwrap_err().contains("lldp"));
        assert!(Settings::from_ini("[nic]\n").is_err());
    }

    /// The unkept policy: nothing this crate publishes is retained or queued.
    #[test]
    fn nothing_this_agent_publishes_is_kept() {
        let call = format!(".{}(", "publish");
        for (name, source) in [("lib.rs", include_str!("lib.rs")), ("publish.rs", include_str!("publish.rs")), ("survey.rs", include_str!("survey.rs"))] {
            assert_eq!(source.matches(&call).count(), 0, "{name}: publish only through unkept");
        }
    }
}
