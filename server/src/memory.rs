//! RAM-aware OOM protection and memory-pressure sampling.
//!
//! Computes effective host + cgroup memory limits via `sysinfo`, reserves a
//! safe buffer for the OS kernel and page cache, and exposes lock-free queries
//! for load shedding and dynamic Argon2 concurrency sizing.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;
use sysinfo::System;
use tokio::sync::Semaphore;

const MIB: u64 = 1024 * 1024;
const MIN_OS_BUFFER_BYTES: u64 = 128 * MIB;
const OS_BUFFER_PERCENT: u64 = 15;
pub const ARGON2_MEMORY_ESTIMATE_BYTES: u64 = 20 * MIB;

static MEMORY_PRESSURE: AtomicBool = AtomicBool::new(false);
static USABLE_HEADROOM_BYTES: AtomicU64 = AtomicU64::new(u64::MAX);
static ARGON2_SEMAPHORE: OnceLock<Semaphore> = OnceLock::new();
static BOOT_ID: OnceLock<String> = OnceLock::new();

/// Unique identifier for this server process instance (changes on every restart).
pub fn boot_id() -> &'static str {
    BOOT_ID.get_or_init(|| uuid::Uuid::new_v4().to_string())
}

#[derive(Debug, Clone, Copy)]
pub struct MemorySnapshot {
    pub effective_total: u64,
    pub effective_available: u64,
    pub os_buffer_bytes: u64,
    pub usable_headroom: u64,
}

pub fn compute_memory_snapshot(
    host_total: u64,
    host_available: u64,
    cgroup_total: Option<u64>,
    cgroup_free: Option<u64>,
) -> MemorySnapshot {
    let effective_total = match cgroup_total.filter(|&v| v > 0) {
        Some(cg) if host_total > 0 => host_total.min(cg),
        Some(cg) => cg,
        None => host_total,
    };
    let effective_available = match cgroup_free.filter(|&v| v > 0) {
        Some(cg) if host_available > 0 => host_available.min(cg),
        Some(cg) => cg,
        None => host_available,
    };
    let os_buffer_bytes = if effective_total > 0 {
        (effective_total * OS_BUFFER_PERCENT / 100)
            .max(MIN_OS_BUFFER_BYTES)
            .min(effective_total / 2)
    } else {
        MIN_OS_BUFFER_BYTES
    };
    let usable_headroom = effective_available.saturating_sub(os_buffer_bytes);
    MemorySnapshot {
        effective_total,
        effective_available,
        os_buffer_bytes,
        usable_headroom,
    }
}

pub fn sample_memory_now() -> MemorySnapshot {
    let Ok(mut sys) = System::new() else {
        USABLE_HEADROOM_BYTES.store(u64::MAX, Ordering::Relaxed);
        MEMORY_PRESSURE.store(false, Ordering::Relaxed);
        return compute_memory_snapshot(0, 0, None, None);
    };
    sys.refresh_memory();
    let (cg_total, cg_free) = sys
        .cgroup_limits()
        .map(|l| (Some(l.total_memory), Some(l.free_memory)))
        .unwrap_or((None, None));
    let snap = compute_memory_snapshot(
        sys.total_memory(),
        sys.available_memory(),
        cg_total,
        cg_free,
    );
    if snap.effective_total > 0 && snap.effective_available > 0 {
        USABLE_HEADROOM_BYTES.store(snap.usable_headroom, Ordering::Relaxed);
        let under_pressure = snap.usable_headroom < ARGON2_MEMORY_ESTIMATE_BYTES;
        MEMORY_PRESSURE.store(under_pressure, Ordering::Relaxed);
    } else {
        USABLE_HEADROOM_BYTES.store(u64::MAX, Ordering::Relaxed);
        MEMORY_PRESSURE.store(false, Ordering::Relaxed);
    }
    snap
}

/// Returns `true` when the server has exhausted its RAM headroom above the OS buffer.
pub fn is_under_memory_pressure() -> bool {
    MEMORY_PRESSURE.load(Ordering::Relaxed)
}

/// Returns `true` when at least `needed_bytes` of RAM remain above the OS buffer.
pub fn has_memory_headroom(needed_bytes: u64) -> bool {
    USABLE_HEADROOM_BYTES.load(Ordering::Relaxed) >= needed_bytes
}

/// Current usable RAM headroom above the OS buffer, in bytes.
pub fn usable_headroom_bytes() -> u64 {
    USABLE_HEADROOM_BYTES.load(Ordering::Relaxed)
}

/// Compute the initial Argon2 semaphore permit count from usable RAM and CPU count.
pub fn compute_argon2_permits(usable_headroom: u64, cpu_count: usize) -> usize {
    let cpu_cap = (cpu_count.saturating_mul(2)).clamp(2, 16);
    if usable_headroom == u64::MAX {
        return cpu_cap.min(4);
    }
    let ram_cap = (usable_headroom / ARGON2_MEMORY_ESTIMATE_BYTES) as usize;
    ram_cap.clamp(1, cpu_cap)
}

/// Shared concurrency limiter for Argon2 hashing/verification.
pub fn argon2_semaphore() -> &'static Semaphore {
    ARGON2_SEMAPHORE.get_or_init(|| {
        if cfg!(test) {
            return Semaphore::new(4);
        }
        let snap = sample_memory_now();
        let cpus = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(2);
        let headroom = if snap.effective_total > 0 && snap.effective_available > 0 {
            snap.usable_headroom
        } else {
            u64::MAX
        };
        let permits = compute_argon2_permits(headroom, cpus);
        tracing::info!(
            "Initialized Argon2 semaphore with {} permits ({} MiB usable headroom, {} MiB OS buffer)",
            permits,
            snap.usable_headroom / MIB,
            snap.os_buffer_bytes / MIB,
        );
        Semaphore::new(permits)
    })
}

/// Spawn a lightweight 1-second background task refreshing memory pressure state.
pub fn spawn_memory_sampler() {
    let _ = argon2_semaphore();
    tokio::spawn(async {
        let mut interval = tokio::time::interval(Duration::from_secs(1));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let Ok(mut sys) = System::new() else {
            tracing::warn!(
                "Failed to initialize sysinfo::System; memory pressure sampling disabled"
            );
            return;
        };
        loop {
            interval.tick().await;
            sys.refresh_memory();
            let (cg_total, cg_free) = sys
                .cgroup_limits()
                .map(|l| (Some(l.total_memory), Some(l.free_memory)))
                .unwrap_or((None, None));
            let snap = compute_memory_snapshot(
                sys.total_memory(),
                sys.available_memory(),
                cg_total,
                cg_free,
            );
            if snap.effective_total > 0 && snap.effective_available > 0 {
                USABLE_HEADROOM_BYTES.store(snap.usable_headroom, Ordering::Relaxed);
                let under_pressure = snap.usable_headroom < ARGON2_MEMORY_ESTIMATE_BYTES;
                let was_pressure = MEMORY_PRESSURE.swap(under_pressure, Ordering::Relaxed);
                if under_pressure && !was_pressure {
                    tracing::warn!(
                        "Memory pressure ACTIVE: {} MiB usable headroom (effective avail: {} MiB, OS buffer: {} MiB)",
                        snap.usable_headroom / MIB,
                        snap.effective_available / MIB,
                        snap.os_buffer_bytes / MIB,
                    );
                } else if !under_pressure && was_pressure {
                    tracing::info!(
                        "Memory pressure cleared: {} MiB usable headroom",
                        snap.usable_headroom / MIB,
                    );
                }
            } else {
                USABLE_HEADROOM_BYTES.store(u64::MAX, Ordering::Relaxed);
                MEMORY_PRESSURE.store(false, Ordering::Relaxed);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_compute_memory_snapshot_respects_cgroup_and_os_buffer() {
        let snap = compute_memory_snapshot(
            16 * 1024 * MIB,
            8 * 1024 * MIB,
            Some(1024 * MIB),
            Some(512 * MIB),
        );
        assert_eq!(snap.effective_total, 1024 * MIB);
        assert_eq!(snap.effective_available, 512 * MIB);
        // 15% of 1024 MiB = 153.6 MiB (> 128 MiB min, < 512 MiB half)
        assert!(snap.os_buffer_bytes > 150 * MIB && snap.os_buffer_bytes < 160 * MIB);
        assert_eq!(
            snap.usable_headroom,
            snap.effective_available - snap.os_buffer_bytes
        );
    }

    #[test]
    fn test_compute_memory_snapshot_low_ram_clamps_buffer_to_half() {
        let snap = compute_memory_snapshot(200 * MIB, 120 * MIB, None, None);
        assert_eq!(snap.os_buffer_bytes, 100 * MIB);
        assert_eq!(snap.usable_headroom, 20 * MIB);
    }

    #[test]
    fn test_compute_argon2_permits_scales_with_ram_and_cpu() {
        assert_eq!(compute_argon2_permits(0, 8), 1);
        assert_eq!(compute_argon2_permits(60 * MIB, 8), 3);
        assert_eq!(compute_argon2_permits(10 * 1024 * MIB, 2), 4);
        assert_eq!(compute_argon2_permits(10 * 1024 * MIB, 16), 16);
    }

    #[test]
    fn test_argon2_semaphore_keeps_headroom_deterministic_in_tests() {
        let sem = argon2_semaphore();
        assert!(sem.available_permits() >= 1);
        assert!(has_memory_headroom(ARGON2_MEMORY_ESTIMATE_BYTES));
        assert!(!is_under_memory_pressure());
    }
}
