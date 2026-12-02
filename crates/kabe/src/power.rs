//! The power source of the machine, from the power supply folder of Linux.

use std::fs;
use std::path::Path;

/// The folder with one entry for each power supply.
pub const SUPPLIES: &str = "/sys/class/power_supply";

/// Says if no charger in `supplies` is online and a battery of the machine discharges.
#[must_use]
pub fn on_battery(supplies: &Path) -> bool {
    let Ok(entries) = fs::read_dir(supplies) else {
        return false;
    };
    let read = |supply: &Path, name| {
        let value = fs::read_to_string(supply.join(name)).unwrap_or_default();
        value.trim().to_string()
    };
    let mut batteries = Vec::new();
    for supply in entries.flatten().map(|entry| entry.path()) {
        // The battery of a mouse or a keyboard says nothing about the machine.
        if read(&supply, "scope") == "Device" {
            continue;
        }
        if read(&supply, "type") == "Battery" {
            batteries.push(supply);
        } else if read(&supply, "online")
            .parse()
            .is_ok_and(|online: u32| online > 0)
        {
            return false;
        }
    }
    // The state of a battery can take 0.1 s to read, so it is read only with no charger.
    batteries
        .iter()
        .any(|battery| read(battery, "present") != "0" && read(battery, "status") == "Discharging")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Asks `on_battery` about a folder with these supplies: each one is a name and its files.
    fn check(case: &str, supplies: &[(&str, &[(&str, &str)])]) -> bool {
        let dir = std::env::temp_dir().join(format!("kabe-power-{}-{case}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        for (supply, files) in supplies {
            fs::create_dir_all(dir.join(supply)).unwrap();
            for (name, value) in *files {
                fs::write(dir.join(supply).join(name), format!("{value}\n")).unwrap();
            }
        }
        let result = on_battery(&dir);
        let _ = fs::remove_dir_all(&dir);
        result
    }

    const MAINS_ON: (&str, &[(&str, &str)]) = ("ADP1", &[("type", "Mains"), ("online", "1")]);
    const MAINS_OFF: (&str, &[(&str, &str)]) = ("ADP1", &[("type", "Mains"), ("online", "0")]);
    const DISCHARGING: (&str, &[(&str, &str)]) = (
        "BAT1",
        &[
            ("type", "Battery"),
            ("present", "1"),
            ("status", "Discharging"),
        ],
    );
    const CHARGING: (&str, &[(&str, &str)]) = (
        "BAT1",
        &[
            ("type", "Battery"),
            ("present", "1"),
            ("status", "Charging"),
        ],
    );

    #[test]
    fn a_machine_with_no_power_supply_folder_or_no_battery_is_not_on_battery() {
        assert!(!on_battery(Path::new("/kabe/no/such/folder")));
        assert!(!check("empty", &[]));
        assert!(!check("mains-only", &[MAINS_OFF]));
    }

    #[test]
    fn a_laptop_is_on_battery_only_while_no_charger_is_online() {
        let usb_off = (
            "ucsi-1",
            &[("type", "USB"), ("online", "0"), ("scope", "System")][..],
        );
        assert!(!check("plugged", &[MAINS_ON, CHARGING, usb_off]));
        assert!(check("unplugged", &[MAINS_OFF, DISCHARGING, usb_off]));
        assert!(!check("forced-discharge", &[MAINS_ON, DISCHARGING]));
    }

    #[test]
    fn a_usb_charger_counts_as_a_charger() {
        let usb = |online| ("ucsi-1", [("type", "USB"), ("online", online)]);
        let (name, files) = usb("1");
        assert!(!check("usb-on", &[(name, &files), DISCHARGING]));
        let (name, files) = usb("2");
        assert!(!check("usb-fast", &[(name, &files), DISCHARGING]));
        let (name, files) = usb("0");
        assert!(check("usb-off", &[(name, &files), DISCHARGING]));
    }

    #[test]
    fn a_battery_that_does_not_discharge_is_not_battery_power() {
        let idle = (
            "BAT1",
            &[
                ("type", "Battery"),
                ("present", "1"),
                ("status", "Not charging"),
            ][..],
        );
        assert!(!check("charge-limit", &[MAINS_OFF, idle]));
        let absent = (
            "BAT1",
            &[
                ("type", "Battery"),
                ("present", "0"),
                ("status", "Discharging"),
            ][..],
        );
        assert!(!check("absent", &[MAINS_OFF, absent]));
    }

    #[test]
    fn supplies_of_a_device_are_ignored() {
        let mouse = (
            "hidpp_battery_0",
            &[
                ("type", "Battery"),
                ("scope", "Device"),
                ("status", "Discharging"),
            ][..],
        );
        assert!(!check("mouse", &[mouse]));
        let port = (
            "ucsi-2",
            &[("type", "USB"), ("scope", "Device"), ("online", "1")][..],
        );
        assert!(check("device-port", &[port, DISCHARGING]));
    }
}
