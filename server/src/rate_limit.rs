//! Ingress rate limiting, per-IP abuse controls, and terminal escape sanitization.

use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const MAX_PUBLIC_CONNS_PER_MIN: usize = 20;
const MAX_PUBLIC_ACCOUNT_CREATES_PER_HOUR: usize = 5;
const MAX_FAILED_LOGINS_BEFORE_COOLDOWN: usize = 10;
const FAILED_LOGIN_WINDOW: Duration = Duration::from_secs(300);
const FAILED_LOGIN_COOLDOWN: Duration = Duration::from_secs(60);
const MAX_API_AUTH_FAILS_PER_MIN: usize = 20;
const API_AUTH_COOLDOWN: Duration = Duration::from_secs(60);
const MAX_TRACKED_IPS: usize = 4_096;

#[derive(Default)]
struct IpWindowState {
    conn_times: VecDeque<Instant>,
    account_create_times: VecDeque<Instant>,
    failed_login_times: VecDeque<Instant>,
    login_blocked_until: Option<Instant>,
    api_fail_times: VecDeque<Instant>,
    api_blocked_until: Option<Instant>,
}

fn prune_older_than(q: &mut VecDeque<Instant>, now: Instant, window: Duration) {
    while let Some(&front) = q.front() {
        if now.duration_since(front) > window {
            q.pop_front();
        } else {
            break;
        }
    }
}

fn get_tracker() -> &'static Mutex<HashMap<IpAddr, IpWindowState>> {
    static TRACKER: OnceLock<Mutex<HashMap<IpAddr, IpWindowState>>> = OnceLock::new();
    TRACKER.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Normalize an IP into its rate-limit bucket key. Non-loopback IPv6 addresses
/// are masked to their `/64` prefix so rotating interface IDs cannot bypass
/// per-client rate limits.
pub fn normalize_bucket_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) if !v6.is_loopback() => {
            let segs = v6.segments();
            IpAddr::V6(std::net::Ipv6Addr::new(
                segs[0], segs[1], segs[2], segs[3], 0, 0, 0, 0,
            ))
        }
        other => other,
    }
}

fn with_ip_state<R>(ip: IpAddr, f: impl FnOnce(&mut IpWindowState) -> R) -> R {
    let bucket_ip = normalize_bucket_ip(ip);
    let mut map = get_tracker().lock().unwrap_or_else(|e| e.into_inner());
    if map.len() >= MAX_TRACKED_IPS && !map.contains_key(&bucket_ip) {
        let now = Instant::now();
        map.retain(|_, s| {
            s.login_blocked_until.is_some_and(|u| u > now)
                || s.api_blocked_until.is_some_and(|u| u > now)
                || s.conn_times
                    .back()
                    .is_some_and(|&t| now.duration_since(t) < Duration::from_secs(3600))
                || s.account_create_times
                    .back()
                    .is_some_and(|&t| now.duration_since(t) < Duration::from_secs(3600))
                || s.failed_login_times
                    .back()
                    .is_some_and(|&t| now.duration_since(t) < FAILED_LOGIN_WINDOW)
                || s.api_fail_times
                    .back()
                    .is_some_and(|&t| now.duration_since(t) < Duration::from_secs(300))
        });
        if map.len() >= MAX_TRACKED_IPS
            && let Some(first) = map.keys().next().copied()
        {
            map.remove(&first);
        }
    }
    let state = map.entry(bucket_ip).or_default();
    f(state)
}

/// Active connection limit for a peer IP (more generous on loopback for dev/tests).
pub fn max_active_conns_for_ip(ip: IpAddr) -> usize {
    if ip.is_loopback() { 64 } else { 16 }
}

/// Check and record a new TCP connection attempt from `ip`.
pub fn allow_new_connection(ip: IpAddr) -> bool {
    if ip.is_loopback() {
        return true;
    }
    let now = Instant::now();
    with_ip_state(ip, |s| {
        prune_older_than(&mut s.conn_times, now, Duration::from_secs(60));
        if s.conn_times.len() >= MAX_PUBLIC_CONNS_PER_MIN {
            return false;
        }
        s.conn_times.push_back(now);
        true
    })
}

/// Check whether `ip` is currently in a login failure cooldown.
pub fn is_login_blocked(ip: Option<IpAddr>) -> bool {
    let Some(ip) = ip else {
        return false;
    };
    if ip.is_loopback() {
        return false;
    }
    let now = Instant::now();
    with_ip_state(ip, |s| s.login_blocked_until.is_some_and(|u| u > now))
}

/// Record a failed login attempt for `ip`, triggering a cooldown if threshold is hit.
pub fn record_failed_login(ip: Option<IpAddr>) {
    let Some(ip) = ip else {
        return;
    };
    if ip.is_loopback() {
        return;
    }
    let now = Instant::now();
    with_ip_state(ip, |s| {
        prune_older_than(&mut s.failed_login_times, now, FAILED_LOGIN_WINDOW);
        s.failed_login_times.push_back(now);
        if s.failed_login_times.len() >= MAX_FAILED_LOGINS_BEFORE_COOLDOWN {
            s.login_blocked_until = Some(now + FAILED_LOGIN_COOLDOWN);
            s.failed_login_times.clear();
            tracing::warn!(
                target: "security",
                %ip,
                cooldown_secs = FAILED_LOGIN_COOLDOWN.as_secs(),
                "IP placed on login cooldown after repeated failed logins"
            );
        }
    });
}

/// Check and record an account creation attempt from `ip`.
pub fn allow_account_creation(ip: Option<IpAddr>) -> bool {
    let Some(ip) = ip else {
        return true;
    };
    if ip.is_loopback() {
        return true;
    }
    let now = Instant::now();
    with_ip_state(ip, |s| {
        prune_older_than(&mut s.account_create_times, now, Duration::from_secs(3600));
        if s.account_create_times.len() >= MAX_PUBLIC_ACCOUNT_CREATES_PER_HOUR {
            return false;
        }
        s.account_create_times.push_back(now);
        true
    })
}

/// Check whether `ip` is temporarily blocked from API auth due to repeated failures.
pub fn is_api_auth_blocked(ip: Option<IpAddr>) -> bool {
    let Some(ip) = ip else {
        return false;
    };
    if ip.is_loopback() {
        return false;
    }
    let now = Instant::now();
    with_ip_state(ip, |s| s.api_blocked_until.is_some_and(|u| u > now))
}

/// Record a failed API authentication attempt for `ip`.
pub fn record_api_auth_failure(ip: Option<IpAddr>) {
    let Some(ip) = ip else {
        return;
    };
    if ip.is_loopback() {
        return;
    }
    let now = Instant::now();
    with_ip_state(ip, |s| {
        prune_older_than(&mut s.api_fail_times, now, Duration::from_secs(60));
        s.api_fail_times.push_back(now);
        if s.api_fail_times.len() >= MAX_API_AUTH_FAILS_PER_MIN {
            s.api_blocked_until = Some(now + API_AUTH_COOLDOWN);
            s.api_fail_times.clear();
            tracing::warn!(
                target: "security",
                %ip,
                cooldown_secs = API_AUTH_COOLDOWN.as_secs(),
                "IP placed on API auth cooldown after repeated failures"
            );
        }
    });
}

/// Strip C0/C1 control characters (including `\x1b` ESC, `\x07` BEL, `\r`, `\n`,
/// `\x7f` DEL, and `\u{0080}..=\u{009f}`) from untrusted inbound client input.
pub fn sanitize_inbound_line(input: &str) -> String {
    input.chars().filter(|c| !c.is_control()).collect()
}

/// Per-connection token-bucket command rate limiter.
pub struct CommandRateLimiter {
    tokens: f64,
    last_refill: Instant,
    consecutive_throttled: u32,
}

impl Default for CommandRateLimiter {
    fn default() -> Self {
        Self::new(20.0)
    }
}

impl CommandRateLimiter {
    pub fn new(initial_tokens: f64) -> Self {
        Self {
            tokens: initial_tokens,
            last_refill: Instant::now(),
            consecutive_throttled: 0,
        }
    }

    /// Consume one command token. Returns `Ok(())` if allowed, `Err(should_disconnect)`
    /// when rate-limited.
    pub fn check(&mut self, burst: f64, refill_per_sec: f64) -> Result<(), bool> {
        let now = Instant::now();
        let elapsed = now.duration_since(self.last_refill).as_secs_f64();
        self.last_refill = now;
        self.tokens = (self.tokens + elapsed * refill_per_sec).min(burst);
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            self.consecutive_throttled = 0;
            Ok(())
        } else {
            self.consecutive_throttled = self.consecutive_throttled.saturating_add(1);
            Err(self.consecutive_throttled >= 50)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sanitize_inbound_line_strips_ansi_and_controls() {
        let raw = "hello\x1b]52;c;ZXZpbA==\x07\x1b[2J\x08\r\n\u{009b}31m world\x7f";
        let clean = sanitize_inbound_line(raw);
        assert!(!clean.contains('\x1b'));
        assert!(!clean.contains('\x07'));
        assert!(!clean.contains('\r'));
        assert!(!clean.contains('\n'));
        assert!(!clean.contains('\u{009b}'));
        assert!(clean.starts_with("hello"));
        assert!(clean.contains("world"));
    }

    #[test]
    fn test_command_rate_limiter_throttles_and_disconnects_flood() {
        let mut limiter = CommandRateLimiter::new(2.0);
        assert!(limiter.check(2.0, 0.0).is_ok());
        assert!(limiter.check(2.0, 0.0).is_ok());
        assert_eq!(limiter.check(2.0, 0.0), Err(false));
        let mut disconnected = false;
        for _ in 0..50 {
            if limiter.check(2.0, 0.0) == Err(true) {
                disconnected = true;
                break;
            }
        }
        assert!(disconnected);
    }

    #[test]
    fn test_public_ip_failed_login_cooldown() {
        let ip: IpAddr = "198.51.100.42".parse().unwrap();
        assert!(!is_login_blocked(Some(ip)));
        for _ in 0..MAX_FAILED_LOGINS_BEFORE_COOLDOWN {
            record_failed_login(Some(ip));
        }
        assert!(is_login_blocked(Some(ip)));
    }

    #[test]
    fn test_normalize_bucket_ip_ipv6_slash_64() {
        let a: IpAddr = "2001:db8:abcd:0012::1".parse().unwrap();
        let b: IpAddr = "2001:db8:abcd:0012:ffff:ffff:ffff:9999".parse().unwrap();
        let c: IpAddr = "2001:db8:abcd:0013::1".parse().unwrap();
        let expected: IpAddr = "2001:db8:abcd:0012::".parse().unwrap();
        assert_eq!(normalize_bucket_ip(a), expected);
        assert_eq!(normalize_bucket_ip(b), expected);
        assert_ne!(normalize_bucket_ip(c), expected);

        let loopback: IpAddr = "::1".parse().unwrap();
        assert_eq!(normalize_bucket_ip(loopback), loopback);
        let v4: IpAddr = "203.0.113.7".parse().unwrap();
        assert_eq!(normalize_bucket_ip(v4), v4);
    }
}
