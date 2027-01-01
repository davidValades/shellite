//! What is plugged in: which of it can be taken out, and what deserves a word.
use std::time::{Duration, Instant};

/// A device with disks that can be unplugged once Windows has let go of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drive {
    /// Of the device that leaves, which is not the disk but what the plug belongs to.
    pub id: String,
    pub name: String,
    pub letters: Vec<char>,
}
impl Drive {
    pub fn places(&self) -> String {
        self.letters.iter().map(|l| format!("{l}:")).collect::<Vec<_>>().join(" ")
    }
}

/// A disk Windows knows, and the device that would leave with it.
#[derive(Clone, Debug)]
pub struct Disk {
    pub number: u32,
    pub device: String,
    pub name: String,
}

/// A device that has just been plugged in, whatever it is.
#[derive(Clone, Debug)]
pub struct Plugged {
    pub id: String,
    pub name: String,
    /// It has disks, and is only worth a word once they are there.
    pub storage: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Arrival {
    pub name: String,
    /// Not empty: it can be removed safely.
    pub places: String,
    pub drive: bool,
}

/// Disks inside a computer can also claim that they are removable, so the plug decides.
pub fn has_plug(id: &str) -> bool {
    let bus = id.split('\\').next().unwrap_or_default();
    bus.eq_ignore_ascii_case("USB") || bus.eq_ignore_ascii_case("SD")
}

/// `\\?\USB#VID_0951&PID_1666#E0D5#{a5dcbf10-…}` is the device `USB\VID_0951&PID_1666\E0D5`.
pub fn device_of(link: &str) -> Option<String> {
    let s = link.strip_prefix(r"\\?\").or(link.strip_prefix(r"\??\"))?;
    let (id, _) = s.rsplit_once("#{")?;
    Some(id.replace('#', "\\").to_uppercase())
}

/// Drivers add to the name what everybody can see.
pub fn plain_name(name: &str) -> String {
    let name = name.trim();
    name.strip_suffix("USB Device").unwrap_or(name).trim_end().to_string()
}

/// `volumes`: the letters, and on which disk each one is. What holds `system` never leaves.
pub fn drives(disks: &[Disk], volumes: &[(char, u32)], system: char) -> Vec<Drive> {
    let mut out: Vec<Drive> = vec![];
    for d in disks {
        let letters = volumes.iter().filter(|v| v.1 == d.number).map(|v| v.0);
        match out.iter_mut().find(|x| x.id.eq_ignore_ascii_case(&d.device)) {
            Some(x) => x.letters.extend(letters),
            None => out.push(Drive { id: d.device.clone(), name: plain_name(&d.name), letters: letters.collect() }),
        }
    }
    out.retain(|d| has_plug(&d.id) && !d.letters.contains(&system));
    for d in &mut out {
        d.letters.sort_unstable();
        d.letters.dedup();
    }
    out
}

/// A computer that wakes up finds everything again that was plugged in all the time.
const BACK: Duration = Duration::from_secs(10);

/// Tells what is new from what only comes back.
#[derive(Default)]
pub struct Plugs {
    drives: Option<Vec<Drive>>,
    left: Vec<(String, Instant)>,
}
impl Plugs {
    pub fn left(&mut self, id: String, now: Instant) {
        self.left.retain(|l| l.0 != id && now.duration_since(l.1) < BACK);
        self.left.push((id, now));
    }
    /// The drives there are now, and what has been plugged in since the last time. The first time nothing is new.
    pub fn arrived(&mut self, drives: &[Drive], plugged: Vec<Plugged>, now: Instant) -> Vec<Arrival> {
        self.left.retain(|l| now.duration_since(l.1) < BACK);
        let Some(before) = self.drives.replace(drives.to_vec()) else { return vec![] };
        let back = |id: &str| self.left.iter().any(|l| l.0.eq_ignore_ascii_case(id));
        let new = drives.iter().filter(|d| !back(&d.id) && !before.iter().any(|b| b.id == d.id));
        let mut out: Vec<_> = new.map(|d| Arrival { name: d.name.clone(), places: d.places(), drive: true }).collect();
        let others = plugged.into_iter().filter(|p| !p.storage && !p.name.is_empty() && !back(&p.id) && !drives.iter().any(|d| d.id.eq_ignore_ascii_case(&p.id)));
        for p in others {
            if !out.iter().any(|a| a.name == p.name) {
                out.push(Arrival { name: p.name, places: String::new(), drive: false });
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STICK: &str = r"USB\VID_0951&PID_1666\E0D5";
    fn disk(number: u32, device: &str, name: &str) -> Disk {
        Disk { number, device: device.into(), name: name.into() }
    }
    fn stick() -> Drive {
        Drive { id: STICK.into(), name: "Kingston DataTraveler 3.0".into(), letters: vec!['E'] }
    }

    #[test]
    fn only_what_has_a_plug_and_not_windows_can_leave() {
        let disks = [
            disk(0, r"PCI\VEN_8086\3", "Samsung SSD"),
            disk(1, STICK, "Kingston DataTraveler 3.0 USB Device"),
            disk(2, r"USB\VID_1\READER", "Reader SD"),
            disk(3, r"USB\VID_1\READER", "Reader CF"),
            disk(4, r"USB\VID_2\TOGO", "Windows on a stick"),
        ];
        let v = drives(&disks, &[('C', 4), ('G', 3), ('F', 2), ('E', 1), ('D', 0)], 'C');
        assert_eq!(v.len(), 2);
        assert_eq!(v[0], stick());
        assert_eq!((v[1].places().as_str(), v[1].name.as_str()), ("F: G:", "Reader SD"), "one plug, one device");
        assert!(!has_plug(r"USBSTOR\DISK&VEN_KINGSTON\E0D5"), "the disk itself has none");
    }

    #[test]
    fn a_link_names_its_device() {
        assert_eq!(device_of(r"\\?\USB#Vid_0951&Pid_1666#e0d5#{a5dcbf10-6530-11d2-901f-00c04fb951ed}").as_deref(), Some(STICK));
        assert!(device_of("something").is_none());
    }

    #[test]
    fn only_news_is_told() {
        let t = Instant::now();
        let mut p = Plugs::default();
        let mouse = |storage| Plugged { id: r"USB\VID_3\M".into(), name: "Mouse".into(), storage };
        assert!(p.arrived(&[stick()], vec![mouse(false)], t).is_empty(), "it was there at the start");
        assert!(p.arrived(&[], vec![], t).is_empty());
        // Its disk comes later than the device: until then there is nothing to say.
        assert!(p.arrived(&[], vec![Plugged { id: STICK.into(), name: "DataTraveler".into(), storage: true }], t).is_empty());
        let v = p.arrived(&[stick()], vec![mouse(false), mouse(false)], t);
        assert_eq!(v.iter().map(|a| (a.name.as_str(), a.places.as_str(), a.drive)).collect::<Vec<_>>(), [("Kingston DataTraveler 3.0", "E:", true), ("Mouse", "", false)]);
        assert!(p.arrived(&[stick()], vec![], t).is_empty(), "once is enough");
    }

    #[test]
    fn waking_up_is_not_plugging_in() {
        let t = Instant::now();
        let mut p = Plugs::default();
        p.arrived(&[stick()], vec![], t);
        p.left(STICK.into(), t);
        p.arrived(&[], vec![], t);
        assert!(p.arrived(&[stick()], vec![], t + Duration::from_secs(3)).is_empty());
        p.left(STICK.into(), t + Duration::from_secs(4));
        p.arrived(&[], vec![], t + Duration::from_secs(4));
        assert_eq!(p.arrived(&[stick()], vec![], t + Duration::from_secs(60)).len(), 1);
    }
}
