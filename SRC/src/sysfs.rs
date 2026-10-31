// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! What `/sys/class/net/<if>` says that netlink does not: the hardware under
//! an interface (bus, driver, slot, USB ids), link speed and duplex, the
//! counters, and whether it is a radio.
//!
//! Owns: reading files under one root (`sysfs_root` in config.ini, so a test
//! points it at a fixture tree). Every read is optional — a down link's
//! `speed` file answers EINVAL, a virtual one has no `device/` — and a missing
//! value is `None`, never a guess.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Hardware {
    /// pci, usb, platform, virtio, sdio… — the `subsystem` of `device/`.
    pub bus: String,
    pub driver: String,
    /// The device's own name on its bus: `0000:03:00.0`, `2-1.4:1.0`.
    pub slot: String,
    /// `vvvv:pppp` — PCI vendor:device, or USB idVendor:idProduct.
    pub ids: String,
    pub product: String,
    pub manufacturer: String,
    pub speed_mbps: Option<u32>,
    pub duplex: String,
    pub wireless: bool,
    pub stats: Vec<(&'static str, u64)>,
    pub ifalias: String,
}

/// The counters published, by their sysfs names.
pub const STATS: [&str; 8] = ["rx_bytes", "tx_bytes", "rx_packets", "tx_packets", "rx_errors", "tx_errors", "rx_dropped", "tx_dropped"];

fn read(path: &Path) -> Option<String> {
    let s = std::fs::read_to_string(path).ok()?;
    let s = s.trim();
    if s.is_empty() { None } else { Some(s.to_string()) }
}

fn link_name(path: &Path) -> Option<String> {
    std::fs::read_link(path).ok()?.file_name().map(|n| n.to_string_lossy().into_owned())
}

/// Every interface name under `<root>/class/net`, sorted.
pub fn names(root: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(root.join("class/net"))
        .map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    out.sort();
    out
}

pub fn hardware(root: &Path, name: &str) -> Hardware {
    let base: PathBuf = root.join("class/net").join(name);
    let dev = base.join("device");
    let mut h = Hardware {
        bus: link_name(&dev.join("subsystem")).unwrap_or_default(),
        driver: link_name(&dev.join("driver")).unwrap_or_default(),
        slot: std::fs::canonicalize(&dev).ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_default(),
        speed_mbps: read(&base.join("speed")).and_then(|s| s.parse::<i64>().ok()).filter(|s| *s > 0).map(|s| s as u32),
        duplex: read(&base.join("duplex")).unwrap_or_default(),
        wireless: base.join("wireless").exists() || base.join("phy80211").exists(),
        ifalias: read(&base.join("ifalias")).unwrap_or_default(),
        ..Hardware::default()
    };
    if h.bus == "pci" {
        let id = |f: &str| read(&dev.join(f)).map(|v| v.trim_start_matches("0x").to_string());
        if let (Some(v), Some(d)) = (id("vendor"), id("device")) {
            h.ids = format!("{v}:{d}");
        }
    } else if h.bus == "usb" {
        // `device/` is the USB interface; the ids live on its parent device.
        let usb = dev.join("..");
        if let (Some(v), Some(p)) = (read(&usb.join("idVendor")), read(&usb.join("idProduct"))) {
            h.ids = format!("{v}:{p}");
        }
        h.product = read(&usb.join("product")).unwrap_or_default();
        h.manufacturer = read(&usb.join("manufacturer")).unwrap_or_default();
    }
    h.stats = STATS.iter().filter_map(|k| read(&base.join("statistics").join(k)).and_then(|v| v.parse().ok()).map(|v| (*k, v))).collect();
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> PathBuf {
        let root = std::env::temp_dir().join(format!("apk-nic-sysfs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let pci = root.join("devices/pci0000:00/0000:03:00.0");
        let net = root.join("class/net/enp3s0");
        std::fs::create_dir_all(&pci).unwrap();
        std::fs::create_dir_all(net.join("statistics")).unwrap();
        std::fs::create_dir_all(root.join("bus/pci/drivers/igb")).unwrap();
        std::fs::create_dir_all(root.join("bus/pci")).unwrap();
        std::os::unix::fs::symlink(&pci, net.join("device")).unwrap();
        std::os::unix::fs::symlink(root.join("bus/pci"), pci.join("subsystem")).unwrap();
        std::os::unix::fs::symlink(root.join("bus/pci/drivers/igb"), pci.join("driver")).unwrap();
        std::fs::write(pci.join("vendor"), "0x8086\n").unwrap();
        std::fs::write(pci.join("device"), "0x1533\n").unwrap();
        std::fs::write(net.join("speed"), "1000\n").unwrap();
        std::fs::write(net.join("duplex"), "full\n").unwrap();
        std::fs::write(net.join("statistics/rx_bytes"), "12345\n").unwrap();
        std::fs::create_dir_all(root.join("class/net/lo")).unwrap();
        std::fs::write(root.join("class/net/lo/speed"), "-1\n").unwrap();
        root
    }

    #[test]
    fn a_pci_nic_reads_its_bus_driver_ids_and_link() {
        let root = fixture();
        assert_eq!(names(&root), vec!["enp3s0", "lo"]);
        let h = hardware(&root, "enp3s0");
        assert_eq!((h.bus.as_str(), h.driver.as_str(), h.slot.as_str()), ("pci", "igb", "0000:03:00.0"));
        assert_eq!((h.ids.as_str(), h.speed_mbps, h.duplex.as_str()), ("8086:1533", Some(1000), "full"));
        assert_eq!(h.stats, vec![("rx_bytes", 12345)]);
        assert!(!h.wireless);
        let lo = hardware(&root, "lo");
        assert_eq!((lo.bus.as_str(), lo.speed_mbps), ("", None), "a virtual link has no hardware and no speed");
        let _ = std::fs::remove_dir_all(&root);
    }
}
