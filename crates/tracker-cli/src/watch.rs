//! Watch mode: regenerate the dashboard whenever the archive changes.
//!
//! A debounced filesystem watcher wakes the main loop, which reconciles the
//! [`FileStore`] against disk (re-parsing only new/changed files) and
//! regenerates the HTML. The debounce collapses bursts of writes — e.g.
//! Pianoteq saving a session — into a single regen.

use std::sync::mpsc;
use std::time::Duration;

use anyhow::Result;
use log::{info, warn};
use notify::RecursiveMode;
use notify_debouncer_full::{new_debouncer, DebounceEventResult};

use crate::serve::LiveReload;
use crate::store::FileStore;
use crate::{build_and_write, Args};

/// How long to wait after the last filesystem event before regenerating.
const DEBOUNCE: Duration = Duration::from_secs(2);

/// Watch `args.input` for new/changed MIDI files and regenerate the dashboard
/// after a debounce period. Blocks forever; returns only on error.
pub fn watch(
    args: &Args,
    store: &mut FileStore,
    wasm: &Option<(String, String)>,
    live: Option<&LiveReload>,
) -> Result<()> {
    let (tx, rx) = mpsc::channel::<()>();
    let mut debouncer = new_debouncer(DEBOUNCE, None, move |result: DebounceEventResult| {
        if let Err(errors) = result {
            for error in errors {
                warn!("watch error: {}", error);
            }
        }
        // Waking on every event is fine: `reconcile` is cheap when the
        // dataset is unchanged. Ignore send failures (receiver dropped).
        let _ = tx.send(());
    })?;
    debouncer.watch(&args.input, RecursiveMode::Recursive)?;

    info!(
        "Watching {} for new MIDI files — every change regenerates {} (Ctrl-C to stop)",
        args.input.display(),
        args.output.display()
    );

    loop {
        match rx.recv() {
            Ok(()) => {
                // Drain extra wakeups so one burst of files = one regen.
                while rx.try_recv().is_ok() {}
                match store.reconcile(&args.input, args.jobs) {
                    Ok(true) => match build_and_write(args, store, wasm, live) {
                        Ok(()) => {
                            info!("Regenerated {} after archive change", args.output.display())
                        }
                        Err(e) => warn!("Failed to regenerate dashboard: {:#}", e),
                    },
                    Ok(false) => {}
                    Err(e) => warn!("Failed to reconcile archive: {:#}", e),
                }
            }
            Err(e) => return Err(e.into()),
        }
    }
}
