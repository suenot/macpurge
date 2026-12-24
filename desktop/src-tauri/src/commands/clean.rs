//! Cleanup commands with real-time progress events

use macpurge::{ops, CleanResult};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use tauri::{AppHandle, Emitter};

// Per-operation cancellation.
//
// A single shared `AtomicBool` cannot distinguish between concurrent/overlapping
// cleanups: cancelling one would cancel all of them, and starting a new cleanup
// would silently un-cancel a running one. Instead we hand each cleanup a unique
// generation id.
//
// `ACTIVE_GEN` is bumped (and read) every time a cleanup starts; the value after
// the bump is that operation's id. `CANCELLED_GEN` holds the id of the operation
// that has been asked to cancel. A cleanup with id `my_gen` is cancelled iff
// `CANCELLED_GEN == my_gen`. Cancellation therefore targets one specific
// operation, and incrementing `ACTIVE_GEN` for a new cleanup never disturbs the
// cancellation state of a different, already-running one.
//
// Ids start at 1 (the first cleanup gets 1), so 0 is reserved for "no operation".
static ACTIVE_GEN: AtomicU64 = AtomicU64::new(0);
static CANCELLED_GEN: AtomicU64 = AtomicU64::new(0);

/// Event payloads
#[derive(Clone, serde::Serialize)]
pub struct CleanStartedPayload {
    pub total_items: usize,
    pub paths: Vec<String>,
}

#[derive(Clone, serde::Serialize)]
pub struct CleanProgressPayload {
    pub current_index: usize,
    pub total_items: usize,
    pub current_path: String,
    pub status: &'static str, // "deleting", "deleted", "error"
    pub bytes_freed: u64,
    pub error: Option<String>,
}

#[derive(Clone, serde::Serialize)]
pub struct CleanCompletedPayload {
    pub items_removed: usize,
    pub bytes_freed: u64,
    pub errors: Vec<String>,
    pub cancelled: bool,
}

/// Request cancellation of the most recently started cleanup.
///
/// Targets the operation identified by the current `ACTIVE_GEN`, so it only
/// affects that cleanup and leaves any other concurrent cleanup running.
#[tauri::command]
pub fn cancel_cleanup() -> bool {
    CANCELLED_GEN.store(ACTIVE_GEN.load(Ordering::SeqCst), Ordering::SeqCst);
    true
}

/// Clean one path and return the bytes it freed.
#[tauri::command]
pub async fn clean_path(path: String) -> Result<u64, String> {
    let result = tokio::task::spawn_blocking(move || ops::clean_paths(&[PathBuf::from(path)], false))
        .await
        .map_err(|e| e.to_string())?;
    match result.errors.into_iter().next() {
        Some(error) => Err(error),
        None => Ok(result.bytes_freed),
    }
}

/// Clean multiple artifact paths with progress events
#[tauri::command]
pub async fn clean_artifacts(app: AppHandle, paths: Vec<String>) -> Result<CleanResult, String> {
    // Claim a unique generation id for this operation. We do NOT reset any
    // shared flag, so a different cleanup that is already running keeps its own
    // cancellation state. This op is cancelled only when `CANCELLED_GEN` is set
    // to exactly `my_gen`.
    let my_gen = ACTIVE_GEN.fetch_add(1, Ordering::SeqCst) + 1;

    tokio::task::spawn_blocking(move || {
        let _ = app.emit("clean-started", CleanStartedPayload { total_items: paths.len(), paths: paths.clone() });

        let mut total = CleanResult::default();
        let mut cancelled = false;
        for (index, path) in paths.iter().enumerate() {
            // Check for cancellation targeted specifically at this operation.
            if CANCELLED_GEN.load(Ordering::SeqCst) == my_gen {
                cancelled = true;
                break;
            }
            let progress = |status, bytes_freed, error| {
                let _ = app.emit(
                    "clean-progress",
                    CleanProgressPayload {
                        current_index: index,
                        total_items: paths.len(),
                        current_path: path.clone(),
                        status,
                        bytes_freed,
                        error,
                    },
                );
            };

            progress("deleting", 0, None);
            let item = ops::clean_paths(&[PathBuf::from(path)], false);
            match item.errors.first() {
                Some(error) => progress("error", 0, Some(error.clone())),
                None => progress("deleted", item.bytes_freed, None),
            }
            total.merge(item);
        }

        let _ = app.emit(
            "clean-completed",
            CleanCompletedPayload {
                items_removed: total.items_removed,
                bytes_freed: total.bytes_freed,
                errors: total.errors.clone(),
                cancelled,
            },
        );
        total
    })
    .await
    .map_err(|e| e.to_string())
}
