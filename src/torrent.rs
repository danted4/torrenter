use std::collections::HashSet;
use std::io::ErrorKind;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use librqbit::{
    AddTorrent, AddTorrentOptions, DhtSessionConfig, ListenerOptions, Session, SessionOptions,
    TorrentStatsState,
};

use crate::progress::{
    check_stop, is_stopped, output_lock, watch_cli_controls, JobSnapshot, ProgressHandle,
    CONNECTING_TO_PEERS, FETCHING_METADATA, QUEUED,
};
use crate::validate::is_valid_magnet_url;

/// Called once with a magnet's rebuilt `.torrent` bytes when its metadata
/// arrives, so the session can keep a copy.
pub type OnMetadata = Box<dyn FnOnce(Vec<u8>) + Send>;

/// Locks on the normalised hash so base32 and hex spellings of one torrent share it.
pub(crate) fn magnet_folder_lock(hash: &str) -> Arc<tokio::sync::Mutex<()>> {
    output_lock(&format!("magnet:{}", normalize_info_hash(hash)))
}

/// The info hash as written in the magnet (lowercased). Folder names derive from
/// this spelling, so it must stay stable for existing downloads.
pub fn magnet_info_hash(magnet_uri: &str) -> Option<String> {
    magnet_uri.split(['?', '&']).find_map(|part| {
        let value = part.strip_prefix("xt=")?;
        let hash = value.rsplit(':').next()?;
        let trimmed = hash.trim();
        if trimmed.len() == 32 || trimmed.len() == 40 {
            Some(trimmed.to_ascii_lowercase())
        } else {
            None
        }
    })
}

/// 40-char lowercase hex identity of the torrent: use for comparisons, locks and
/// debrid cache checks, never for folder names.
pub fn magnet_info_hash_hex(magnet_uri: &str) -> Option<String> {
    magnet_info_hash(magnet_uri).map(|hash| normalize_info_hash(&hash))
}

/// Base32 (32 chars, RFC 4648) becomes hex; anything else is lowercased as-is.
pub(crate) fn normalize_info_hash(hash: &str) -> String {
    let lower = hash.trim().to_ascii_lowercase();
    if lower.len() != 32 {
        return lower;
    }
    let mut bits: u64 = 0;
    let mut nbits = 0u32;
    let mut out = String::with_capacity(40);
    for ch in lower.bytes() {
        let value = match ch {
            b'a'..=b'z' => ch - b'a',
            b'2'..=b'7' => ch - b'2' + 26,
            _ => return lower,
        };
        bits = (bits << 5) | u64::from(value);
        nbits += 5;
        while nbits >= 8 {
            nbits -= 8;
            out.push_str(&format!("{:02x}", (bits >> nbits) & 0xff));
        }
    }
    out
}

/// The magnet's `dn`, decoded the way browsers and trackers write it: `+` is
/// a space (form encoding) and `%2B` a real plus.
pub fn magnet_display_name(magnet_uri: &str) -> Option<String> {
    dn_values(magnet_uri).find_map(|value| decode_dn(&value.replace('+', " ")))
}

/// The `dn` as builds before 3.10.5 decoded it (`+` kept). Folders those
/// builds made keep that spelling, so restore and restart still find them.
fn legacy_display_name(magnet_uri: &str) -> Option<String> {
    dn_values(magnet_uri).find_map(decode_dn)
}

/// Every `dn=` value in order; the first that decodes to a name wins.
fn dn_values(magnet_uri: &str) -> impl Iterator<Item = &str> {
    magnet_uri
        .split(['?', '&'])
        .filter_map(|part| part.strip_prefix("dn="))
}

fn decode_dn(value: &str) -> Option<String> {
    let decoded = percent_encoding::percent_decode_str(value)
        .decode_utf8()
        .ok()?
        .into_owned();
    let trimmed = decoded.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

const HASH_MARKER: &str = ".torrenter-hash";
const FOLDER_NAME_MAX: usize = 80;

fn sanitize_folder_name(name: &str) -> Option<String> {
    let cleaned: String = name
        .chars()
        .map(|ch| {
            if ch.is_whitespace() {
                '_'
            } else {
                match ch {
                    '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' | '\0' => '_',
                    ch if ch.is_control() => '_',
                    ch => ch,
                }
            }
        })
        .collect();
    let trimmed = cleaned
        .trim_matches(|ch: char| ch == '_' || ch == '.' || ch.is_whitespace())
        .chars()
        .take(FOLDER_NAME_MAX)
        .collect::<String>()
        .trim_end_matches('_')
        .to_string();
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        return None;
    }
    let reserved = matches!(
        trimmed.to_ascii_uppercase().as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "LPT1"
            | "LPT2"
            | "LPT3"
    );
    if reserved {
        None
    } else {
        Some(trimmed)
    }
}

fn short_hash(hash: &str) -> &str {
    let len = hash.len().min(8);
    &hash[..len]
}

fn folder_marker(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path.join(HASH_MARKER)).ok()?;
    let value = String::from_utf8(bytes).ok()?;
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_ascii_lowercase())
    }
}

fn write_folder_marker(path: &Path, hash: &str) -> Result<()> {
    std::fs::write(path.join(HASH_MARKER), hash)
        .with_context(|| format!("failed to mark download folder {}", path.display()))
}

fn folder_belongs_to(path: &Path, hash: &str) -> bool {
    path.is_dir()
        && folder_marker(path)
            .is_some_and(|marker| normalize_info_hash(&marker) == normalize_info_hash(hash))
}

fn folder_candidates(base: &str, hash: &str) -> Vec<String> {
    let mut candidates = vec![base.to_string()];
    if base != hash {
        candidates.push(format!("{base}_{}", short_hash(hash)));
        candidates.push(format!("{base}_{hash}"));
    }
    candidates.push(hash.to_string());
    candidates.dedup();
    candidates
}

fn magnet_folder_base(magnet_uri: &str) -> Option<(String, String)> {
    let hash = magnet_info_hash(magnet_uri)?;
    let base = magnet_display_name(magnet_uri)
        .and_then(|name| sanitize_folder_name(&name))
        .unwrap_or_else(|| hash.clone());
    Some((base, hash))
}

/// Every folder name this magnet may already own, current spelling first,
/// then the pre-3.10.5 one (`Big+Buck+Bunny`) when it differs.
fn owned_folder_candidates(magnet_uri: &str, base: &str, hash: &str) -> Vec<String> {
    let mut names = folder_candidates(base, hash);
    if let Some(legacy) = legacy_display_name(magnet_uri)
        .and_then(|name| sanitize_folder_name(&name))
        .filter(|legacy| legacy != base)
    {
        for name in folder_candidates(&legacy, hash) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    names
}

pub fn magnet_payload_present(dest: &Path, magnet_uri: &str) -> bool {
    let Some(name) = magnet_sub_folder(dest, magnet_uri) else {
        return false;
    };
    folder_has_payload(&dest.join(name))
}

fn folder_has_payload(root: &Path) -> bool {
    const MAX_DIRS: usize = 256;
    const MAX_ENTRIES: usize = 4096;
    let mut pending = vec![root.to_path_buf()];
    let mut dirs = 0usize;
    let mut entries = 0usize;
    while let Some(dir) = pending.pop() {
        dirs += 1;
        if dirs > MAX_DIRS {
            return false;
        }
        let Ok(read) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in read.flatten() {
            entries += 1;
            if entries > MAX_ENTRIES {
                return false;
            }
            if entry.file_name() == HASH_MARKER {
                continue;
            }
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_file() {
                return true;
            }
            if file_type.is_dir() {
                pending.push(entry.path());
            }
        }
    }
    false
}

pub fn magnet_sub_folder(dest: &Path, magnet_uri: &str) -> Option<String> {
    let (base, hash) = magnet_folder_base(magnet_uri)?;
    owned_folder_candidates(magnet_uri, &base, &hash)
        .into_iter()
        .find(|name| folder_belongs_to(&dest.join(name), &hash))
}

pub fn claim_magnet_sub_folder(dest: &Path, magnet_uri: &str) -> Result<String> {
    let (base, hash) = magnet_folder_base(magnet_uri).context("magnet has no info hash")?;
    std::fs::create_dir_all(dest)
        .with_context(|| format!("failed to create download folder {}", dest.display()))?;
    if let Some(owned) = magnet_sub_folder(dest, magnet_uri) {
        return Ok(owned);
    }
    for name in folder_candidates(&base, &hash) {
        let path = dest.join(&name);
        if folder_belongs_to(&path, &hash) {
            return Ok(name);
        }
        match std::fs::create_dir(&path) {
            Ok(()) => {
                write_folder_marker(&path, &hash)?;
                return Ok(name);
            }
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                if folder_belongs_to(&path, &hash) {
                    return Ok(name);
                }
            }
            Err(error) => {
                return Err(error).with_context(|| {
                    format!("failed to create torrent folder {}", path.display())
                });
            }
        }
    }
    bail!(
        "could not reserve a torrent folder under {}",
        dest.display()
    );
}

/// `torrent`: the `.torrent` bytes the magnet was built from, when there is a
/// copy (`torrent_file`); the engine then starts from them with no metadata
/// wait. `None` fetches the metadata from the swarm as for any magnet.
pub async fn start_download(
    magnet_uri: &str,
    torrent: Option<Vec<u8>>,
    seed: bool,
    dest: PathBuf,
) -> Result<()> {
    start_download_with(magnet_uri, torrent, ProgressHandle::cli(1), seed, dest).await
}

/// `on_metadata`: see [`OnMetadata`] (only called when `torrent` is `None`).
pub async fn start_download_reported(
    magnet_uri: &str,
    torrent: Option<Vec<u8>>,
    snapshot: Arc<JobSnapshot>,
    seed: bool,
    dest: PathBuf,
    on_metadata: Option<OnMetadata>,
) -> Result<()> {
    start_download_inner(
        magnet_uri,
        torrent,
        ProgressHandle::gui(1, snapshot),
        seed,
        dest,
        on_metadata,
    )
    .await
}

pub async fn start_download_with(
    magnet_uri: &str,
    torrent: Option<Vec<u8>>,
    progress: ProgressHandle,
    seed: bool,
    dest: PathBuf,
) -> Result<()> {
    start_download_inner(magnet_uri, torrent, progress, seed, dest, None).await
}

async fn start_download_inner(
    magnet_uri: &str,
    torrent: Option<Vec<u8>>,
    progress: ProgressHandle,
    seed: bool,
    dest: PathBuf,
    on_metadata: Option<OnMetadata>,
) -> Result<()> {
    if !is_valid_magnet_url(magnet_uri) {
        bail!("Invalid magnet URL!");
    }

    if let Some(name) = magnet_display_name(magnet_uri) {
        progress.set_title(name);
    }
    let info_hash = magnet_info_hash(magnet_uri).context("magnet has no info hash")?;
    let folder_lock = magnet_folder_lock(&info_hash);
    let _folder = folder_lock.lock().await;
    // First the swarm sends the torrent's info (name, files, sizes): nothing
    // to verify or download until it arrives. A .torrent already has it.
    if torrent.is_none() && !progress.is_paused() {
        progress.set_status(FETCHING_METADATA);
        progress.set_message("Fetching torrent metadata from peers...");
    }

    // Compilation torrents open many files at once; macOS defaults are often 256.
    let _ = librqbit::try_increase_nofile_limit();

    let sub_folder = claim_magnet_sub_folder(&dest, magnet_uri)?;
    let session = Session::new_with_opts(
        dest.clone(),
        SessionOptions {
            dht: Some(DhtSessionConfig {
                persistence: None,
                ..Default::default()
            }),
            persistence: None,
            listen: seed.then(share_listen),
            disable_upload: !seed,
            ..Default::default()
        },
    )
    .await
    .context("failed to start torrent session")?;

    let on_metadata = on_metadata.filter(|_| torrent.is_none());
    let result = run_torrent(
        &session,
        magnet_uri,
        torrent,
        progress,
        seed,
        sub_folder,
        on_metadata,
    )
    .await;
    session.stop().await;
    result
}

fn share_listen() -> ListenerOptions {
    ListenerOptions {
        listen_addr: SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)),
        enable_upnp_port_forwarding: true,
        ..Default::default()
    }
}

fn live_peers_and_upload(stats: &librqbit::TorrentStats, session: &Session) -> (u64, u64, f64) {
    let session_stats = session.stats_snapshot();
    let peers = stats
        .live
        .as_ref()
        .map(|live| live.snapshot.peer_stats.live as u64)
        .unwrap_or(0);
    let torrent_uploaded = stats
        .live
        .as_ref()
        .map(|live| live.snapshot.uploaded_bytes.max(stats.uploaded_bytes))
        .unwrap_or(stats.uploaded_bytes);
    let uploaded = torrent_uploaded.max(session_stats.counters.uploaded_bytes);
    let torrent_up = stats
        .live
        .as_ref()
        .map(|live| live.upload_speed.as_bytes() as f64)
        .unwrap_or(0.0);
    let up_speed = torrent_up.max(session_stats.upload_speed.as_bytes() as f64);
    (peers, uploaded, up_speed)
}

fn apply_live_stats(progress: &ProgressHandle, stats: &librqbit::TorrentStats, session: &Session) {
    let (peers, uploaded, up_speed) = live_peers_and_upload(stats, session);
    progress.set_uploaded(uploaded);
    progress.set_upload_bps(up_speed);
    // librqbit's estimator over raw bytes received: smooth, unlike the
    // verified-piece progress (0 when the torrent is not live).
    let down_speed = stats
        .live
        .as_ref()
        .map(|live| live.download_speed.as_bytes() as f64)
        .unwrap_or(0.0);
    progress.set_download_bps(down_speed);
    if let Some(snapshot) = progress.snapshot() {
        snapshot
            .peers
            .store(peers, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Copies the job's speed-limit shares into its own librqbit session (one
/// session per job); `AppliedShares` skips small and too-frequent changes.
fn apply_rate_shares(
    progress: &ProgressHandle,
    session: &Session,
    applied: &mut crate::ratelimit::AppliedShares,
) {
    let Some(rate) = progress.snapshot().and_then(|snapshot| snapshot.rate()) else {
        return;
    };
    let to_limit = |bps: u64| std::num::NonZeroU32::new(bps.min(u64::from(u32::MAX)) as u32);
    let (down, up) = applied.next(&rate);
    if let Some(down) = down {
        session.ratelimits.set_download_bps(to_limit(down));
    }
    if let Some(up) = up {
        session.ratelimits.set_upload_bps(to_limit(up));
    }
}

async fn run_torrent(
    session: &std::sync::Arc<Session>,
    magnet_uri: &str,
    torrent: Option<Vec<u8>>,
    progress: ProgressHandle,
    seed: bool,
    sub_folder: String,
    mut on_metadata: Option<OnMetadata>,
) -> Result<()> {
    // The selection to start with; later changes arrive through the snapshot.
    let (mut applied, only_files) = match progress.snapshot() {
        Some(snapshot) => {
            let files = snapshot.files();
            (files.generation, files.only().cloned())
        }
        None => (0, None),
    };
    // The speed limit is in place before any peer sends a byte (a new
    // librqbit session starts unlimited).
    let mut applied_limits = crate::ratelimit::AppliedShares::default();
    apply_rate_shares(&progress, session, &mut applied_limits);
    let add = match torrent {
        Some(bytes) => AddTorrent::from_bytes(bytes),
        None => AddTorrent::from_url(magnet_uri),
    };
    let adding = session.add_torrent(
        add,
        Some(AddTorrentOptions {
            overwrite: true,
            sub_folder: Some(sub_folder),
            only_files,
            ..Default::default()
        }),
    );
    tokio::pin!(adding);
    // A magnet waits here for its metadata. Meanwhile a pause gives the
    // download slot back, a resume takes its turn for one again (librqbit
    // keeps fetching either way; the tick below pauses it until it has one)
    // and a stop ends it.
    let added = loop {
        tokio::select! {
            added = &mut adding => break added,
            _ = tokio::time::sleep(Duration::from_millis(200)) => {
                if let Some(snapshot) = progress.snapshot() {
                    if snapshot.should_stop() {
                        snapshot.mark_stopped();
                        progress.finish_and_clear();
                        return Ok(());
                    }
                    if snapshot.is_paused() {
                        snapshot.release_slot();
                    } else {
                        snapshot.poll_slot();
                    }
                }
            }
        }
    };
    let handle = added
        .context("failed to add magnet")?
        .into_handle()
        .context("torrent was added in list-only mode")?;

    if let Some(name) = handle.name() {
        progress.set_title(name);
    }

    if !progress.is_paused() {
        progress.set_status("verifying");
    }

    if progress.announce() {
        println!("\nTorrent is downloading...\n");
        if let Some(snapshot) = progress.snapshot() {
            let title = snapshot.title();
            if !title.is_empty() {
                println!("{title}\n");
            }
        }
        println!("Progress\n");
        println!("[1] pause/resume   [2] stop\n");
    }
    progress.set_message("0");

    let mut engine_paused = false;
    let mut got_data = false;
    if progress.is_paused() {
        session
            .pause(&handle)
            .await
            .context("failed to pause torrent")?;
        engine_paused = true;
    }

    let controls = async {
        if progress.announce() {
            if let Some(snapshot) = progress.snapshot() {
                watch_cli_controls(Arc::clone(snapshot)).await;
            } else {
                std::future::pending::<()>().await;
            }
        } else {
            std::future::pending::<()>().await;
        }
    };
    tokio::pin!(controls);

    // Completion is read from the stats every tick (librqbit's completion
    // future only wakes on a finished piece, so unticking the last missing
    // file would never wake it).
    let mut download_done = false;
    let mut seed_announced = false;
    // Speed-limit shares last given to this job's librqbit session.
    // "2" ends the controls future; never poll it again after that.
    let mut controls_done = false;
    loop {
        tokio::select! {
            _ = &mut controls, if !controls_done => {
                controls_done = true;
                if let Some(snapshot) = progress.snapshot() {
                    snapshot.request_stop();
                }
            }
            _ = tokio::time::sleep(Duration::from_millis(200)) => {
                if let Err(error) = check_stop(progress.snapshot().map(Arc::as_ref)) {
                    if is_stopped(&error) {
                        if let Some(snapshot) = progress.snapshot() {
                            snapshot.mark_stopped();
                        }
                        let _ = session.pause(&handle).await;
                        progress.finish_and_clear();
                        if progress.announce() {
                            println!("\nTorrent download stopped.");
                        }
                        return Ok(());
                    }
                    return Err(error);
                }
                if let Some(name) = handle.name() {
                    progress.set_title(name);
                }
                let want_pause = progress.is_paused();
                // Paused or seeding: no download slot. Downloading again
                // (resumed, or a file ticked while seeding): wait for one,
                // with librqbit paused meanwhile.
                let slot_ok = match progress.snapshot() {
                    Some(snapshot) if want_pause || download_done => {
                        snapshot.release_slot();
                        true
                    }
                    Some(snapshot) => snapshot.poll_slot(),
                    None => true,
                };
                let run = !want_pause && slot_ok;
                if run == engine_paused {
                    if run {
                        session.unpause(&handle).await.context("failed to resume torrent")?;
                    } else {
                        session.pause(&handle).await.context("failed to pause torrent")?;
                    }
                    engine_paused = !run;
                }
                let waiting_for_slot = !want_pause && !slot_ok;
                let stats = handle.stats();
                if let Some(error) = stats.error {
                    progress.finish_and_clear();
                    bail!("{error}");
                }
                apply_live_stats(&progress, &stats, session);
                apply_rate_shares(&progress, session, &mut applied_limits);
                let initializing = matches!(stats.state, TorrentStatsState::Initializing { .. });
                let settled = matches!(stats.state, TorrentStatsState::Live | TorrentStatsState::Paused);
                let mut applied_now = false;
                if let Some(snapshot) = progress.snapshot() {
                    sync_files(snapshot, &handle, &stats, &mut on_metadata);
                    let wanted = {
                        let files = snapshot.files();
                        (files.generation != applied).then(|| (files.generation, files.only().cloned()))
                    };
                    if let Some((generation, only)) = wanted.filter(|_| !initializing) {
                        let set: HashSet<usize> = match only {
                            Some(only) => only.into_iter().collect(),
                            None => (0..handle.with_metadata(|m| m.file_infos.len()).unwrap_or(0)).collect(),
                        };
                        // Refused while librqbit is still checking: tried again next tick.
                        if session.update_only_files(&handle, &set).await.is_ok() {
                            applied = generation;
                            applied_now = true;
                        }
                    }
                }
                let finished_now = selection_finished(
                    stats.finished,
                    settled,
                    applied,
                    generation_of(&progress),
                    applied_now,
                );
                let total = stats.total_bytes.max(1);
                if finished_now && !want_pause && !seed {
                    // Finish under the files lock: a tick that lands now
                    // either is seen here or finds the job done and reopens it.
                    let finished = match progress.snapshot() {
                        Some(snapshot) => {
                            let files = snapshot.files();
                            if files.generation == applied {
                                progress.set_length(total);
                                progress.set_position(total);
                                progress.finish();
                                true
                            } else {
                                false
                            }
                        }
                        None => {
                            progress.set_length(total);
                            progress.set_position(total);
                            progress.finish();
                            true
                        }
                    };
                    if finished {
                        if progress.announce() {
                            println!("\nTorrent download finished!");
                        }
                        return Ok(());
                    }
                    continue;
                }
                if seed && !applied_now && finished_now != download_done && !want_pause {
                    download_done = finished_now;
                    if download_done {
                        progress.set_length(total);
                        progress.set_position(total);
                        progress.set_status("seeding");
                        progress.use_seed_style();
                        if progress.announce() && !seed_announced {
                            seed_announced = true;
                            println!("\nTorrent download finished — seeding until you press 2.");
                        }
                    } else {
                        // A file was ticked on a seeding torrent: download again.
                        progress.use_download_style();
                        progress.set_status("downloading");
                    }
                }
                if waiting_for_slot {
                    progress.set_status(QUEUED);
                } else if !want_pause {
                    let position = if download_done {
                        total
                    } else {
                        stats.progress_bytes.min(total)
                    };
                    progress.set_length(total);
                    progress.set_position(position);
                    let (peers, uploaded, up_speed) = live_peers_and_upload(&stats, session);
                    // "connecting to peers" until the first bytes arrive (or
                    // data already on disk); then "downloading" for good, so
                    // a slow stretch does not flip back.
                    let down_speed = stats
                        .live
                        .as_ref()
                        .map(|live| live.download_speed.as_bytes())
                        .unwrap_or(0);
                    if stats.progress_bytes > 0 || down_speed > 0 {
                        got_data = true;
                    }
                    if download_done {
                        progress.set_status("seeding");
                        progress.set_seed_message(peers, uploaded, up_speed);
                    } else if initializing {
                        progress.set_status("verifying");
                    } else {
                        progress.set_status(if got_data {
                            "downloading"
                        } else {
                            CONNECTING_TO_PEERS
                        });
                        progress.set_message(format!("{peers}"));
                    }
                }
            }
        }
    }
}

fn generation_of(progress: &ProgressHandle) -> u64 {
    progress
        .snapshot()
        .map(|snapshot| snapshot.files().generation)
        .unwrap_or(0)
}

/// The torrent is done with the selection the user last asked for: every
/// selected byte is there, librqbit is past its check, and no newer
/// selection is waiting to be applied. `finished` comes from stats read
/// before this tick's apply, so a tick that just applied a selection never
/// finishes (the next tick judges it on fresh stats).
fn selection_finished(
    finished: bool,
    settled: bool,
    applied: u64,
    generation: u64,
    applied_now: bool,
) -> bool {
    finished && settled && applied == generation && !applied_now
}

/// Publish the file list once the metadata is known (and hand a magnet's
/// rebuilt `.torrent` to `on_metadata` once), and keep per-file bytes current.
fn sync_files(
    snapshot: &JobSnapshot,
    handle: &librqbit::ManagedTorrent,
    stats: &librqbit::TorrentStats,
    on_metadata: &mut Option<OnMetadata>,
) {
    let needs_list = snapshot.files().list().is_none();
    if needs_list || on_metadata.is_some() {
        if let Ok(bytes) = handle.with_metadata(|m| m.torrent_bytes.to_vec()) {
            if needs_list {
                if let Ok(list) = crate::torrent_file::files(&bytes) {
                    let real = list.iter().filter(|entry| !entry.padding).count();
                    let mut files = snapshot.files();
                    files.set_list(Arc::new(list));
                    // A magnet's own select-only list (`so=`) is what librqbit
                    // downloads when no selection was given: show it as such.
                    if files.only().is_none() {
                        if let Some(engine) = handle.only_files().filter(|only| only.len() < real) {
                            files.set_only(Some(engine));
                        }
                    }
                }
            }
            if let Some(callback) = on_metadata.take() {
                callback(bytes);
            }
        }
    }
    if !stats.file_progress.is_empty() {
        snapshot.files().have = stats.file_progress.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_job_finishes_only_with_the_latest_selection_applied() {
        // Every selected byte there, past the check, nothing newer waiting.
        assert!(selection_finished(true, true, 3, 3, false));
        // Still checking the data on disk.
        assert!(!selection_finished(true, false, 3, 3, false));
        // A tick arrived that the engine has not applied yet.
        assert!(!selection_finished(true, true, 2, 3, false));
        // Bytes still missing.
        assert!(!selection_finished(false, true, 3, 3, false));
        // Just applied this tick: the stats predate it (a newly ticked file
        // may be missing), so wait for the next tick's stats.
        assert!(!selection_finished(true, true, 3, 3, true));
    }

    const HEX: &str = "c9e15763f722f23e98a29decdfae341b98d53056";
    const B32: &str = "zhqvoy7xelzd5gfctxwn7lrudomnkmcw";

    #[test]
    fn base32_and_hex_hashes_normalise_to_the_same_hex() {
        assert_eq!(normalize_info_hash(B32), HEX);
        assert_eq!(normalize_info_hash(&B32.to_ascii_uppercase()), HEX);
        assert_eq!(normalize_info_hash(HEX), HEX);
        assert_eq!(normalize_info_hash(&HEX.to_ascii_uppercase()), HEX);
        let b32 = format!("magnet:?xt=urn:btih:{}&dn=x", B32.to_ascii_uppercase());
        let hex = format!("magnet:?xt=urn:btih:{HEX}");
        assert_eq!(magnet_info_hash_hex(&b32).as_deref(), Some(HEX));
        assert_eq!(magnet_info_hash_hex(&hex).as_deref(), Some(HEX));
        // Folder naming keeps the magnet's own spelling.
        assert_eq!(magnet_info_hash(&b32).as_deref(), Some(B32));
    }

    #[test]
    fn folder_marker_matches_across_hash_spellings() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("x");
        std::fs::create_dir(&folder).unwrap();
        write_folder_marker(&folder, B32).unwrap();
        assert!(folder_belongs_to(&folder, HEX));
        assert!(folder_belongs_to(&folder, B32));
        assert!(!folder_belongs_to(&folder, "0".repeat(40).as_str()));
    }

    #[tokio::test]
    async fn rejects_invalid_magnet() {
        let err = start_download(
            "https://example.com/not-a-magnet",
            None,
            false,
            PathBuf::from("."),
        )
        .await
        .unwrap_err();
        assert!(err.to_string().contains("Invalid magnet URL"));
    }

    #[test]
    fn reads_magnet_display_name() {
        let uri = "magnet:?xt=urn:btih:08ada5a7a6183aae1e09d831df6748d566095a10&dn=Sintel";
        assert_eq!(magnet_display_name(uri).as_deref(), Some("Sintel"));
    }

    #[test]
    fn magnet_display_name_reads_plus_as_space() {
        let hash = "dd8255ecdc7ca55fb0bbf81323d87062db1f6d1c";
        let plus = format!("magnet:?xt=urn:btih:{hash}&dn=Big+Buck+Bunny");
        assert_eq!(
            magnet_display_name(&plus).as_deref(),
            Some("Big Buck Bunny")
        );
        let literal = format!("magnet:?xt=urn:btih:{hash}&dn=C%2B%2B+Primer");
        assert_eq!(magnet_display_name(&literal).as_deref(), Some("C++ Primer"));
        // An empty first dn is skipped, as before.
        let second = format!("magnet:?xt=urn:btih:{hash}&dn=&dn=Sintel");
        assert_eq!(magnet_display_name(&second).as_deref(), Some("Sintel"));
    }

    #[test]
    fn folder_made_with_plus_spelling_is_still_found() {
        let dir = tempfile::tempdir().unwrap();
        let hash = "dd8255ecdc7ca55fb0bbf81323d87062db1f6d1c";
        let magnet = format!("magnet:?xt=urn:btih:{hash}&dn=Big+Buck+Bunny");
        // A pre-3.10.5 build made this folder and marked it with the hash.
        let legacy = dir.path().join("Big+Buck+Bunny");
        std::fs::create_dir(&legacy).unwrap();
        std::fs::write(legacy.join(HASH_MARKER), hash).unwrap();
        std::fs::write(legacy.join("movie.mp4"), b"x").unwrap();
        assert_eq!(
            magnet_sub_folder(dir.path(), &magnet).as_deref(),
            Some("Big+Buck+Bunny")
        );
        assert!(magnet_payload_present(dir.path(), &magnet));
        assert_eq!(
            claim_magnet_sub_folder(dir.path(), &magnet).unwrap(),
            "Big+Buck+Bunny"
        );
        // A fresh destination gets the new spelling.
        let fresh = tempfile::tempdir().unwrap();
        assert_eq!(
            claim_magnet_sub_folder(fresh.path(), &magnet).unwrap(),
            "Big_Buck_Bunny"
        );
    }

    #[test]
    fn reads_magnet_info_hash() {
        assert_eq!(
            magnet_info_hash(
                "magnet:?xt=urn:btih:08ada5a7a6183aae1e09d831df6748d566095a10&dn=Sintel"
            )
            .as_deref(),
            Some("08ada5a7a6183aae1e09d831df6748d566095a10")
        );
    }

    #[tokio::test]
    async fn torrent_session_starts_without_dht_persistence() {
        let dir = tempfile::tempdir().unwrap();
        let session = Session::new_with_opts(
            dir.path().to_path_buf(),
            SessionOptions {
                dht: Some(DhtSessionConfig {
                    persistence: None,
                    ..Default::default()
                }),
                persistence: None,
                ..Default::default()
            },
        )
        .await
        .expect("librqbit session should start");
        session.stop().await;
    }

    #[tokio::test]
    async fn torrent_session_starts_with_incoming_listen() {
        let dir = tempfile::tempdir().unwrap();
        let session = Session::new_with_opts(
            dir.path().to_path_buf(),
            SessionOptions {
                dht: Some(DhtSessionConfig {
                    persistence: None,
                    ..Default::default()
                }),
                persistence: None,
                listen: Some(share_listen()),
                ..Default::default()
            },
        )
        .await
        .expect("librqbit session should start with a listen socket");
        assert!(session.listen_addr().is_some());
        session.stop().await;
    }

    #[tokio::test]
    async fn torrent_session_starts_with_upload_disabled() {
        let dir = tempfile::tempdir().unwrap();
        let session = Session::new_with_opts(
            dir.path().to_path_buf(),
            SessionOptions {
                dht: Some(DhtSessionConfig {
                    persistence: None,
                    ..Default::default()
                }),
                persistence: None,
                disable_upload: true,
                ..Default::default()
            },
        )
        .await
        .expect("librqbit session should start with upload disabled");
        session.stop().await;
    }

    #[test]
    fn folder_name_replaces_whitespace_and_unsafe_chars() {
        assert_eq!(
            sanitize_folder_name("Sintel Movie").as_deref(),
            Some("Sintel_Movie")
        );
        assert_eq!(
            sanitize_folder_name("foo / bar:baz").as_deref(),
            Some("foo___bar_baz")
        );
        assert!(sanitize_folder_name("   ").is_none());
        assert!(sanitize_folder_name("..").is_none());
        assert!(sanitize_folder_name("CON").is_none());
    }

    #[test]
    fn magnet_folder_uses_name_then_hash_on_collision() {
        let dir = tempfile::tempdir().unwrap();
        let hash = "08ada5a7a6183aae1e09d831df6748d566095a10";
        let other = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let magnet = format!("magnet:?xt=urn:btih:{hash}&dn=Sintel Movie");
        let rival = format!("magnet:?xt=urn:btih:{other}&dn=Sintel Movie");
        assert_eq!(
            claim_magnet_sub_folder(dir.path(), &magnet).unwrap(),
            "Sintel_Movie"
        );
        assert_eq!(
            folder_marker(&dir.path().join("Sintel_Movie")).as_deref(),
            Some(hash)
        );
        assert_eq!(
            claim_magnet_sub_folder(dir.path(), &rival).unwrap(),
            "Sintel_Movie_aaaaaaaa"
        );
        assert_eq!(
            claim_magnet_sub_folder(dir.path(), &magnet).unwrap(),
            "Sintel_Movie"
        );
        assert_eq!(
            magnet_sub_folder(dir.path(), &magnet).as_deref(),
            Some("Sintel_Movie")
        );
        assert_eq!(
            magnet_sub_folder(dir.path(), &rival).as_deref(),
            Some("Sintel_Movie_aaaaaaaa")
        );
    }

    #[test]
    fn magnet_folder_falls_back_to_info_hash() {
        let dir = tempfile::tempdir().unwrap();
        let hash = "08ada5a7a6183aae1e09d831df6748d566095a10";
        let magnet = format!("magnet:?xt=urn:btih:{hash}");
        assert_eq!(claim_magnet_sub_folder(dir.path(), &magnet).unwrap(), hash);
        assert_eq!(
            magnet_sub_folder(dir.path(), &magnet).as_deref(),
            Some(hash)
        );
    }

    #[test]
    fn payload_present_ignores_marker_only_folder() {
        let dir = tempfile::tempdir().unwrap();
        let hash = "08ada5a7a6183aae1e09d831df6748d566095a10";
        let magnet = format!("magnet:?xt=urn:btih:{hash}&dn=Sintel");
        let folder = claim_magnet_sub_folder(dir.path(), &magnet).unwrap();
        assert!(!magnet_payload_present(dir.path(), &magnet));
        std::fs::write(dir.path().join(&folder).join("movie.mkv"), b"data").unwrap();
        assert!(magnet_payload_present(dir.path(), &magnet));
        let nested = dir.path().join(&folder).join("inner");
        std::fs::remove_file(dir.path().join(&folder).join("movie.mkv")).unwrap();
        std::fs::create_dir(&nested).unwrap();
        std::fs::write(nested.join("clip.bin"), b"x").unwrap();
        assert!(magnet_payload_present(dir.path(), &magnet));
        assert!(!magnet_payload_present(
            dir.path(),
            "magnet:?xt=urn:btih:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
        ));
    }
}
