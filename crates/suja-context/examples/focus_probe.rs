//! Prints the focused window each time it changes, as `focus <app_id> | <title>`.
//! The nested compositor test runs it to check the focus watcher.

use std::thread::sleep;
use std::time::Duration;

use suja_context::{ContextError, FocusWatcher};

const POLL: Duration = Duration::from_millis(100);

fn main() -> Result<(), ContextError> {
    let watcher = FocusWatcher::start()?;
    let mut last = None;
    loop {
        let focused = watcher.current();
        if focused != last {
            match &focused {
                Some(window) => println!("focus {} | {}", window.app_id, window.title),
                None => println!("focus none"),
            }
            last = focused;
        }
        sleep(POLL);
    }
}
