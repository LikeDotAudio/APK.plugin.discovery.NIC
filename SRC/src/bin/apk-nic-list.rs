// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! `apk-nic-list [--lldp SECONDS]` — one survey, printed as JSON, no broker.
//! With `--lldp N` it first listens N seconds for LLDP/CDP (needs CAP_NET_RAW;
//! a switch speaks every 30 s, so 35 hears one).

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let listen = match args.as_slice() {
        [] => 0,
        [flag, n] if flag == "--lldp" => n.parse().unwrap_or_else(|_| {
            eprintln!("--lldp takes whole seconds");
            std::process::exit(2)
        }),
        _ => {
            eprintln!("usage: apk-nic-list [--lldp SECONDS]");
            std::process::exit(2)
        }
    };
    let settings = match apkaudio_nic::Settings::from_ini(apkaudio_nic::CONFIG_INI) {
        Ok(s) => s,
        Err(why) => {
            eprintln!("🛑 {why}");
            std::process::exit(2)
        }
    };
    let survey = apkaudio_nic::survey_once(&settings, std::time::Duration::from_secs(listen));
    println!("{}", serde_json::to_string_pretty(&apkaudio_nic::publish::document(&survey)).unwrap_or_default());
}
