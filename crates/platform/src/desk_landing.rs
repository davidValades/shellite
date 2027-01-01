//! Where the icons that are dragged over the desktop are going to stand. The view knows, as it puts them there afterwards with
//! the same numbers. The interface draws it in glass, like the rectangle of `desk_select`.
use crate::Post;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Mutex;

/// In pixels of the screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Landing {
    /// The corner of each place, and how large they all are.
    pub places: Vec<(i32, i32)>,
    pub size: (i32, i32),
    /// It is no free place but something that takes them, such as a folder or the bin.
    pub onto: bool,
    /// The window of the desktop, which stays below the glass.
    pub desktop: isize,
}

static TELL: Mutex<Option<Post<()>>> = Mutex::new(None);
static NOW: Mutex<Option<Landing>> = Mutex::new(None);
static TOLD: AtomicBool = AtomicBool::new(false);

/// Whoever draws it.
pub fn on_change(tell: Post<()>) {
    *TELL.lock().unwrap_or_else(|e| e.into_inner()) = Some(tell);
}
/// Where it is now. One message stands for any number of changes until this is asked.
pub fn now() -> Option<Landing> {
    TOLD.store(false, SeqCst);
    NOW.lock().unwrap_or_else(|e| e.into_inner()).clone()
}
/// Whether what is dragged would only go to another place on the desktop.
pub(crate) fn moving() -> bool {
    NOW.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|l| !l.onto)
}
pub(crate) fn show(landing: Option<Landing>) {
    {
        let mut now = NOW.lock().unwrap_or_else(|e| e.into_inner());
        if *now == landing {
            return;
        }
        *now = landing;
    }
    if TOLD.swap(true, SeqCst) {
        return;
    }
    let tell = TELL.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some(tell) = tell {
        tell(());
    }
}
