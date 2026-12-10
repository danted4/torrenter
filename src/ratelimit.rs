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

use tokio::sync::Notify;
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

/// A hungry job using less than this part of its share becomes satisfied ...
const ENTER_SATISFIED: f64 = 0.6;
/// ... and stays satisfied while it uses less than this part (the gap keeps
/// a steady job from flipping between the two every tick).
const STAY_SATISFIED: f64 = 0.9;
/// A satisfied job keeps this multiple of what it uses (room to speed up).
const HEADROOM: f64 = 1.25;
/// Measured speeds are smoothed over about this long ...
const SMOOTHING_SECS: f64 = 2.0;
/// ... from samples at least this far apart (an extra rebalance in between
/// keeps the last reading instead of measuring a tiny window).
const MIN_SAMPLE_SECS: f64 = 0.4;
/// A torrent session's limiter is rebuilt at most this often (each rebuild
/// starts a fresh one-second burst), unless the user changed a limit.
pub const MIN_REBUILD_EVERY: Duration = Duration::from_secs(2);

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

/// `None` or 0 = no limit.
fn kib_to_bps(kib: Option<u32>) -> u64 {
    kib.filter(|&kib| kib > 0)
        .map(|kib| u64::from(clamp_limit_kib(kib)) * 1024)
        .unwrap_or(0)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// One job's slice of a cap between rebalances.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Slice {
    /// Bytes/s (0 = none given yet).
    pub share: u64,
    /// Its share follows its own use (it cannot use a fair share).
    pub satisfied: bool,
}

/// Splits `cap` (bytes/s) between jobs. `used[i]` is job i's smoothed speed
/// (`None` = not measured yet) and `prev[i]` its last slice. Max-min fair:
/// a job that cannot use its share is *satisfied* and keeps 1.25 × its use,
/// the hungry ones share the rest evenly. A job becomes satisfied below 60%
/// of its share and stays so until it uses 90% (hysteresis). When every job
/// is satisfied, what is left is spread over all of them, so a lone slow job
/// still holds the whole cap. Every share is at least [`FLOOR_BPS`], so many
/// jobs under a tiny cap may sum above it.
pub fn allocate(cap: u64, used: &[Option<u64>], prev: &[Slice]) -> Vec<Slice> {
    let n = used.len();
    if n == 0 {
        return Vec::new();
    }
    let demand: Vec<u64> = (0..n)
        .map(|i| {
            let last = prev.get(i).copied().unwrap_or_default();
            let threshold = if last.satisfied {
                STAY_SATISFIED
            } else {
                ENTER_SATISFIED
            };
            match used[i] {
                Some(use_bps)
                    if last.share > 0 && (use_bps as f64) < last.share as f64 * threshold =>
                {
                    ((use_bps as f64 * HEADROOM) as u64).max(FLOOR_BPS)
                }
                _ => u64::MAX,
            }
        })
        .collect();
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|&i| demand[i]);
    let mut slices = vec![Slice::default(); n];
    let mut remaining = cap;
    for (done, &i) in order.iter().enumerate() {
        let fair = remaining / (n - done) as u64;
        let share = demand[i].min(fair);
        remaining -= share;
        slices[i] = Slice {
            share,
            satisfied: demand[i] != u64::MAX && share == demand[i],
        };
    }
    let extra = remaining / n as u64;
    for slice in &mut slices {
        slice.share = (slice.share + extra).max(FLOOR_BPS);
    }
    slices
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
        let old = state.rate;
        state.rate = bps;
        if bps == 0 {
            state.tokens = 0.0;
            return;
        }
        if old > 0 && old != bps && state.tokens < 0.0 {
            // Debt keeps its remaining wait time: a chunk taken under a
            // higher rate is not paid off at a lower one for many seconds,
            // and nothing is forgiven when the rate stays the same.
            state.tokens *= bps as f64 / old as f64;
        }
        state.tokens = state.tokens.min(bps as f64);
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
    /// Bumped whenever the user changes a limit (applied at once).
    generation: AtomicU64,
    /// A share-mode torrent: counts for the upload cap.
    uploads: AtomicBool,
    /// Has held a slot once; a seeder that gave its slot back still uploads.
    started: AtomicBool,
    /// Wakes the balancer (a job just took a download slot).
    wake: Option<Arc<Notify>>,
}

impl JobRate {
    pub fn down_share(&self) -> u64 {
        self.down_share.load(Ordering::Relaxed)
    }

    pub fn up_share(&self) -> u64 {
        self.up_share.load(Ordering::Relaxed)
    }

    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Relaxed)
    }

    fn set_down(&self, bps: u64) {
        self.down_share.store(bps, Ordering::Relaxed);
        self.down.set_rate(bps);
    }

    /// The job just took a download slot: rebalance now rather than let it
    /// start on the share it had while it waited.
    pub fn nudge(&self) {
        self.started.store(true, Ordering::Relaxed);
        if let Some(wake) = &self.wake {
            wake.notify_one();
        }
    }
}

/// A smoothed speed reading for one direction of one job.
#[derive(Debug, Default)]
struct Meter {
    smoothed: Option<f64>,
    last_bytes: u64,
    last_at: Option<Instant>,
}

impl Meter {
    /// `live`: an already smoothed speed (librqbit's), used when non-zero;
    /// else the slope of `bytes` between samples.
    fn read(&mut self, now: Instant, bytes: u64, live: u64) -> Option<u64> {
        let Some(at) = self.last_at else {
            self.last_bytes = bytes;
            self.last_at = Some(now);
            return (live > 0).then_some(live);
        };
        let secs = now.duration_since(at).as_secs_f64();
        if secs >= MIN_SAMPLE_SECS {
            let sample = if live > 0 {
                live as f64
            } else {
                bytes.saturating_sub(self.last_bytes) as f64 / secs
            };
            let weight = 1.0 - (-secs / SMOOTHING_SECS).exp();
            self.smoothed = Some(match self.smoothed {
                Some(old) => old + weight * (sample - old),
                None => sample,
            });
            self.last_bytes = bytes;
            self.last_at = Some(now);
        }
        self.smoothed.map(|speed| speed as u64)
    }

    fn reset(&mut self) {
        *self = Self::default();
    }
}

struct Entry {
    id: u64,
    rate: Arc<JobRate>,
    snapshot: Arc<JobSnapshot>,
    down_meter: Meter,
    up_meter: Meter,
    down_slice: Slice,
    up_slice: Slice,
    /// Held a download slot at the last rebalance.
    had_slot: bool,
}

#[derive(Default)]
struct State {
    down_cap: u64,
    up_cap: u64,
    generation: u64,
    jobs: Vec<Entry>,
    next_id: u64,
}

/// The caps and the running jobs, shared by `Session` and its engine thread.
#[derive(Default)]
pub struct RateLimits {
    state: Mutex<State>,
    wake: Arc<Notify>,
}

impl RateLimits {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// KiB/s, `None` or 0 = no limit. Applies to running jobs at once.
    pub fn set_caps(&self, download_kib: Option<u32>, upload_kib: Option<u32>) {
        {
            let mut state = lock(&self.state);
            state.down_cap = kib_to_bps(download_kib);
            state.up_cap = kib_to_bps(upload_kib);
            state.generation += 1;
        }
        self.rebalance();
        self.wake.notify_one();
    }

    /// Something to limit: a cap is set and a job is registered.
    fn busy(&self) -> bool {
        let state = lock(&self.state);
        (state.down_cap > 0 || state.up_cap > 0) && !state.jobs.is_empty()
    }

    /// Rebalances every [`REBALANCE_EVERY`] while there is something to
    /// limit and sleeps otherwise (the default: no limits). Ends once the
    /// session has dropped its handle and nothing wakes it again.
    pub async fn run_balancer(limits: std::sync::Weak<Self>) {
        loop {
            let Some(strong) = limits.upgrade() else {
                return;
            };
            let busy = strong.busy();
            let wake = Arc::clone(&strong.wake);
            drop(strong);
            if busy {
                tokio::select! {
                    _ = tokio::time::sleep(REBALANCE_EVERY) => {}
                    _ = wake.notified() => {}
                }
            } else {
                wake.notified().await;
            }
            let Some(strong) = limits.upgrade() else {
                return;
            };
            strong.rebalance();
        }
    }

    /// Registers a job until the returned guard drops. `uploads`: a
    /// share-mode torrent.
    pub fn register(self: &Arc<Self>, snapshot: &Arc<JobSnapshot>, uploads: bool) -> RateGuard {
        let rate = Arc::new(JobRate {
            uploads: AtomicBool::new(uploads),
            wake: Some(Arc::clone(&self.wake)),
            ..JobRate::default()
        });
        snapshot.attach_rate(Arc::clone(&rate));
        let id = {
            let mut state = lock(&self.state);
            state.next_id += 1;
            let id = state.next_id;
            state.jobs.push(Entry {
                id,
                rate,
                snapshot: Arc::clone(snapshot),
                down_meter: Meter::default(),
                up_meter: Meter::default(),
                down_slice: Slice::default(),
                up_slice: Slice::default(),
                had_slot: false,
            });
            id
        };
        self.rebalance();
        self.wake.notify_one();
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

    /// Recomputes every job's shares from the caps and smoothed speeds.
    pub fn rebalance(&self) {
        let mut state = lock(&self.state);
        let now = Instant::now();
        let (down_cap, up_cap, generation) = (state.down_cap, state.up_cap, state.generation);
        let mut down_jobs = Vec::new();
        let mut up_jobs = Vec::new();
        for (index, entry) in state.jobs.iter_mut().enumerate() {
            let snapshot = &entry.snapshot;
            entry.rate.generation.store(generation, Ordering::Relaxed);
            let paused = snapshot.is_paused();
            let downloading = snapshot.holds_slot() && !paused;
            if downloading && !entry.had_slot {
                // Just took a slot (start, resume, a file ticked while
                // seeding): what it did while it waited says nothing.
                entry.down_meter.reset();
                entry.down_slice = Slice::default();
            }
            entry.had_slot = downloading;
            if downloading {
                entry.rate.started.store(true, Ordering::Relaxed);
            }
            // Torrents report librqbit's smooth live speed; HTTP and debrid
            // grow `downloaded` chunk by chunk, so theirs is its slope.
            let down = entry.down_meter.read(
                now,
                snapshot.downloaded.load(Ordering::Relaxed),
                snapshot.download_bps.load(Ordering::Relaxed),
            );
            if downloading {
                down_jobs.push((index, down));
            } else {
                entry.down_slice = Slice::default();
                entry
                    .rate
                    .set_down(if down_cap == 0 { 0 } else { FLOOR_BPS });
            }
            let up = entry.up_meter.read(
                now,
                snapshot.uploaded.load(Ordering::Relaxed),
                snapshot.upload_bps.load(Ordering::Relaxed),
            );
            let uploads = entry.rate.uploads.load(Ordering::Relaxed);
            let started = entry.rate.started.load(Ordering::Relaxed);
            if uploads && started && !paused {
                up_jobs.push((index, up));
            } else {
                // Never unlimited: librqbit unpauses before the next rebuild.
                entry.up_slice = Slice::default();
                let floor = if uploads && up_cap != 0 { FLOOR_BPS } else { 0 };
                entry.rate.up_share.store(floor, Ordering::Relaxed);
            }
        }
        let jobs = &mut state.jobs;
        let split = |cap: u64, picked: &[(usize, Option<u64>)], prev: Vec<Slice>| {
            if cap == 0 {
                return vec![Slice::default(); picked.len()];
            }
            let used: Vec<_> = picked.iter().map(|(_, used)| *used).collect();
            allocate(cap, &used, &prev)
        };
        let prev = down_jobs.iter().map(|(i, _)| jobs[*i].down_slice).collect();
        for ((index, _), slice) in down_jobs.iter().zip(split(down_cap, &down_jobs, prev)) {
            jobs[*index].down_slice = slice;
            jobs[*index].rate.set_down(slice.share);
        }
        let prev = up_jobs.iter().map(|(i, _)| jobs[*i].up_slice).collect();
        for ((index, _), slice) in up_jobs.iter().zip(split(up_cap, &up_jobs, prev)) {
            jobs[*index].up_slice = slice;
            jobs[*index]
                .rate
                .up_share
                .store(slice.share, Ordering::Relaxed);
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

/// Whether a torrent session should move from `applied` to `wanted`: on any
/// change to or from unlimited, a decrease of more than 5% (staying over the
/// cap), or an increase of more than 15%.
pub fn share_changed(applied: u64, wanted: u64) -> bool {
    if (applied == 0) != (wanted == 0) {
        return true;
    }
    if applied == 0 {
        return false;
    }
    let change = (wanted as f64 - applied as f64) / applied as f64;
    change < -0.05 || change > 0.15
}

/// What a torrent session's limiter was last set to. librqbit rebuilds its
/// limiter, with a fresh one-second burst, on every change, so small changes
/// are skipped and rebuilds are at least [`MIN_REBUILD_EVERY`] apart, except
/// right after the user changed a limit.
#[derive(Debug, Default)]
pub struct AppliedShares {
    down: u64,
    up: u64,
    generation: u64,
    at: Option<Instant>,
}

impl AppliedShares {
    /// The (download, upload) limits to set now, `Some` only for those that
    /// change (bytes/s, 0 = unlimited).
    pub fn next(&mut self, rate: &JobRate) -> (Option<u64>, Option<u64>) {
        let (down, up) = (rate.down_share(), rate.up_share());
        let now = Instant::now();
        let forced = rate.generation() != self.generation;
        let rested = self
            .at
            .is_none_or(|at| now.duration_since(at) >= MIN_REBUILD_EVERY);
        let pick = |applied: u64, wanted: u64| {
            (applied != wanted && (forced || (rested && share_changed(applied, wanted))))
                .then_some(wanted)
        };
        let change = (pick(self.down, down), pick(self.up, up));
        self.generation = rate.generation();
        if let Some(down) = change.0 {
            self.down = down;
        }
        if let Some(up) = change.1 {
            self.up = up;
        }
        if change.0.is_some() || change.1.is_some() {
            self.at = Some(now);
        }
        change
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1024 * 1024;

    fn shares(slices: &[Slice]) -> Vec<u64> {
        slices.iter().map(|slice| slice.share).collect()
    }

    fn hungry(share: u64) -> Slice {
        Slice {
            share,
            satisfied: false,
        }
    }

    #[test]
    fn allocate_splits_evenly_without_measurements() {
        let none = [Slice::default(); 3];
        assert_eq!(
            shares(&allocate(9 * MB, &[None, None, None], &none)),
            vec![3 * MB; 3]
        );
        assert_eq!(shares(&allocate(5 * MB, &[None], &none[..1])), vec![5 * MB]);
        assert!(allocate(5 * MB, &[], &[]).is_empty());
    }

    #[test]
    fn allocate_gives_a_slow_jobs_leftover_to_the_others() {
        // Job 0 uses 1 MB/s of its 5 MB/s share: it keeps 1.25 MB/s.
        let prev = [hungry(5 * MB), hungry(5 * MB)];
        let slices = allocate(10 * MB, &[Some(MB), Some(5 * MB)], &prev);
        assert_eq!(
            slices[0],
            Slice {
                share: MB * 5 / 4,
                satisfied: true
            }
        );
        assert_eq!(slices[1], hungry(10 * MB - MB * 5 / 4));
        // A job using its whole share is never cut below the even split.
        let slices = allocate(10 * MB, &[Some(5 * MB), Some(5 * MB)], &prev);
        assert_eq!(shares(&slices), vec![5 * MB, 5 * MB]);
    }

    /// Feeds `allocate` its own output: job 0 wants 1 MB/s, job 1 all it
    /// gets. The shares must settle, not flip every tick.
    #[test]
    fn allocate_settles_with_a_steady_slow_job() {
        let cap = 10 * MB;
        let mut prev = vec![Slice::default(); 2];
        let mut seen = Vec::new();
        for _ in 0..8 {
            let used = [
                (prev[0].share > 0).then(|| prev[0].share.min(MB)),
                (prev[1].share > 0).then_some(prev[1].share),
            ];
            prev = allocate(cap, &used, &prev);
            seen.push(shares(&prev));
        }
        let settled = vec![MB * 5 / 4, cap - MB * 5 / 4];
        assert!(seen[2..].iter().all(|s| *s == settled), "{seen:?}");
        // It speeds up: past 90% of its share it is hungry again and gets
        // a fair half at once.
        let slices = allocate(cap, &[Some(MB * 5 / 4), Some(cap - MB)], &prev);
        assert_eq!(shares(&slices), vec![5 * MB, 5 * MB]);
    }

    #[test]
    fn a_lone_slow_job_keeps_the_whole_cap() {
        let prev = [hungry(10 * MB)];
        let slices = allocate(10 * MB, &[Some(MB)], &prev);
        assert_eq!(slices[0].share, 10 * MB);
        assert!(slices[0].satisfied);
        assert_eq!(allocate(10 * MB, &[Some(MB)], &slices)[0].share, 10 * MB);
    }

    #[test]
    fn allocate_keeps_the_floor() {
        let slices = allocate(32 * 1024, &[None, None, None, None], &[Slice::default(); 4]);
        assert!(shares(&slices).iter().all(|&share| share == FLOOR_BPS));
        let idle = allocate(10 * MB, &[Some(0), None], &[hungry(5 * MB), hungry(5 * MB)]);
        assert_eq!(shares(&idle), vec![FLOOR_BPS, 10 * MB - FLOOR_BPS]);
    }

    #[test]
    fn torrent_limiters_skip_small_and_frequent_changes() {
        let rate = JobRate::default();
        let mut applied = AppliedShares::default();
        assert_eq!(applied.next(&rate), (None, None), "nothing to set");
        rate.down_share.store(MB, Ordering::Relaxed);
        assert_eq!(applied.next(&rate), (Some(MB), None));
        // Too soon after a rebuild, even for a big change ...
        rate.down_share.store(2 * MB, Ordering::Relaxed);
        assert_eq!(applied.next(&rate), (None, None));
        // ... unless the user changed a limit.
        rate.generation.store(1, Ordering::Relaxed);
        assert_eq!(applied.next(&rate), (Some(2 * MB), None));
        // The band: small rises skipped, decreases over 5% applied.
        assert!(!share_changed(MB, MB * 11 / 10));
        assert!(share_changed(MB, MB * 2));
        assert!(share_changed(MB, MB * 9 / 10));
        assert!(!share_changed(MB, MB * 97 / 100));
        assert!(share_changed(0, MB) && share_changed(MB, 0) && !share_changed(0, 0));
    }

    #[test]
    fn meter_smooths_and_ignores_tiny_windows() {
        let mut meter = Meter::default();
        let t0 = Instant::now();
        assert_eq!(meter.read(t0, 0, 0), None);
        assert_eq!(
            meter.read(t0 + Duration::from_millis(50), 0, 0),
            None,
            "too short"
        );
        // 1 MB in one second, then a gap with nothing: smoothed, not 0.
        let first = meter.read(t0 + Duration::from_secs(1), MB, 0).unwrap();
        assert_eq!(first, MB);
        let gap = meter.read(t0 + Duration::from_millis(1500), MB, 0).unwrap();
        assert!(gap > MB / 2, "{gap}");
        meter.reset();
        assert_eq!(meter.read(t0, 0, 7), Some(7), "a live speed counts at once");
    }

    #[test]
    fn clamp_keeps_limits_in_range() {
        assert_eq!(clamp_limit_kib(0), MIN_LIMIT_KIB);
        assert_eq!(clamp_limit_kib(2048), 2048);
        assert_eq!(clamp_limit_kib(u32::MAX), MAX_LIMIT_KIB);
        assert_eq!(kib_to_bps(None), 0);
        assert_eq!(kib_to_bps(Some(0)), 0, "0 is off");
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
        let gw = limits.register(&waiting, true);
        let share = |s: &Arc<JobSnapshot>| s.rate().unwrap().down_share();
        assert_eq!((share(&a), share(&b)), (512 * 1024, 512 * 1024));
        assert_eq!(share(&waiting), FLOOR_BPS, "no slot, no share of the cap");
        assert_eq!(a.rate().unwrap().up_share(), 512 * 1024, "not measured yet");
        assert_eq!(b.rate().unwrap().up_share(), 0, "not a share-mode torrent");
        let up = |s: &Arc<JobSnapshot>| s.rate().unwrap().up_share();
        assert_eq!(
            up(&waiting),
            FLOOR_BPS,
            "queued: no share of the upload cap"
        );
        // Pausing gives the share to the other job.
        a.toggle_pause();
        limits.rebalance();
        assert_eq!(share(&b), 1024 * 1024);
        assert_eq!(up(&a), FLOOR_BPS);
        a.toggle_pause();
        a.detach_slot();
        limits.rebalance();
        assert_eq!(up(&a), 512 * 1024, "seeding after its first slot");
        // Lifting the limits frees everyone; a dropped guard detaches.
        limits.set_caps(None, None);
        assert_eq!((share(&b), b.rate().unwrap().down.rate()), (0, 0));
        drop(gw);
        assert!(waiting.rate().is_none());
    }

    #[tokio::test]
    async fn taking_a_slot_wakes_the_balancer() {
        let slots = crate::slots::Slots::new(1);
        let limits = RateLimits::new();
        let balancer = tokio::spawn(RateLimits::run_balancer(Arc::downgrade(&limits)));
        let first = Arc::new(JobSnapshot::default());
        first.attach_slot(Arc::clone(&slots), 1);
        assert!(first.poll_slot());
        let second = Arc::new(JobSnapshot::default());
        second.attach_slot(Arc::clone(&slots), 2);
        let _g1 = limits.register(&first, false);
        let _g2 = limits.register(&second, false);
        assert!(!limits.busy(), "no cap: the balancer sleeps");
        limits.set_caps(Some(1024), None);
        assert!(limits.busy());
        assert!(!second.poll_slot());
        assert_eq!(second.rate().unwrap().down_share(), FLOOR_BPS);
        first.detach_slot();
        // Taking the slot nudges the balancer; no rebalance call here.
        assert!(second.poll_slot());
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(
            second.rate().unwrap().down_share(),
            1024 * 1024,
            "the whole cap"
        );
        balancer.abort();
    }

    #[test]
    fn a_job_that_takes_a_slot_starts_unmeasured() {
        let slots = crate::slots::Slots::new(1);
        let limits = RateLimits::new();
        limits.set_caps(Some(1024), None);
        let first = Arc::new(JobSnapshot::default());
        first.attach_slot(Arc::clone(&slots), 1);
        assert!(first.poll_slot());
        let second = Arc::new(JobSnapshot::default());
        second.attach_slot(Arc::clone(&slots), 2);
        assert!(!second.poll_slot());
        let _g1 = limits.register(&first, false);
        let _g2 = limits.register(&second, false);
        assert_eq!(second.rate().unwrap().down_share(), FLOOR_BPS);
        first.detach_slot();
        assert!(second.poll_slot());
        limits.rebalance();
        assert_eq!(second.rate().unwrap().down_share(), 1024 * 1024);
    }

    #[test]
    fn a_slot_held_between_rebalances_still_counts_for_upload() {
        let slots = crate::slots::Slots::new(1);
        let limits = RateLimits::new();
        limits.set_caps(None, Some(512));
        let seeder = Arc::new(JobSnapshot::default());
        seeder.attach_slot(Arc::clone(&slots), 1);
        let _guard = limits.register(&seeder, true);
        assert_eq!(seeder.rate().unwrap().up_share(), FLOOR_BPS);
        assert!(seeder.poll_slot());
        seeder.detach_slot();
        limits.rebalance();
        assert_eq!(seeder.rate().unwrap().up_share(), 512 * 1024);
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

    #[tokio::test]
    async fn resetting_the_same_rate_forgives_no_debt() {
        let bucket = Arc::new(Bucket::default());
        bucket.set_rate(100_000);
        let start = Instant::now();
        // One big chunk (2 s of debt) while the balancer re-sets the rate.
        let take = bucket.take(200_000);
        tokio::pin!(take);
        loop {
            tokio::select! {
                _ = &mut take => break,
                _ = tokio::time::sleep(Duration::from_millis(100)) => bucket.set_rate(100_000),
            }
        }
        let secs = start.elapsed().as_secs_f64();
        assert!(secs >= 1.9, "took {secs}s");
        // Halving the rate mid-wait keeps the wait time, not the bytes.
        let start = Instant::now();
        let waiter = {
            let bucket = Arc::clone(&bucket);
            tokio::spawn(async move { bucket.take(100_000).await })
        };
        tokio::time::sleep(Duration::from_millis(500)).await;
        bucket.set_rate(50_000);
        waiter.await.unwrap();
        let secs = start.elapsed().as_secs_f64();
        assert!((0.9..1.4).contains(&secs), "took {secs}s");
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
