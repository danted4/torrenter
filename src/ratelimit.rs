//! Speed limits: a global download cap and a global upload cap, shared
//! fairly between the jobs that are running.
//!
//! Every running job registers a [`JobRate`] for as long as its engine task
//! runs. About twice a second [`RateLimits::rebalance`] gives each job a
//! share of the cap (max-min fair: a job that cannot use its share keeps a
//! little more than it uses, the rest is split evenly between the others).
//! HTTP and debrid jobs spend their share through [`Bucket`]; torrent jobs
//! copy it into their own librqbit session's limiter (one session per job).
//!
//! Only download-slot holders count for the download cap (a paused job and a
//! seeding share job take none), and only running share-mode torrents for
//! the upload cap. The CLI and the updater never register, so they are never
//! limited.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use tokio::time::Instant;

use crate::progress::JobSnapshot;

/// Lowest limit the settings accept (KiB/s).
pub const MIN_LIMIT_KIB: u32 = 64;
/// Highest limit the settings accept (KiB/s, 1 GiB/s).
pub const MAX_LIMIT_KIB: u32 = 1_048_576;
/// No job's share goes below this (bytes/s): librqbit takes 16 KiB blocks
/// through a limiter whose burst is one second of its rate.
pub const FLOOR_BPS: u64 = 16 * 1024;
/// How often the shares are recomputed from measured speeds.
pub const REBALANCE_EVERY: Duration = Duration::from_millis(500);

/// A job using less than this part of its share is "satisfied" ...
const SATISFIED: f64 = 0.8;
/// ... and keeps this multiple of what it uses (room to speed up).
const HEADROOM: f64 = 1.25;

/// The download-limit chips every front shows after **off** (KiB/s:
/// 0.5, 1, 2, 5, 10, 25, 50 MB/s).
pub const DOWNLOAD_CHOICES_KIB: [u32; 7] = [512, 1024, 2048, 5120, 10240, 25600, 51200];
/// The upload-limit chips (0.1, 0.25, 0.5, 1, 2, 5, 10 MB/s).
pub const UPLOAD_CHOICES_KIB: [u32; 7] = [102, 256, 512, 1024, 2048, 5120, 10240];

/// A limit as its chip shows it: MB/s in the app's binary units, no unit
/// ("0.5", "0.25", "10").
pub fn limit_label(kib: u32) -> String {
    let text = format!("{:.2}", f64::from(kib) / 1024.0);
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

pub fn clamp_limit_kib(kib: u32) -> u32 {
    kib.clamp(MIN_LIMIT_KIB, MAX_LIMIT_KIB)
}

fn kib_to_bps(kib: Option<u32>) -> u64 {
    kib.map(|kib| u64::from(clamp_limit_kib(kib)) * 1024)
        .unwrap_or(0)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Splits `cap` (bytes/s) between jobs. `used[i]` is job i's measured speed
/// (`None` before the first measurement) and `prev[i]` its current share
/// (0 = none yet). Max-min fair: a job using under 80% of its share keeps
/// 1.25 × its use, the others share what is left evenly. Every share is at
/// least [`FLOOR_BPS`], so many jobs under a tiny cap may sum above it.
pub fn allocate(cap: u64, used: &[Option<u64>], prev: &[u64]) -> Vec<u64> {
    let n = used.len();
    let demand: Vec<u64> = (0..n)
        .map(|i| match (used[i], prev.get(i).copied().unwrap_or(0)) {
            (Some(use_bps), share) if share > 0 && (use_bps as f64) < share as f64 * SATISFIED => {
                ((use_bps as f64 * HEADROOM) as u64).max(FLOOR_BPS)
            }
            _ => u64::MAX,
        })
        .collect();
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|&i| demand[i]);
    let mut shares = vec![0u64; n];
    let mut remaining = cap;
    for (done, &i) in order.iter().enumerate() {
        let left = (n - done) as u64;
        let fair = remaining / left;
        let share = demand[i].min(fair);
        remaining -= share;
        shares[i] = share.max(FLOOR_BPS);
    }
    shares
}

#[derive(Debug)]
struct BucketState {
    /// Bytes/s; 0 = unlimited.
    rate: u64,
    /// May go negative: a chunk is taken whole, then paid off by waiting.
    tokens: f64,
    last: Instant,
}

/// An async token bucket with a live rate and a one-second burst.
#[derive(Debug)]
pub struct Bucket {
    state: Mutex<BucketState>,
}

impl Default for Bucket {
    fn default() -> Self {
        Self {
            state: Mutex::new(BucketState {
                rate: 0,
                tokens: 0.0,
                last: Instant::now(),
            }),
        }
    }
}

impl Bucket {
    pub fn rate(&self) -> u64 {
        lock(&self.state).rate
    }

    /// Takes effect within a quarter second, also for a caller waiting now.
    pub fn set_rate(&self, bps: u64) {
        let mut state = lock(&self.state);
        Self::refill(&mut state);
        state.rate = bps;
        if bps == 0 {
            state.tokens = 0.0;
        } else {
            state.tokens = state.tokens.min(bps as f64);
        }
    }

    fn refill(state: &mut BucketState) {
        let now = Instant::now();
        let elapsed = now.duration_since(state.last).as_secs_f64();
        state.last = now;
        if state.rate > 0 {
            state.tokens = (state.tokens + elapsed * state.rate as f64).min(state.rate as f64);
        }
    }

    /// Spends `bytes`, then waits until the bucket is out of debt.
    pub async fn take(&self, bytes: u64) {
        {
            let mut state = lock(&self.state);
            Self::refill(&mut state);
            if state.rate == 0 {
                return;
            }
            state.tokens -= bytes as f64;
        }
        loop {
            let wait = {
                let mut state = lock(&self.state);
                Self::refill(&mut state);
                if state.rate == 0 || state.tokens >= 0.0 {
                    return;
                }
                -state.tokens / state.rate as f64
            };
            tokio::time::sleep(Duration::from_secs_f64(wait.min(0.25))).await;
        }
    }
}

/// One running job's place in the limits.
#[derive(Debug, Default)]
pub struct JobRate {
    /// HTTP and debrid bodies wait here.
    pub down: Bucket,
    /// Torrent jobs: the shares (bytes/s, 0 = unlimited) their librqbit
    /// session should apply.
    down_share: AtomicU64,
    up_share: AtomicU64,
    /// A share-mode torrent: counts for the upload cap.
    uploads: AtomicBool,
}

impl JobRate {
    pub fn down_share(&self) -> u64 {
        self.down_share.load(Ordering::Relaxed)
    }

    pub fn up_share(&self) -> u64 {
        self.up_share.load(Ordering::Relaxed)
    }

    fn set_down(&self, bps: u64) {
        self.down_share.store(bps, Ordering::Relaxed);
        self.down.set_rate(bps);
    }
}

struct Entry {
    id: u64,
    rate: Arc<JobRate>,
    snapshot: Arc<JobSnapshot>,
    /// Last `downloaded` seen and when, for jobs without a live speed.
    last_bytes: u64,
    last_at: Option<Instant>,
}

#[derive(Default)]
struct State {
    down_cap: u64,
    up_cap: u64,
    jobs: Vec<Entry>,
    next_id: u64,
}

/// The caps and the running jobs, shared by `Session` and its engine thread.
#[derive(Default)]
pub struct RateLimits {
    state: Mutex<State>,
}

impl RateLimits {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// KiB/s, `None` = no limit. Applies to running jobs at once.
    pub fn set_caps(&self, download_kib: Option<u32>, upload_kib: Option<u32>) {
        {
            let mut state = lock(&self.state);
            state.down_cap = kib_to_bps(download_kib);
            state.up_cap = kib_to_bps(upload_kib);
        }
        self.rebalance();
    }

    /// (download, upload) caps in bytes/s, 0 = none.
    pub fn caps(&self) -> (u64, u64) {
        let state = lock(&self.state);
        (state.down_cap, state.up_cap)
    }

    /// Registers a job until the returned guard drops. `uploads`: a
    /// share-mode torrent.
    pub fn register(self: &Arc<Self>, snapshot: &Arc<JobSnapshot>, uploads: bool) -> RateGuard {
        let rate = Arc::new(JobRate::default());
        rate.uploads.store(uploads, Ordering::Relaxed);
        snapshot.attach_rate(Arc::clone(&rate));
        let id = {
            let mut state = lock(&self.state);
            state.next_id += 1;
            let id = state.next_id;
            state.jobs.push(Entry {
                id,
                rate,
                snapshot: Arc::clone(snapshot),
                last_bytes: 0,
                last_at: None,
            });
            id
        };
        self.rebalance();
        RateGuard {
            limits: Arc::clone(self),
            id,
        }
    }

    fn unregister(&self, id: u64) {
        let removed = {
            let mut state = lock(&self.state);
            let at = state.jobs.iter().position(|entry| entry.id == id);
            at.map(|at| state.jobs.remove(at))
        };
        if let Some(entry) = removed {
            entry.snapshot.detach_rate();
            self.rebalance();
        }
    }

    /// Recomputes every job's shares from the caps and measured speeds.
    pub fn rebalance(&self) {
        let mut state = lock(&self.state);
        let now = Instant::now();
        let (down_cap, up_cap) = (state.down_cap, state.up_cap);
        let mut down_jobs = Vec::new();
        let mut up_jobs = Vec::new();
        for (index, entry) in state.jobs.iter_mut().enumerate() {
            let snapshot = &entry.snapshot;
            let bytes = snapshot.downloaded.load(Ordering::Relaxed);
            // Torrents report librqbit's smooth live speed; HTTP and debrid
            // grow `downloaded` byte by byte, so their rate is its slope.
            let live = snapshot.download_bps.load(Ordering::Relaxed);
            let measured = match entry.last_at {
                _ if live > 0 => Some(live),
                Some(at) => {
                    let secs = now.duration_since(at).as_secs_f64();
                    (secs > 0.05)
                        .then(|| (bytes.saturating_sub(entry.last_bytes) as f64 / secs) as u64)
                }
                None => None,
            };
            if measured.is_some() || entry.last_at.is_none() {
                entry.last_bytes = bytes;
                entry.last_at = Some(now);
            }
            let paused = snapshot.is_paused();
            if snapshot.holds_slot() && !paused {
                down_jobs.push((index, measured));
            } else {
                entry
                    .rate
                    .set_down(if down_cap == 0 { 0 } else { FLOOR_BPS });
            }
            if entry.rate.uploads.load(Ordering::Relaxed) && !paused {
                let up = snapshot.upload_bps.load(Ordering::Relaxed);
                up_jobs.push((index, Some(up)));
            } else {
                entry.rate.up_share.store(0, Ordering::Relaxed);
            }
        }
        let shares = |cap: u64, jobs: &[(usize, Option<u64>)], prev: &dyn Fn(usize) -> u64| {
            if cap == 0 {
                return vec![0; jobs.len()];
            }
            let used: Vec<_> = jobs.iter().map(|(_, used)| *used).collect();
            let prev: Vec<_> = jobs.iter().map(|(index, _)| prev(*index)).collect();
            allocate(cap, &used, &prev)
        };
        let jobs = &state.jobs;
        let down = shares(down_cap, &down_jobs, &|i| jobs[i].rate.down_share());
        let up = shares(up_cap, &up_jobs, &|i| jobs[i].rate.up_share());
        for ((index, _), share) in down_jobs.iter().zip(down) {
            jobs[*index].rate.set_down(share);
        }
        for ((index, _), share) in up_jobs.iter().zip(up) {
            jobs[*index].rate.up_share.store(share, Ordering::Relaxed);
        }
    }
}

/// Unregisters its job when dropped (however the engine task ends).
pub struct RateGuard {
    limits: Arc<RateLimits>,
    id: u64,
}

impl Drop for RateGuard {
    fn drop(&mut self) {
        self.limits.unregister(self.id);
    }
}

/// Whether a torrent session should move to a new share: only on a change of
/// more than 15% (or to or from unlimited). librqbit builds a new limiter,
/// with a fresh one-second burst, on every change.
pub fn share_changed(applied: u64, wanted: u64) -> bool {
    if (applied == 0) != (wanted == 0) {
        return true;
    }
    if applied == 0 {
        return false;
    }
    let diff = applied.abs_diff(wanted) as f64;
    diff / applied as f64 > 0.15
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1024 * 1024;

    #[test]
    fn allocate_splits_evenly_without_measurements() {
        assert_eq!(
            allocate(9 * MB, &[None, None, None], &[0, 0, 0]),
            vec![3 * MB; 3]
        );
        assert_eq!(allocate(5 * MB, &[None], &[0]), vec![5 * MB]);
    }

    #[test]
    fn allocate_gives_a_slow_jobs_leftover_to_the_others() {
        // Job 0 uses 1 MB/s of its 5 MB/s share: it keeps 1.25 MB/s.
        let shares = allocate(10 * MB, &[Some(MB), Some(5 * MB)], &[5 * MB, 5 * MB]);
        assert_eq!(shares[0], MB * 5 / 4);
        assert_eq!(shares[1], 10 * MB - MB * 5 / 4);
        // A job using its whole share is never cut below the even split.
        let shares = allocate(10 * MB, &[Some(5 * MB), Some(5 * MB)], &[5 * MB, 5 * MB]);
        assert_eq!(shares, vec![5 * MB, 5 * MB]);
    }

    #[test]
    fn allocate_keeps_the_floor() {
        let shares = allocate(32 * 1024, &[None, None, None, None], &[0; 4]);
        assert!(shares.iter().all(|&share| share == FLOOR_BPS));
        let idle = allocate(10 * MB, &[Some(0), None], &[5 * MB, 5 * MB]);
        assert_eq!(idle[0], FLOOR_BPS);
        assert_eq!(idle[1], 10 * MB - FLOOR_BPS);
    }

    #[test]
    fn clamp_keeps_limits_in_range() {
        assert_eq!(clamp_limit_kib(0), MIN_LIMIT_KIB);
        assert_eq!(clamp_limit_kib(2048), 2048);
        assert_eq!(clamp_limit_kib(u32::MAX), MAX_LIMIT_KIB);
        assert_eq!(kib_to_bps(None), 0);
        assert_eq!(kib_to_bps(Some(1024)), MB);
    }

    #[test]
    fn running_jobs_share_the_cap_and_others_do_not_count() {
        let slots = crate::slots::Slots::new(2);
        let limits = RateLimits::new();
        limits.set_caps(Some(1024), Some(512));
        let job = |rank| {
            let snapshot = Arc::new(JobSnapshot::default());
            snapshot.attach_slot(Arc::clone(&slots), rank);
            snapshot
        };
        let (a, b, waiting) = (job(1), job(2), job(3));
        assert!(a.poll_slot() && b.poll_slot() && !waiting.poll_slot());
        let _ga = limits.register(&a, true);
        assert_eq!(
            a.rate().unwrap().up_share(),
            512 * 1024,
            "the only uploader"
        );
        let _gb = limits.register(&b, false);
        let gw = limits.register(&waiting, false);
        let share = |s: &Arc<JobSnapshot>| s.rate().unwrap().down_share();
        assert_eq!((share(&a), share(&b)), (512 * 1024, 512 * 1024));
        assert_eq!(share(&waiting), FLOOR_BPS, "no slot, no share of the cap");
        // Uploading nothing at all, it keeps only the floor until it does.
        assert_eq!(a.rate().unwrap().up_share(), FLOOR_BPS);
        assert_eq!(b.rate().unwrap().up_share(), 0, "not a share-mode torrent");
        // Pausing gives the share to the other job.
        a.toggle_pause();
        limits.rebalance();
        assert_eq!(share(&b), 1024 * 1024);
        // Lifting the limits frees everyone; a dropped guard detaches.
        limits.set_caps(None, None);
        assert_eq!((share(&b), b.rate().unwrap().down.rate()), (0, 0));
        drop(gw);
        assert!(waiting.rate().is_none());
    }

    #[test]
    fn chip_labels_read_as_mb_per_second() {
        let labels = |choices: &[u32]| {
            choices
                .iter()
                .map(|&kib| limit_label(kib))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            labels(&DOWNLOAD_CHOICES_KIB),
            ["0.5", "1", "2", "5", "10", "25", "50"]
        );
        assert_eq!(
            labels(&UPLOAD_CHOICES_KIB),
            ["0.1", "0.25", "0.5", "1", "2", "5", "10"]
        );
        assert!(DOWNLOAD_CHOICES_KIB
            .iter()
            .chain(&UPLOAD_CHOICES_KIB)
            .all(|&kib| clamp_limit_kib(kib) == kib));
    }

    #[test]
    fn share_changes_need_a_real_difference() {
        assert!(share_changed(0, MB));
        assert!(share_changed(MB, 0));
        assert!(!share_changed(0, 0));
        assert!(!share_changed(MB, MB * 11 / 10));
        assert!(share_changed(MB, MB * 2));
    }

    #[tokio::test]
    async fn bucket_holds_the_rate() {
        let bucket = Bucket::default();
        bucket.set_rate(1_000_000);
        let start = Instant::now();
        // A new rate starts with no burst: 300 kB at 1 MB/s is 0.3 s.
        for _ in 0..30 {
            bucket.take(10_000).await;
        }
        let secs = start.elapsed().as_secs_f64();
        assert!((0.28..0.8).contains(&secs), "took {secs}s");
    }

    #[tokio::test]
    async fn bucket_takes_a_chunk_larger_than_its_burst_and_follows_rate_changes() {
        let bucket = Arc::new(Bucket::default());
        bucket.set_rate(100_000);
        let start = Instant::now();
        bucket.take(50_000).await;
        let secs = start.elapsed().as_secs_f64();
        assert!((0.48..1.0).contains(&secs), "took {secs}s");
        // Lifting the limit frees a waiting caller within a quarter second.
        let waiter = {
            let bucket = Arc::clone(&bucket);
            tokio::spawn(async move { bucket.take(1_000_000).await })
        };
        tokio::time::sleep(Duration::from_millis(50)).await;
        bucket.set_rate(0);
        let start = Instant::now();
        waiter.await.unwrap();
        assert!(start.elapsed() <= Duration::from_millis(400));
    }

    #[test]
    fn unlimited_bucket_never_waits() {
        let bucket = Bucket::default();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        runtime.block_on(bucket.take(u64::MAX / 2));
        assert_eq!(bucket.rate(), 0);
    }
}
