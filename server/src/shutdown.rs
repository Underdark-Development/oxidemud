use std::collections::BTreeMap;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use tokio::sync::watch;

/// Per-minute marks broadcast inside the final five minutes, in seconds remaining.
const FINAL_MINUTES_SECS: [u64; 5] = [300, 240, 180, 120, 60];
/// Sub-minute marks broadcast during the final stretch, in seconds remaining.
const FINAL_SECONDS_MARKS: [u64; 7] = [30, 10, 5, 4, 3, 2, 1];
/// Hourly announcements stop once this much time remains; the per-minute
/// countdown takes over below this threshold.
const FINAL_TAIL_THRESHOLD_SECS: u64 = 300;

static SHUTDOWN_TX: OnceLock<watch::Sender<bool>> = OnceLock::new();
static SCHEDULED_SHUTDOWN_ACTIVE: AtomicBool = AtomicBool::new(false);
static SCHEDULED_STATE: OnceLock<Mutex<ScheduledState>> = OnceLock::new();
/// Bumped on every schedule, cancel, and natural completion so in-flight
/// countdown tasks can detect that they have been superseded.
static SCHEDULE_EPOCH: AtomicU64 = AtomicU64::new(0);
/// 0 = Shutdown, 1 = Restart, 2 = WorldWipe
static SHUTDOWN_KIND: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

#[derive(Default)]
struct ScheduledState {
    handle: Option<tokio::task::JoinHandle<()>>,
    kind: Option<CountdownKind>,
    deadline: Option<tokio::time::Instant>,
    reason: Option<String>,
}

/// Snapshot of a pending scheduled shutdown or restart countdown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduledShutdownInfo {
    /// Either `"shutdown"` or `"restart"`.
    pub kind: &'static str,
    /// Whole seconds remaining until termination.
    pub remaining_secs: u64,
    /// Human-readable reason provided when scheduled.
    pub reason: String,
}

fn scheduled_state_lock() -> &'static Mutex<ScheduledState> {
    SCHEDULED_STATE.get_or_init(|| Mutex::new(ScheduledState::default()))
}

fn final_shutdown_message_for_kind(kind: u8) -> &'static str {
    match kind {
        1 => "Restarting now!",
        2 => "World wipe in progress — disconnecting all players.",
        _ => "Shutting down now!",
    }
}

/// Returns the final message to broadcast when the server actually terminates.
pub fn final_shutdown_message() -> &'static str {
    final_shutdown_message_for_kind(SHUTDOWN_KIND.load(Ordering::SeqCst))
}

/// Returns whether the active shutdown was initiated by the console `wipe world` command.
pub fn is_world_wipe_shutdown() -> bool {
    SHUTDOWN_KIND.load(Ordering::SeqCst) == 2
}

/// Snapshot of the currently active shutdown/restart countdown, if any.
pub fn scheduled_shutdown_status() -> Option<ScheduledShutdownInfo> {
    if !scheduled_shutdown_pending() {
        return None;
    }
    let guard = scheduled_state_lock().lock().ok()?;
    let deadline = guard.deadline?;
    let kind = match guard.kind.unwrap_or(CountdownKind::Shutdown) {
        CountdownKind::Shutdown => "shutdown",
        CountdownKind::Restart => "restart",
    };
    let remaining_secs = deadline
        .saturating_duration_since(tokio::time::Instant::now())
        .as_secs();
    Some(ScheduledShutdownInfo {
        kind,
        remaining_secs,
        reason: guard.reason.clone().unwrap_or_default(),
    })
}

/// Format an arbitrary remaining duration (in seconds) as a human-readable string.
pub fn format_remaining_duration(secs: u64) -> String {
    if secs == 0 {
        return "less than a second".to_string();
    }
    if secs >= 3600 {
        let hours = secs / 3600;
        let mins = (secs % 3600) / 60;
        let h_label = if hours == 1 { "hour" } else { "hours" };
        if mins == 0 {
            format!("{hours} {h_label}")
        } else {
            let m_label = if mins == 1 { "minute" } else { "minutes" };
            format!("{hours} {h_label} {mins} {m_label}")
        }
    } else if secs >= 60 {
        let mins = secs / 60;
        let rem_secs = secs % 60;
        let m_label = if mins == 1 { "minute" } else { "minutes" };
        if rem_secs == 0 {
            format!("{mins} {m_label}")
        } else {
            let s_label = if rem_secs == 1 { "second" } else { "seconds" };
            format!("{mins} {m_label} {rem_secs} {s_label}")
        }
    } else if secs == 1 {
        "1 second".to_string()
    } else {
        format!("{secs} seconds")
    }
}

/// Returns the active shutdown/restart info if the server is currently inside
/// the configured non-Immortal login lockout window (`[shutdown] login_lockout_mins`).
pub fn login_lockout_status() -> Option<ScheduledShutdownInfo> {
    let lockout_mins = crate::config::shutdown_login_lockout_mins();
    if lockout_mins == 0 {
        return None;
    }
    let info = scheduled_shutdown_status()?;
    if info.remaining_secs <= u64::from(lockout_mins) * 60 {
        Some(info)
    } else {
        None
    }
}

/// Warning lines to display after MOTD (and before the login prompt) whenever a
/// shutdown or restart countdown is pending. Includes the Immortal-only login
/// restriction notice while inside the configured lockout window.
pub fn pending_shutdown_warning_lines() -> Vec<String> {
    let Some(info) = scheduled_shutdown_status() else {
        return Vec::new();
    };
    let remaining = format_remaining_duration(info.remaining_secs);
    let lockout_mins = crate::config::shutdown_login_lockout_mins();
    let locked = lockout_mins > 0 && info.remaining_secs <= u64::from(lockout_mins) * 60;
    if locked {
        vec![
            format!(
                "{{bold}}{{red}}WARNING: Server is pending {} in {}.{{/}}",
                info.kind, remaining
            ),
            format!(
                "{{yellow}}Logins are restricted to Immortals only while {} is in progress.{{/}}",
                info.kind
            ),
        ]
    } else {
        vec![format!(
            "{{bold}}{{yellow}}WARNING: Server is pending {} in {}.{{/}}",
            info.kind, remaining
        )]
    }
}

/// Errors returned by server shutdown control operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShutdownControlError {
    /// The shutdown channel has not been registered yet.
    NotInstalled,
    /// The shutdown channel was already registered.
    AlreadyInstalled,
    /// A scheduled shutdown or restart countdown is already running.
    AlreadyScheduled,
    /// The requested shutdown delay is not acceptable.
    InvalidDelay(String),
    /// The shutdown receiver side has gone away.
    ReceiverClosed,
}

impl fmt::Display for ShutdownControlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotInstalled => write!(f, "shutdown control has not been installed"),
            Self::AlreadyInstalled => write!(f, "shutdown control is already installed"),
            Self::AlreadyScheduled => write!(
                f,
                "a scheduled shutdown is already active (cancel it first)"
            ),
            Self::InvalidDelay(msg) => write!(f, "invalid shutdown delay: {msg}"),
            Self::ReceiverClosed => write!(f, "shutdown receiver is closed"),
        }
    }
}

impl std::error::Error for ShutdownControlError {}

/// How a shutdown request was dispatched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShutdownDispatch {
    /// The server was told to shut down immediately.
    Immediate,
    /// A countdown task now owns the shutdown and will fire later.
    Scheduled,
}

/// How the countdown broadcasts are worded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CountdownKind {
    Shutdown,
    Restart,
}

impl CountdownKind {
    fn verb(&self) -> &'static str {
        match self {
            Self::Shutdown => "shut down",
            Self::Restart => "restart",
        }
    }
}

/// Register the server's shutdown watch channel for signal and API callers.
pub fn install_shutdown_sender(sender: watch::Sender<bool>) -> Result<(), ShutdownControlError> {
    SHUTDOWN_TX
        .set(sender)
        .map_err(|_| ShutdownControlError::AlreadyInstalled)
}

/// Request an immediate graceful shutdown through the normal server path.
///
/// Idempotent if shutdown has already been signalled. If a scheduled countdown
/// is active, it is aborted and `SHUTDOWN_KIND` resets to `Shutdown` (unless a
/// world wipe is already active).
pub fn request_immediate_shutdown(reason: &str) -> Result<(), ShutdownControlError> {
    let sender = shutdown_sender()?;
    if *sender.borrow() {
        tracing::debug!(reason, "Immediate shutdown requested but already signalled");
        return Ok(());
    }
    let handle = match scheduled_state_lock().lock() {
        Ok(mut guard) => {
            guard.kind = None;
            guard.deadline = None;
            guard.reason = None;
            guard.handle.take()
        }
        Err(_) => None,
    };
    if let Some(h) = handle {
        h.abort();
    }
    SCHEDULE_EPOCH.fetch_add(1, Ordering::SeqCst);
    SCHEDULED_SHUTDOWN_ACTIVE.store(false, Ordering::SeqCst);
    if !is_world_wipe_shutdown() {
        SHUTDOWN_KIND.store(0, Ordering::SeqCst);
    }
    tracing::info!(reason, "Immediate graceful shutdown requested");
    sender
        .send(true)
        .map_err(|_| ShutdownControlError::ReceiverClosed)
}

/// Complete a scheduled countdown by signalling shutdown while preserving
/// `SHUTDOWN_KIND` (`0` = Shutdown, `1` = Restart) so the accept loop reads
/// the accurate final message without racing against state cleanup.
fn complete_scheduled_shutdown(reason: &str) {
    if let Ok(sender) = shutdown_sender() {
        if !*sender.borrow() {
            tracing::info!(reason, "Scheduled countdown finished; signalling shutdown");
            if let Err(e) = sender.send(true) {
                tracing::error!(error = %e, "Failed to request scheduled shutdown");
            }
        }
    } else {
        tracing::error!("Failed to request scheduled shutdown: channel not installed");
    }
    SCHEDULE_EPOCH.fetch_add(1, Ordering::SeqCst);
    SCHEDULED_SHUTDOWN_ACTIVE.store(false, Ordering::SeqCst);
    if let Ok(mut guard) = scheduled_state_lock().lock() {
        guard.handle = None;
        guard.kind = None;
        guard.deadline = None;
        guard.reason = None;
    }
}

/// Initiate an immediate shutdown for a console-confirmed `wipe world` operation.
///
/// Validates the shutdown channel before mutating state, quietly aborts any
/// pending scheduled shutdown/restart countdown without broadcasting a
/// cancellation notice, marks the shutdown kind as `WorldWipe`, and signals
/// the shutdown channel so the server drains without saving.
pub fn request_world_wipe_shutdown() -> Result<(), ShutdownControlError> {
    let sender = shutdown_sender()?;
    let handle = match scheduled_state_lock().lock() {
        Ok(mut guard) => {
            guard.kind = None;
            guard.deadline = None;
            guard.reason = None;
            guard.handle.take()
        }
        Err(_) => None,
    };
    if let Some(h) = handle {
        h.abort();
    }
    SCHEDULE_EPOCH.fetch_add(1, Ordering::SeqCst);
    SCHEDULED_SHUTDOWN_ACTIVE.store(false, Ordering::SeqCst);
    SHUTDOWN_KIND.store(2, Ordering::SeqCst);
    tracing::warn!(target: "audit", "Immediate shutdown requested for world wipe");
    if sender.send(true).is_err() {
        SHUTDOWN_KIND.store(0, Ordering::SeqCst);
        return Err(ShutdownControlError::ReceiverClosed);
    }
    Ok(())
}

/// Validate a delay expressed in whole minutes against the configured cap.
///
/// Zero is always valid and yields a zero duration (= shut down immediately).
pub fn validate_delay_minutes(mins: u32) -> Result<Duration, ShutdownControlError> {
    let cap = crate::config::shutdown_max_delay_mins();
    if mins > cap {
        return Err(ShutdownControlError::InvalidDelay(format!(
            "delay must be at most {cap} minutes"
        )));
    }
    Ok(Duration::from_secs(u64::from(mins) * 60))
}

/// Shut down after `delay`, or immediately when `delay` is zero.
///
/// This is the single entry point all callers (signals, console, in-game
/// command, API) should use to request a future shutdown.
pub fn request_shutdown(
    delay: Duration,
    reason: &str,
) -> Result<ShutdownDispatch, ShutdownControlError> {
    if delay.is_zero() {
        request_immediate_shutdown(reason)?;
        Ok(ShutdownDispatch::Immediate)
    } else {
        schedule_delayed_shutdown(delay, reason)?;
        Ok(ShutdownDispatch::Scheduled)
    }
}

/// Schedule an announced, cancellable graceful shutdown countdown.
pub fn schedule_delayed_shutdown(
    delay: Duration,
    reason: &str,
) -> Result<(), ShutdownControlError> {
    let cap = crate::config::shutdown_max_delay_mins();
    if delay > Duration::from_secs(u64::from(cap) * 60) {
        return Err(ShutdownControlError::InvalidDelay(format!(
            "delay must be at most {cap} minutes"
        )));
    }
    let marks = countdown_marks(delay, CountdownKind::Shutdown);
    spawn_countdown_task(CountdownKind::Shutdown, marks, delay, reason.to_owned())
}

/// Broadcast a five-minute restart countdown, then gracefully shut down.
///
/// Used by SIGUSR1 / the deploy restart workflow; shares the countdown
/// machinery with [`schedule_delayed_shutdown`] but uses restart wording.
pub fn schedule_restart_countdown() -> Result<(), ShutdownControlError> {
    let delay = Duration::from_secs(FINAL_TAIL_THRESHOLD_SECS);
    let marks = countdown_marks(delay, CountdownKind::Restart);
    spawn_countdown_task(
        CountdownKind::Restart,
        marks,
        delay,
        "scheduled restart countdown".to_owned(),
    )
}

/// Cancel a pending scheduled shutdown, if one is active.
///
/// Returns whether a countdown was actually cancelled. Players are notified.
pub fn cancel_scheduled_shutdown(reason: &str) -> bool {
    if is_world_wipe_shutdown() {
        tracing::info!(
            reason,
            "Cancel ignored: world wipe shutdown is already in progress"
        );
        return false;
    }
    let handle = match scheduled_state_lock().lock() {
        Ok(mut guard) => {
            let h = guard.handle.take();
            if h.is_none() && SCHEDULED_SHUTDOWN_ACTIVE.load(Ordering::SeqCst) {
                guard.kind = None;
                guard.deadline = None;
                guard.reason = None;
                SHUTDOWN_KIND.store(0, Ordering::SeqCst);
                SCHEDULE_EPOCH.fetch_add(1, Ordering::SeqCst);
                SCHEDULED_SHUTDOWN_ACTIVE.store(false, Ordering::SeqCst);
            }
            if let Some(ref inner) = h
                && inner.is_finished()
            {
                guard.kind = None;
                guard.deadline = None;
                guard.reason = None;
                SHUTDOWN_KIND.store(0, Ordering::SeqCst);
                SCHEDULE_EPOCH.fetch_add(1, Ordering::SeqCst);
                SCHEDULED_SHUTDOWN_ACTIVE.store(false, Ordering::SeqCst);
                return false;
            }
            guard.kind = None;
            guard.deadline = None;
            guard.reason = None;
            h
        }
        Err(_) => return false,
    };

    let Some(handle) = handle else {
        tracing::info!(
            reason,
            "Cancel requested but no scheduled shutdown is active"
        );
        return false;
    };

    handle.abort();
    SHUTDOWN_KIND.store(0, Ordering::SeqCst);
    SCHEDULE_EPOCH.fetch_add(1, Ordering::SeqCst);
    SCHEDULED_SHUTDOWN_ACTIVE.store(false, Ordering::SeqCst);
    tracing::warn!(target: "audit", reason, "Scheduled shutdown cancelled");

    // Notify players from a detached task so this stays callable from sync
    // contexts (e.g. in-game command handlers). Best-effort only.
    tokio::spawn(async move {
        crate::console_broadcast("Server shutdown cancelled.").await;
    });
    true
}

/// Whether a delayed shutdown or restart countdown is currently pending.
pub fn scheduled_shutdown_pending() -> bool {
    SCHEDULED_SHUTDOWN_ACTIVE.load(Ordering::SeqCst)
}

#[cfg(test)]
fn clear_scheduled_state() {
    SCHEDULE_EPOCH.fetch_add(1, Ordering::SeqCst);
    SCHEDULED_SHUTDOWN_ACTIVE.store(false, Ordering::SeqCst);
    if !is_world_wipe_shutdown() {
        SHUTDOWN_KIND.store(0, Ordering::SeqCst);
    }
    if let Ok(mut guard) = scheduled_state_lock().lock() {
        guard.handle = None;
        guard.kind = None;
        guard.deadline = None;
        guard.reason = None;
    }
}

fn spawn_countdown_task(
    kind: CountdownKind,
    marks: Vec<(Duration, String)>,
    total: Duration,
    reason: String,
) -> Result<(), ShutdownControlError> {
    let _ = shutdown_sender()?;
    let mut guard = scheduled_state_lock()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if SCHEDULED_SHUTDOWN_ACTIVE.load(Ordering::SeqCst) || is_world_wipe_shutdown() {
        return Err(ShutdownControlError::AlreadyScheduled);
    }

    let my_epoch = SCHEDULE_EPOCH.fetch_add(1, Ordering::SeqCst) + 1;
    let start = tokio::time::Instant::now();
    SCHEDULED_SHUTDOWN_ACTIVE.store(true, Ordering::SeqCst);
    SHUTDOWN_KIND.store(u8::from(kind == CountdownKind::Restart), Ordering::SeqCst);
    guard.kind = Some(kind);
    guard.deadline = Some(start + total);
    guard.reason = Some(reason.clone());

    // Convert remaining-time marks into absolute offsets from task start.
    let schedule: Vec<(Duration, String)> = marks
        .into_iter()
        .map(|(remaining, message)| (total - remaining, message))
        .collect();

    tracing::warn!(
        target: "audit",
        kind = ?kind,
        delay_secs = total.as_secs(),
        reason = %reason,
        "Scheduled shutdown countdown started"
    );

    let handle = tokio::spawn(async move {
        for (offset, message) in &schedule {
            if SCHEDULE_EPOCH.load(Ordering::SeqCst) != my_epoch {
                return;
            }
            tokio::time::sleep_until(start + *offset).await;
            if SCHEDULE_EPOCH.load(Ordering::SeqCst) != my_epoch {
                return;
            }
            let sent = crate::console_broadcast(message).await;
            tracing::debug!(
                remaining_secs = total.saturating_sub(*offset).as_secs(),
                sent,
                "Scheduled shutdown countdown broadcast"
            );
        }
        if SCHEDULE_EPOCH.load(Ordering::SeqCst) != my_epoch {
            return;
        }
        tokio::time::sleep_until(start + total).await;
        if SCHEDULE_EPOCH.load(Ordering::SeqCst) != my_epoch {
            return;
        }
        complete_scheduled_shutdown(&reason);
    });

    guard.handle = Some(handle);
    Ok(())
}

fn shutdown_sender() -> Result<&'static watch::Sender<bool>, ShutdownControlError> {
    SHUTDOWN_TX.get().ok_or(ShutdownControlError::NotInstalled)
}

/// Build the ordered countdown mark list (remaining time, broadcast text) for
/// a total delay, skipping marks that fall beyond it.
fn countdown_marks(total: Duration, kind: CountdownKind) -> Vec<(Duration, String)> {
    let total_secs = total.as_secs();
    let mut marks: BTreeMap<u64, String> = BTreeMap::new();

    // Schedule-time announcement.
    if total_secs > 0 {
        marks.insert(total_secs, remaining_message(kind, total_secs));
    }

    // Hourly announcements while more than the final tail remains.
    let mut hours = 1u64;
    while hours * 3600 < total_secs && total_secs - hours * 3600 > FINAL_TAIL_THRESHOLD_SECS {
        let remaining = total_secs - hours * 3600;
        marks
            .entry(remaining)
            .or_insert_with(|| remaining_message(kind, remaining));
        hours += 1;
    }

    // Final five minutes, one announcement per minute.
    for &secs in &FINAL_MINUTES_SECS {
        if secs < total_secs {
            marks
                .entry(secs)
                .or_insert_with(|| remaining_message(kind, secs));
        }
    }

    // Final stretch seconds.
    for &secs in &FINAL_SECONDS_MARKS {
        if secs < total_secs {
            marks
                .entry(secs)
                .or_insert_with(|| tail_message(kind, secs));
        }
    }

    marks
        .into_iter()
        .rev()
        .map(|(secs, message)| (Duration::from_secs(secs), message))
        .collect()
}

fn remaining_message(kind: CountdownKind, secs: u64) -> String {
    format!(
        "Server will {} in {}...",
        kind.verb(),
        human_duration(Duration::from_secs(secs))
    )
}

fn tail_message(kind: CountdownKind, secs: u64) -> String {
    if secs >= 10 {
        format!("Server will {} in {secs} seconds...", kind.verb())
    } else {
        format!("{secs}...")
    }
}

fn human_duration(d: Duration) -> String {
    let secs = d.as_secs();
    if secs.is_multiple_of(3600) {
        let hours = secs / 3600;
        if hours == 1 {
            "1 hour".to_string()
        } else {
            format!("{hours} hours")
        }
    } else if secs.is_multiple_of(60) {
        let mins = secs / 60;
        if mins == 1 {
            "1 minute".to_string()
        } else {
            format!("{mins} minutes")
        }
    } else if secs == 1 {
        "1 second".to_string()
    } else {
        format!("{secs} seconds")
    }
}

#[cfg(test)]
pub(crate) fn shutdown_test_lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

#[cfg(test)]
pub(crate) fn set_world_wipe_for_test(active: bool) {
    SHUTDOWN_KIND.store(if active { 2 } else { 0 }, Ordering::SeqCst);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn messages(marks: &[(Duration, String)]) -> Vec<&str> {
        marks.iter().map(|(_, m)| m.as_str()).collect()
    }

    fn remaining_secs(marks: &[(Duration, String)]) -> Vec<u64> {
        marks.iter().map(|(d, _)| d.as_secs()).collect()
    }

    #[test]
    fn shutdown_five_minutes_has_full_countdown() {
        let marks = countdown_marks(Duration::from_secs(300), CountdownKind::Shutdown);
        let secs = remaining_secs(&marks);
        assert_eq!(secs, vec![300, 240, 180, 120, 60, 30, 10, 5, 4, 3, 2, 1]);
        let msgs = messages(&marks);
        assert_eq!(msgs[0], "Server will shut down in 5 minutes...");
        assert_eq!(msgs[4], "Server will shut down in 1 minute...");
        assert_eq!(msgs[5], "Server will shut down in 30 seconds...");
        assert_eq!(msgs[6], "Server will shut down in 10 seconds...");
        assert_eq!(msgs[7], "5...");
        assert_eq!(msgs[11], "1...");
        assert_eq!(final_shutdown_message_for_kind(0), "Shutting down now!");
    }

    #[test]
    fn restart_wording_is_used_for_restart_kind() {
        let marks = countdown_marks(Duration::from_secs(300), CountdownKind::Restart);
        let msgs = messages(&marks);
        assert_eq!(msgs[0], "Server will restart in 5 minutes...");
        assert_eq!(msgs[4], "Server will restart in 1 minute...");
        assert_eq!(msgs[11], "1...");
        assert_eq!(final_shutdown_message_for_kind(1), "Restarting now!");
    }

    #[test]
    fn long_delay_announces_hourly_then_tail() {
        let marks = countdown_marks(Duration::from_secs(5400), CountdownKind::Shutdown);
        assert_eq!(
            messages(&marks)[0],
            "Server will shut down in 90 minutes..."
        );
        assert!(
            marks
                .iter()
                .any(|(_, m)| m == "Server will shut down in 30 minutes..."),
            "expected an hourly mark at 30 minutes remaining"
        );
        // No per-hour marks between 30m and the 5-minute tail.
        let secs = remaining_secs(&marks);
        assert!(!secs.iter().any(|&s| s > 300 && s < 1800));
    }

    #[test]
    fn multi_hour_delay_uses_hour_wording() {
        let marks = countdown_marks(Duration::from_secs(10800), CountdownKind::Shutdown);
        assert_eq!(messages(&marks)[0], "Server will shut down in 3 hours...");
        assert!(
            marks
                .iter()
                .any(|(_, m)| m == "Server will shut down in 1 hour...")
        );
    }

    #[test]
    fn one_minute_delay_skips_longer_marks() {
        let marks = countdown_marks(Duration::from_secs(60), CountdownKind::Shutdown);
        let secs = remaining_secs(&marks);
        assert_eq!(secs, vec![60, 30, 10, 5, 4, 3, 2, 1]);
        assert_eq!(messages(&marks)[0], "Server will shut down in 1 minute...");
    }

    #[test]
    fn sub_minute_delay_skips_minute_marks() {
        let marks = countdown_marks(Duration::from_secs(45), CountdownKind::Shutdown);
        let secs = remaining_secs(&marks);
        assert_eq!(secs, vec![45, 30, 10, 5, 4, 3, 2, 1]);
        assert_eq!(
            messages(&marks)[0],
            "Server will shut down in 45 seconds..."
        );
    }

    #[test]
    fn human_duration_formats_hours_minutes_seconds() {
        assert_eq!(human_duration(Duration::from_secs(3600)), "1 hour");
        assert_eq!(human_duration(Duration::from_secs(7200)), "2 hours");
        assert_eq!(human_duration(Duration::from_secs(120)), "2 minutes");
        assert_eq!(human_duration(Duration::from_secs(60)), "1 minute");
        assert_eq!(human_duration(Duration::from_secs(1)), "1 second");
        assert_eq!(human_duration(Duration::from_secs(45)), "45 seconds");
    }

    #[test]
    fn validate_delay_accepts_zero_through_cap() {
        assert_eq!(validate_delay_minutes(0).unwrap(), Duration::from_secs(0));
        assert_eq!(validate_delay_minutes(1).unwrap(), Duration::from_secs(60));
        assert_eq!(
            validate_delay_minutes(300).unwrap(),
            Duration::from_secs(18000)
        );
    }

    #[test]
    fn validate_delay_rejects_values_over_cap() {
        assert!(matches!(
            validate_delay_minutes(301),
            Err(ShutdownControlError::InvalidDelay(_))
        ));
    }

    #[tokio::test]
    async fn cancel_aborts_pending_shutdown_without_signalling() {
        let _guard = shutdown_test_lock().lock().await;
        let (_tx, mut rx) = watch::channel(false);
        let _ = install_shutdown_sender(_tx.clone());
        let _ = cancel_scheduled_shutdown("test reset");

        schedule_delayed_shutdown(Duration::from_secs(2), "test").expect("schedule should succeed");
        assert!(scheduled_shutdown_pending());
        assert!(cancel_scheduled_shutdown("test"));
        assert!(!scheduled_shutdown_pending());

        // The countdown must not fire the shutdown channel after cancellation.
        let result = tokio::time::timeout(Duration::from_millis(700), rx.changed()).await;
        assert!(
            result.is_err(),
            "shutdown signal should not fire after cancel"
        );
    }

    #[tokio::test]
    async fn duplicate_schedule_does_not_corrupt_shutdown_kind() {
        let _guard = shutdown_test_lock().lock().await;
        let (_tx, _rx) = watch::channel(false);
        let _ = install_shutdown_sender(_tx.clone());

        let _ = cancel_scheduled_shutdown("test reset");
        schedule_delayed_shutdown(Duration::from_secs(60), "maintenance").unwrap();
        assert_eq!(final_shutdown_message(), "Shutting down now!");
        let info = scheduled_shutdown_status().expect("status should be active");
        assert_eq!(info.kind, "shutdown");
        assert_eq!(info.reason, "maintenance");
        assert!(info.remaining_secs > 0 && info.remaining_secs <= 60);

        let err = schedule_restart_countdown().unwrap_err();
        assert_eq!(err, ShutdownControlError::AlreadyScheduled);
        // Must preserve original shutdown kind after rejected duplicate request.
        assert_eq!(final_shutdown_message(), "Shutting down now!");
        assert!(cancel_scheduled_shutdown("test cleanup"));
        assert!(scheduled_shutdown_status().is_none());
    }

    #[test]
    fn world_wipe_shutdown_message_matches_kind() {
        assert_eq!(final_shutdown_message_for_kind(0), "Shutting down now!");
        assert_eq!(final_shutdown_message_for_kind(1), "Restarting now!");
        assert_eq!(
            final_shutdown_message_for_kind(2),
            "World wipe in progress — disconnecting all players."
        );
    }

    #[tokio::test]
    async fn world_wipe_shutdown_aborts_scheduled_countdown_and_sets_flag() {
        let _guard = shutdown_test_lock().lock().await;
        let (tx, mut rx) = watch::channel(false);
        let _ = install_shutdown_sender(tx.clone());
        let _ = cancel_scheduled_shutdown("test reset");
        SHUTDOWN_KIND.store(0, Ordering::SeqCst);

        // Only run the full channel assertion if our tx won the OnceLock.
        let prev_kind = SHUTDOWN_KIND.load(Ordering::SeqCst);
        assert_eq!(prev_kind, 0);

        let _ = schedule_delayed_shutdown(Duration::from_secs(60), "maintenance");
        assert!(scheduled_shutdown_pending());

        let wipe_res = request_world_wipe_shutdown();
        assert!(!scheduled_shutdown_pending());
        match wipe_res {
            Ok(()) => {
                assert!(is_world_wipe_shutdown());
                assert_eq!(
                    final_shutdown_message(),
                    "World wipe in progress — disconnecting all players."
                );
                // Check receiver if we owned the OnceLock sender.
                if SHUTDOWN_TX
                    .get()
                    .is_some_and(|installed| installed.same_channel(&tx))
                {
                    assert!(rx.changed().await.is_ok());
                    assert!(*rx.borrow());
                }
            }
            // Another test in this binary may have installed the OnceLock sender and dropped its receiver.
            Err(ShutdownControlError::ReceiverClosed) => {
                assert!(!is_world_wipe_shutdown());
            }
            Err(e) => panic!("unexpected error from request_world_wipe_shutdown: {e}"),
        }

        // Restore global state for sibling tests.
        SHUTDOWN_KIND.store(0, Ordering::SeqCst);
        assert!(!is_world_wipe_shutdown());
    }

    #[tokio::test]
    async fn world_wipe_shutdown_cannot_be_clobbered_by_clear_cancel_or_schedule() {
        let _guard = shutdown_test_lock().lock().await;
        let (tx, _rx) = watch::channel(false);
        let _ = install_shutdown_sender(tx);
        let _ = cancel_scheduled_shutdown("test reset");

        set_world_wipe_for_test(true);
        assert!(is_world_wipe_shutdown());

        clear_scheduled_state();
        assert!(is_world_wipe_shutdown());

        assert!(!cancel_scheduled_shutdown("test"));
        assert!(is_world_wipe_shutdown());

        assert_eq!(
            schedule_delayed_shutdown(Duration::from_secs(60), "test"),
            Err(ShutdownControlError::AlreadyScheduled)
        );
        assert!(is_world_wipe_shutdown());

        set_world_wipe_for_test(false);
        assert!(!is_world_wipe_shutdown());
    }

    #[test]
    fn format_remaining_duration_handles_arbitrary_values() {
        assert_eq!(format_remaining_duration(0), "less than a second");
        assert_eq!(format_remaining_duration(1), "1 second");
        assert_eq!(format_remaining_duration(45), "45 seconds");
        assert_eq!(format_remaining_duration(60), "1 minute");
        assert_eq!(format_remaining_duration(90), "1 minute 30 seconds");
        assert_eq!(format_remaining_duration(272), "4 minutes 32 seconds");
        assert_eq!(format_remaining_duration(300), "5 minutes");
        assert_eq!(format_remaining_duration(3600), "1 hour");
        assert_eq!(format_remaining_duration(4500), "1 hour 15 minutes");
        assert_eq!(format_remaining_duration(7200), "2 hours");
        assert_eq!(format_remaining_duration(7260), "2 hours 1 minute");
    }

    #[tokio::test]
    async fn scheduled_restart_completion_preserves_restart_kind() {
        let _guard = shutdown_test_lock().lock().await;
        let (tx, _rx) = watch::channel(false);
        let _ = install_shutdown_sender(tx);
        let _ = cancel_scheduled_shutdown("test reset");

        // Set restart kind and simulate countdown completion.
        SHUTDOWN_KIND.store(1, Ordering::SeqCst);
        SCHEDULED_SHUTDOWN_ACTIVE.store(true, Ordering::SeqCst);
        complete_scheduled_shutdown("test restart completion");
        assert!(!scheduled_shutdown_pending());
        assert_eq!(final_shutdown_message(), "Restarting now!");

        // Cleanup global state for sibling tests.
        SHUTDOWN_KIND.store(0, Ordering::SeqCst);
    }

    #[tokio::test]
    async fn login_lockout_and_warning_lines_respect_threshold() {
        let _guard = shutdown_test_lock().lock().await;
        let (tx, _rx) = watch::channel(false);
        let _ = install_shutdown_sender(tx);
        let _ = cancel_scheduled_shutdown("test reset");
        assert!(login_lockout_status().is_none());
        assert!(pending_shutdown_warning_lines().is_empty());

        // 10 minutes > default 5-minute lockout threshold.
        schedule_delayed_shutdown(Duration::from_secs(600), "maintenance").unwrap();
        assert!(login_lockout_status().is_none());
        let far_lines = pending_shutdown_warning_lines();
        assert_eq!(far_lines.len(), 1);
        assert!(far_lines[0].contains("WARNING: Server is pending shutdown in"));
        assert!(cancel_scheduled_shutdown("test reset"));

        // 4 minutes <= default 5-minute lockout threshold.
        schedule_delayed_shutdown(Duration::from_secs(240), "maintenance").unwrap();
        let locked = login_lockout_status().expect("should be locked out");
        assert_eq!(locked.kind, "shutdown");
        let near_lines = pending_shutdown_warning_lines();
        assert_eq!(near_lines.len(), 2);
        assert!(near_lines[0].contains("WARNING: Server is pending shutdown in"));
        assert!(near_lines[1].contains("Logins are restricted to Immortals only"));
        assert!(cancel_scheduled_shutdown("test cleanup"));
    }
}
