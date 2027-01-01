//! What is plugged in: a word when something comes, and the way out for what has disks.
use crate::app::App;
use crate::state::*;
use crate::views::topic;
use smooth_core::i18n::tr;
use smooth_platform::usb::{Cmd, Event, Outcome};

impl App {
    pub fn usb(&mut self, e: Event) {
        match e {
            Event::Drives(v) => {
                self.st.drives = v;
                self.dirty |= topic::VIEW;
            }
            Event::Arrived(v) => {
                if self.quiet() {
                    return;
                }
                let drive = v.iter().find(|a| a.drive);
                let names = v.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ");
                let body = drive.map_or(String::new(), |d| [d.places.as_str(), tr("Click to remove it safely")].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · "));
                self.say(&tr("Connected: {}").replace("{}", &names), &body);
                if let (Some(t), true) = (&mut self.st.toast, drive.is_some()) {
                    t.to = To::Drives;
                }
            }
            Event::Removed(id, name, outcome) => {
                self.st.removing.remove(&id);
                self.dirty |= topic::VIEW;
                // Somebody waits for this answer, so it is given in quiet hours too.
                let (title, body) = match outcome {
                    Outcome::Done => ("You can unplug {} now", ""),
                    Outcome::Busy => ("{} is still in use", "Close what is open on it and try again"),
                    Outcome::Failed => ("Windows could not remove {}", ""),
                };
                self.say(&tr(title).replace("{}", &name), if body.is_empty() { "" } else { tr(body) });
            }
        }
    }
    pub fn remove_drive(&mut self, id: &str) {
        // An automatic check must never touch a device of whoever runs it.
        if self.run.hands_off {
            return;
        }
        if let Some(d) = self.st.drives.iter().find(|d| d.id == id) {
            if self.st.removing.insert(d.id.clone()) {
                let _ = self.to.usb.send(Cmd::Remove(d.clone()));
                self.dirty |= topic::VIEW;
            }
        }
    }
}
