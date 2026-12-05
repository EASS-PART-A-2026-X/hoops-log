//! Passwords, login tokens and rate limits: a port of `backend/app/security.py`.
//! Hashes use the same text format (`scrypt$N$r$p$salt$key`, standard base64), so a hash made by
//! one server verifies on the other.

use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::time::Instant;

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};

pub const SCRYPT_N: u64 = 1 << 14;
pub const SCRYPT_R: u32 = 8;
pub const SCRYPT_P: u32 = 1;
const SALT_BYTES: usize = 16;
const KEY_BYTES: usize = 32;

pub fn random_bytes<const N: usize>() -> [u8; N] {
    let mut buf = [0u8; N];
    getrandom::fill(&mut buf).expect("the system has random numbers");
    buf
}

fn derive(password: &str, salt: &[u8], n: u64, r: u32, p: u32) -> Option<Vec<u8>> {
    if n < 2 || !n.is_power_of_two() {
        return None;
    }
    let params = scrypt::Params::new(n.trailing_zeros() as u8, r, p).ok()?;
    let mut out = vec![0u8; KEY_BYTES];
    scrypt::scrypt(password.as_bytes(), salt, &params, &mut out).ok()?;
    Some(out)
}

pub fn hash_password(password: &str) -> String {
    let salt = random_bytes::<SALT_BYTES>();
    let key = derive(password, &salt, SCRYPT_N, SCRYPT_R, SCRYPT_P).expect("fixed parameters are valid");
    format!("scrypt${SCRYPT_N}${SCRYPT_R}${SCRYPT_P}${}${}", STANDARD.encode(salt), STANDARD.encode(key))
}

/// True only for the right password; a broken stored value is just false.
pub fn verify_password(password: &str, stored: &str) -> bool {
    let parts: Vec<&str> = stored.split('$').collect();
    let [scheme, n, r, p, salt, key] = parts.as_slice() else { return false };
    if *scheme != "scrypt" {
        return false;
    }
    let (Ok(n), Ok(r), Ok(p)) = (n.parse::<u64>(), r.parse::<u32>(), p.parse::<u32>()) else { return false };
    let (Ok(salt), Ok(wanted)) = (STANDARD.decode(salt), STANDARD.decode(key)) else { return false };
    let Some(actual) = derive(password, &salt, n, r, p) else { return false };
    actual.len() == wanted.len() && actual.iter().zip(&wanted).fold(0u8, |d, (a, b)| d | (a ^ b)) == 0
}

pub fn new_token() -> String {
    URL_SAFE_NO_PAD.encode(random_bytes::<32>())
}

pub fn token_hash(token: &str) -> String {
    Sha256::digest(token.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

// --- rate limits -------------------------------------------------------------------------------

/// At most `limit` hits per key in any `window` seconds (a sliding window), kept in memory.
///
/// Like the Python backend's limiter it remembers at most `MAX_KEYS` keys: when full, idle keys go
/// first and then the oldest. So a caller who makes thousands of different keys can push another
/// caller's counter out (the same behaviour, and the same trade-off, as the Python version).
pub struct RateLimiter {
    limit: usize,
    window: f64,
    start: Instant,
    hits: HashMap<String, VecDeque<f64>>,
    order: VecDeque<String>,
}

const MAX_KEYS: usize = 10_000;

impl RateLimiter {
    pub fn new(limit: usize, window: f64) -> RateLimiter {
        RateLimiter { limit, window, start: Instant::now(), hits: HashMap::new(), order: VecDeque::new() }
    }

    fn now(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }

    fn trim(&mut self, key: &str, now: f64) {
        let cutoff = now - self.window;
        if let Some(q) = self.hits.get_mut(key) {
            while q.front().is_some_and(|t| *t <= cutoff) {
                q.pop_front();
            }
        }
    }

    /// Seconds to wait if `key` is over the limit, else None. Records nothing.
    pub fn retry_after(&mut self, key: &str) -> Option<u64> {
        self.retry_after_at(key, self.now())
    }

    fn retry_after_at(&mut self, key: &str, now: f64) -> Option<u64> {
        self.trim(key, now);
        let q = self.hits.get(key)?;
        if q.len() < self.limit {
            return None;
        }
        let first = *q.front()?;
        Some(((first + self.window - now) as i64 + 1).max(1) as u64)
    }

    /// Count one attempt; the seconds to wait when it is over the limit.
    pub fn hit(&mut self, key: &str) -> Option<u64> {
        self.hit_at(key, self.now())
    }

    fn hit_at(&mut self, key: &str, now: f64) -> Option<u64> {
        if let Some(wait) = self.retry_after_at(key, now) {
            return Some(wait);
        }
        if self.limit == 0 {
            return Some(1);
        }
        if self.hits.len() >= MAX_KEYS {
            self.forget_old_keys(now);
        }
        if !self.hits.contains_key(key) {
            if self.order.len() >= 2 * MAX_KEYS {
                self.order.retain(|k| self.hits.contains_key(k)); // keep the list from growing without end
            }
            self.order.push_back(key.to_string());
        }
        self.hits.entry(key.to_string()).or_default().push_back(now);
        None
    }

    pub fn clear(&mut self, key: &str) {
        // the key stays in `order` until the next cleaning: forgetting it there costs a walk of the list
        self.hits.remove(key);
    }

    /// Drop keys with no recent hits, then the oldest keys while the table is still full.
    /// One pass over the keys and one over the order list.
    fn forget_old_keys(&mut self, now: f64) {
        let cutoff = now - self.window;
        self.hits.retain(|_, q| {
            while q.front().is_some_and(|t| *t <= cutoff) {
                q.pop_front();
            }
            !q.is_empty()
        });
        self.order.retain(|k| self.hits.contains_key(k));
        while self.hits.len() >= MAX_KEYS {
            match self.order.pop_front() {
                Some(oldest) => {
                    self.hits.remove(&oldest); // a key already cleared is simply not there
                }
                None => break,
            }
        }
    }
}

pub fn env_int(name: &str, default: usize) -> usize {
    std::env::var(name).ok().and_then(|v| v.trim().parse().ok()).unwrap_or(default)
}

/// One visitor, one key, however the address is written; None when it is no address. IPv4-mapped
/// IPv6 is the IPv4 address; a plain IPv6 address stands for its whole /64.
pub fn normalise_ip(value: &str) -> Option<String> {
    match value.trim().parse::<IpAddr>().ok()? {
        IpAddr::V4(a) => Some(a.to_string()),
        IpAddr::V6(a) => {
            if let Some(v4) = a.to_ipv4_mapped() {
                return Some(v4.to_string());
            }
            let seg = a.segments();
            Some(format!("{:x}:{:x}:{:x}:{:x}::/64", seg[0], seg[1], seg[2], seg[3]))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_the_limit_then_says_how_long_to_wait() {
        let mut l = RateLimiter::new(3, 60.0);
        for t in [0.0, 1.0, 2.0] {
            assert_eq!(l.hit_at("a", t), None);
        }
        // the oldest hit (t=0) leaves the window at t=60
        assert_eq!(l.hit_at("a", 10.0), Some(51));
        assert_eq!(l.retry_after_at("a", 10.0), Some(51));
        // another key is not affected
        assert_eq!(l.hit_at("b", 10.0), None);
    }

    #[test]
    fn the_window_slides() {
        let mut l = RateLimiter::new(2, 10.0);
        assert_eq!(l.hit_at("a", 0.0), None);
        assert_eq!(l.hit_at("a", 5.0), None);
        assert!(l.hit_at("a", 9.0).is_some());
        assert_eq!(l.hit_at("a", 10.5), None); // the hit at 0.0 is outside the last 10 seconds
        assert!(l.hit_at("a", 11.0).is_some());
    }

    #[test]
    fn clear_forgets_a_key() {
        let mut l = RateLimiter::new(1, 60.0);
        assert_eq!(l.hit_at("a", 0.0), None);
        assert!(l.hit_at("a", 1.0).is_some());
        l.clear("a");
        assert_eq!(l.hit_at("a", 2.0), None);
    }

    #[test]
    fn logging_in_and_out_again_and_again_does_not_grow_the_list_without_end() {
        let mut l = RateLimiter::new(5, 60.0);
        for i in 0..(5 * MAX_KEYS) {
            l.hit_at("a", i as f64 * 0.0001);
            l.clear("a");
        }
        assert!(l.order.len() <= 2 * MAX_KEYS + 1, "the order list has {} entries", l.order.len());
    }

    #[test]
    fn a_limit_of_zero_always_refuses() {
        assert!(RateLimiter::new(0, 60.0).hit_at("a", 0.0).is_some());
    }

    #[test]
    fn a_full_table_forgets_idle_keys_first_then_the_oldest() {
        let mut l = RateLimiter::new(5, 10.0);
        for i in 0..MAX_KEYS {
            assert_eq!(l.hit_at(&format!("k{i}"), 0.0), None);
        }
        assert_eq!(l.hits.len(), MAX_KEYS);
        // all of them are idle by t=100: a new key clears the table
        assert_eq!(l.hit_at("new", 100.0), None);
        assert_eq!(l.hits.len(), 1);
        // none idle: the oldest key is the one that goes
        let mut l = RateLimiter::new(5, 1000.0);
        for i in 0..MAX_KEYS {
            l.hit_at(&format!("k{i}"), i as f64 * 0.001);
        }
        l.hit_at("new", 20.0);
        assert!(!l.hits.contains_key("k0") && l.hits.contains_key("new") && l.hits.len() == MAX_KEYS);
    }

    #[test]
    fn addresses_are_normalised() {
        assert_eq!(normalise_ip("1.2.3.4").as_deref(), Some("1.2.3.4"));
        assert_eq!(normalise_ip("::ffff:1.2.3.4").as_deref(), Some("1.2.3.4"));
        assert_eq!(normalise_ip("2001:db8:0:1:2:3:4:5"), normalise_ip("2001:db8:0:1:ffff::1"));
        assert_eq!(normalise_ip("fe80::1%eth0"), None);
        assert_eq!(normalise_ip("not an address"), None);
    }

    #[test]
    fn a_hash_verifies_and_a_broken_one_is_just_false() {
        let h = hash_password("correct horse battery");
        assert!(verify_password("correct horse battery", &h));
        assert!(!verify_password("wrong", &h));
        assert!(!verify_password("x", "scrypt$nonsense"));
        assert!(!verify_password("x", ""));
    }
}
