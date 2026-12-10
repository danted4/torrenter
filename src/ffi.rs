use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;

use crate::debrid::{check_account, Secret, Service};
use crate::identity;
use crate::jobs::JobKind;
use crate::session::{self, Job, Route, Session};

#[uniffi::export]
pub fn banner() -> String {
    identity::banner()
}

/// The header title's parts, the same as the desktop's: the wordmark, then
/// the version (a link to its release) and the owner (a link to their
/// profile).
#[derive(Debug, Clone, uniffi::Record)]
pub struct TitleParts {
    /// "torrenter"
    pub name: String,
    /// "v3.10.4"
    pub version: String,
    /// "danted4"
    pub owner: String,
    /// This version's GitHub release (never `/releases/latest`).
    pub release_url: String,
    /// The owner's GitHub profile.
    pub owner_url: String,
}

#[uniffi::export]
pub fn title_parts() -> TitleParts {
    TitleParts {
        name: identity::name().to_owned(),
        version: identity::VERSION_TAG.to_owned(),
        owner: identity::owner().to_owned(),
        release_url: identity::release_url(),
        owner_url: identity::owner_url(),
    }
}

#[derive(Debug, Clone, uniffi::Error)]
pub enum EngineError {
    Failed { msg: String },
}

impl std::fmt::Display for EngineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Failed { msg } => f.write_str(msg),
        }
    }
}

impl std::error::Error for EngineError {}

impl From<String> for EngineError {
    fn from(msg: String) -> Self {
        Self::Failed { msg }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Kind {
    Magnet,
    Http,
    /// A magnet routed through a debrid provider.
    Debrid,
}

impl From<JobKind> for Kind {
    fn from(kind: JobKind) -> Self {
        match kind {
            JobKind::Magnet => Self::Magnet,
            JobKind::Http => Self::Http,
            JobKind::Debrid => Self::Debrid,
        }
    }
}

impl From<Kind> for JobKind {
    fn from(kind: Kind) -> Self {
        match kind {
            Kind::Magnet => Self::Magnet,
            Kind::Http => Self::Http,
            Kind::Debrid => Self::Debrid,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct JobView {
    pub id: u64,
    pub kind: Kind,
    pub source: String,
    pub title: String,
    pub status: String,
    pub downloaded: u64,
    pub total: u64,
    pub uploaded: u64,
    pub upload_bps: u64,
    pub peers: u64,
    pub speed: f64,
    pub up_speed: f64,
    pub seed: bool,
    pub dest: String,
    pub added: String,
    pub paused: bool,
    pub finished: bool,
    pub active: bool,
    pub error: Option<String>,
    /// Debrid route only: service id (`torbox`, …).
    pub service: Option<String>,
    /// Provider fetch progress, 0–1000, while the service fetches.
    pub remote_permille: u16,
    /// 1-based file being downloaded and the file count (0 before downloading).
    pub file_index: u32,
    pub file_count: u32,
    /// Debrid route only: the account id the job runs through.
    #[uniffi(default = None)]
    pub account: Option<String>,
    /// Torrent jobs: real files in the torrent (0 while the list is unknown)
    /// and how many are selected. The files button shows from 2 files.
    #[uniffi(default = 0)]
    pub files_total: u32,
    #[uniffi(default = 0)]
    pub files_selected: u32,
}

/// A torrent job's files for the files screen (`Engine::job_files`).
#[derive(Debug, Clone, uniffi::Record)]
pub struct JobFilesView {
    pub id: u64,
    pub groups: Vec<FileGroupView>,
}

/// Files under one parent folder (`folder` is empty for root files).
#[derive(Debug, Clone, uniffi::Record)]
pub struct FileGroupView {
    pub folder: String,
    pub files: Vec<FileRowView>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FileRowView {
    /// The id `Engine::set_job_files` takes.
    pub id: u32,
    pub name: String,
    pub size: u64,
    pub have: u64,
    pub selected: bool,
}

impl From<session::JobFiles> for JobFilesView {
    fn from(files: session::JobFiles) -> Self {
        Self {
            id: files.id,
            groups: files
                .groups
                .into_iter()
                .map(|group| FileGroupView {
                    folder: group.folder,
                    files: group
                        .files
                        .into_iter()
                        .map(|file| FileRowView {
                            id: file.id,
                            name: file.name,
                            size: file.size,
                            have: file.have,
                            selected: file.selected,
                        })
                        .collect(),
                })
                .collect(),
        }
    }
}

/// A debrid service this build offers.
#[derive(Debug, Clone, uniffi::Record)]
pub struct ServiceView {
    pub id: String,
    pub label: String,
    /// Not yet confirmed with a real account: pickers say "(experimental)".
    #[uniffi(default = false)]
    pub experimental: bool,
}

/// Result of a settings "Test": never contains the key.
#[derive(Debug, Clone, uniffi::Record)]
pub struct AccountView {
    pub premium: bool,
    pub expires: Option<String>,
}

fn service_from(id: &str) -> Result<Service, EngineError> {
    Service::parse(id)
        .filter(|service| Service::offered().contains(service))
        .ok_or_else(|| EngineError::Failed {
            msg: format!("unknown debrid service {id}"),
        })
}

/// What a `.torrent` is, read before asking whether to start it ("Open with"
/// files are confirmed first). Nothing is queued or saved.
#[derive(Debug, Clone, uniffi::Record)]
pub struct TorrentFileView {
    pub name: String,
    pub private: bool,
}

#[uniffi::export]
pub fn inspect_torrent_file(bytes: Vec<u8>) -> Result<TorrentFileView, EngineError> {
    crate::torrent_file::parse(&bytes)
        .map(|imported| TorrentFileView {
            name: imported.name,
            private: imported.private,
        })
        .map_err(|error| EngineError::Failed {
            msg: format!("{error:#}"),
        })
}

/// One speed-limit chip: its value in KiB/s and its label (MB/s, no unit).
#[derive(uniffi::Record)]
pub struct LimitChoice {
    pub kib: u32,
    pub label: String,
}

/// The speed-limit chips after **off**, the same on every front.
/// `upload`: the upload-limit set (share mode), else the download set.
#[uniffi::export]
pub fn speed_limit_choices(upload: bool) -> Vec<LimitChoice> {
    let choices = if upload {
        crate::ratelimit::UPLOAD_CHOICES_KIB
    } else {
        crate::ratelimit::DOWNLOAD_CHOICES_KIB
    };
    choices
        .iter()
        .map(|&kib| LimitChoice {
            kib,
            label: crate::ratelimit::limit_label(kib),
        })
        .collect()
}

#[uniffi::export]
pub fn debrid_services() -> Vec<ServiceView> {
    Service::offered()
        .iter()
        .map(|service| ServiceView {
            id: service.id().into(),
            label: service.label().into(),
            experimental: !service.verified(),
        })
        .collect()
}

impl JobView {
    fn from_job(job: &Job) -> Self {
        let error = job.snapshot.error();
        let debrid = job.debrid.as_ref().map(|d| d.view());
        let (files_total, files_selected) = match job.kind {
            JobKind::Magnet => job.snapshot.file_counts(),
            _ => (0, 0),
        };
        Self {
            files_total,
            files_selected,
            id: job.id,
            kind: job.kind.into(),
            source: job.source.clone(),
            title: job.snapshot.title(),
            status: error.clone().unwrap_or_else(|| job.snapshot.status()),
            downloaded: job.snapshot.downloaded.load(Ordering::Relaxed),
            total: job.snapshot.total.load(Ordering::Relaxed),
            uploaded: job.snapshot.uploaded.load(Ordering::Relaxed),
            upload_bps: job.snapshot.upload_bps.load(Ordering::Relaxed),
            peers: job.snapshot.peers.load(Ordering::Relaxed),
            speed: job.speed,
            up_speed: job.up_speed,
            seed: job.seed,
            dest: job.dest.display().to_string(),
            added: job.added.clone(),
            paused: job.snapshot.is_paused(),
            finished: job.snapshot.is_done(),
            active: job.snapshot.is_active(),
            error,
            service: job.debrid.as_ref().map(|d| d.service.id().to_string()),
            account: job.debrid.as_ref().map(|d| d.account.clone()),
            remote_permille: debrid.as_ref().map(|d| d.remote_permille).unwrap_or(0),
            file_index: debrid
                .as_ref()
                .map(|d| u32::try_from(d.file_index).unwrap_or(u32::MAX))
                .unwrap_or(0),
            file_count: debrid
                .as_ref()
                .map(|d| u32::try_from(d.files.len()).unwrap_or(u32::MAX))
                .unwrap_or(0),
        }
    }
}

#[derive(uniffi::Object)]
pub struct Engine {
    session: Session,
}

#[uniffi::export]
impl Engine {
    #[uniffi::constructor]
    pub fn open(dest: String, jobs_path: String, seed: bool) -> Arc<Self> {
        let session = Session::open(PathBuf::from(dest), PathBuf::from(jobs_path), seed);
        // Apps keep keys in the Keystore / Keychain and hand them over.
        session.use_memory_keys();
        Arc::new(Self { session })
    }

    /// Hand a named account's key from the platform keychain to the engine
    /// (memory only), or `None` to forget it. `id` is the app's stable account
    /// id; call before `hydrate` so restored jobs can start.
    pub fn set_debrid_account(
        &self,
        id: String,
        service: String,
        key: Option<String>,
    ) -> Result<(), EngineError> {
        let service = service_from(&service)?;
        self.session
            .set_debrid_account(&id, service, key.and_then(Secret::new));
        Ok(())
    }

    pub fn has_account(&self, id: String) -> bool {
        self.session.has_account(&id)
    }

    /// Settings "Test": blocking network call — run it off the UI thread.
    pub fn debrid_account(&self, service: String, key: String) -> Result<AccountView, EngineError> {
        let service = service_from(&service)?;
        let key = Secret::new(key).ok_or_else(|| EngineError::Failed {
            msg: "empty key".into(),
        })?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|error| EngineError::Failed {
                msg: error.to_string(),
            })?;
        runtime
            .block_on(check_account(service, &key))
            .map(|account| AccountView {
                premium: account.premium,
                expires: account.expires,
            })
            .map_err(|error| EngineError::Failed {
                msg: error.to_string(),
            })
    }

    /// Queue a `.torrent` file's bytes (from the system picker or "Open
    /// with"): from peers, or through a debrid account (its id).
    pub fn queue_torrent_file(
        &self,
        bytes: Vec<u8>,
        account: Option<String>,
    ) -> Result<u64, EngineError> {
        self.session
            .queue_torrent(&bytes, account.as_deref())
            .map_err(Into::into)
    }

    /// Queue a magnet through a debrid account (its id).
    pub fn queue_debrid(&self, source: String, account: String) -> Result<u64, EngineError> {
        self.session
            .queue_with(JobKind::Magnet, &source, Some(&account))
            .map_err(Into::into)
    }

    /// Restart re-routed: `account = None` downloads from peers ("as
    /// torrent"). `remove_from_service` is the answer to
    /// `reroute_asks_about_remote`; pass false when it did not ask.
    pub fn restart_route(
        &self,
        id: u64,
        account: Option<String>,
        seed: bool,
        dest: String,
        remove_from_service: bool,
    ) -> Result<u64, EngineError> {
        let route = match account {
            Some(account) => Route::Via(account),
            None => Route::Peers,
        };
        self.session
            .restart_with(id, route, seed, PathBuf::from(dest), remove_from_service)
            .map_err(Into::into)
    }

    /// This re-route should ask "also remove it from the service?" first
    /// (the job leaves a service holding a torrent torrenter added).
    pub fn reroute_asks_about_remote(&self, id: u64, account: Option<String>) -> bool {
        let route = match account {
            Some(account) => Route::Via(account),
            None => Route::Peers,
        };
        self.session.reroute_asks_about_remote(id, &route)
    }

    /// Connections per download for new jobs (`None` = Auto = 4).
    pub fn set_connections(&self, parts: Option<u8>) {
        self.session.set_connections(parts);
    }

    pub fn set_debrid_remove_after(&self, enabled: bool) {
        self.session.set_debrid_remove_after(enabled);
    }

    /// Total speed limits in KiB/s (`None` = no limit), shared fairly
    /// between running jobs. Applies live. Upload only matters for share mode.
    pub fn set_speed_limits(&self, download_kib: Option<u32>, upload_kib: Option<u32>) {
        self.session.set_speed_limits(download_kib, upload_kib);
    }

    /// Downloads at once (`None` = 4; 1–8). Applies live.
    pub fn set_max_downloads(&self, max: Option<u8>) {
        self.session.set_max_downloads(max);
    }

    /// A download hit a full disk and waiting jobs are held.
    pub fn queue_held(&self) -> bool {
        self.session.queue_held()
    }

    /// Lift a disk-full hold (it comes back if the disk is still full).
    pub fn resume_queue(&self) {
        self.session.resume_queue();
    }

    /// Clearing this job should ask "also remove it from the service?".
    pub fn clear_asks_about_remote(&self, id: u64) -> bool {
        self.session.clear_asks_about_remote(id)
    }

    /// Clear the job and delete its torrent from the service (best effort).
    pub fn remove_with_remote(&self, id: u64) {
        self.session.remove_with_remote(id);
    }

    pub fn hydrate(&self) -> Result<(), EngineError> {
        match self.session.hydrate() {
            session::Hydrate::Empty | session::Hydrate::Loaded => Ok(()),
            session::Hydrate::Corrupt(error) => Err(EngineError::Failed {
                msg: format!("could not read saved jobs: {error}"),
            }),
        }
    }

    pub fn persist(&self, force: bool) {
        self.session.persist(force);
    }

    pub fn drain_notices(&self) -> Vec<String> {
        self.session
            .drain_events()
            .into_iter()
            .map(|event| match event {
                session::SessionEvent::RestoredMissing(1) => {
                    "1 saved download is missing from its folder".into()
                }
                session::SessionEvent::RestoredMissing(n) => {
                    format!("{n} saved downloads are missing from their folders")
                }
                session::SessionEvent::DownloadFailed { error, .. } => error,
            })
            .collect()
    }

    pub fn jobs(&self) -> Vec<JobView> {
        self.session.jobs().iter().map(JobView::from_job).collect()
    }

    pub fn queue(&self, kind: Kind, source: String) -> Result<u64, EngineError> {
        self.session.queue(kind.into(), &source).map_err(Into::into)
    }

    pub fn restart(&self, id: u64, seed: bool, dest: String) -> Result<u64, EngineError> {
        self.session
            .restart(id, seed, PathBuf::from(dest))
            .map_err(Into::into)
    }

    pub fn toggle_pause(&self, id: u64) {
        self.session.toggle_pause(id);
    }

    /// A torrent job's files, grouped by folder (`None` for HTTP and debrid
    /// jobs and before a magnet's file list is known). Poll it only while the
    /// files screen is open.
    pub fn job_files(&self, id: u64) -> Option<JobFilesView> {
        self.session.job_files(id).map(Into::into)
    }

    /// Choose a torrent job's files; returns the job's id (a done job starts
    /// again under it).
    pub fn set_job_files(&self, id: u64, ids: Vec<u32>) -> Result<u64, EngineError> {
        self.session.set_files(id, &ids).map_err(Into::into)
    }

    pub fn stop(&self, id: u64) {
        self.session.stop(id);
    }

    pub fn remove(&self, id: u64) {
        self.session.remove(id);
    }

    pub fn set_seed(&self, seed: bool) {
        self.session.set_seed(seed);
    }

    pub fn seed(&self) -> bool {
        self.session.seed()
    }

    pub fn dest(&self) -> String {
        self.session.dest().display().to_string()
    }

    pub fn any_active(&self) -> bool {
        self.session.any_active()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inspect_reads_a_torrent_without_queueing_it() {
        use crate::torrent_file::tests::{private_torrent_bytes, torrent_bytes};
        let view = inspect_torrent_file(torrent_bytes("Sintel.mkv", &[])).unwrap();
        assert_eq!(view.name, "Sintel.mkv");
        assert!(!view.private);
        assert!(
            inspect_torrent_file(private_torrent_bytes("P", &[]))
                .unwrap()
                .private
        );
        assert!(inspect_torrent_file(b"junk".to_vec()).is_err());
    }
    use crate::progress::JobSnapshot;
    use std::time::Instant;

    fn sample() -> Job {
        let snapshot = Arc::new(JobSnapshot::default());
        snapshot.set_title("Sintel");
        snapshot.set_status("queued");
        snapshot.downloaded.store(10, Ordering::Relaxed);
        Job {
            id: 3,
            kind: JobKind::Http,
            source: "https://example.com/sintel.mkv".into(),
            snapshot,
            added: "2026-10-27".into(),
            last_bytes: 0,
            last_uploaded: 0,
            last_check: Instant::now(),
            speed: 1.5,
            up_speed: 0.0,
            seed: false,
            dest: PathBuf::from("/tmp/films"),
            part_count: 4,
            debrid: None,
            private_torrent: false,
            extra: Default::default(),
            rank: 0,
        }
    }

    #[test]
    fn job_view_copies_snapshot_fields() {
        let view = JobView::from_job(&sample());
        assert_eq!(view.id, 3);
        assert_eq!(view.kind, Kind::Http);
        assert_eq!(view.title, "Sintel");
        assert_eq!(view.status, "queued");
        assert_eq!(view.downloaded, 10);
        assert_eq!(view.dest, "/tmp/films");
        assert!(view.active);
        assert!(!view.paused);
        assert!(view.error.is_none());
        assert!(view.service.is_none());
        assert_eq!(view.file_count, 0);
        assert_eq!((view.files_total, view.files_selected), (0, 0));
    }

    #[test]
    fn engine_rejects_empty_queue() {
        let dir = tempfile::tempdir().unwrap();
        let engine = Engine::open(
            dir.path().display().to_string(),
            dir.path().join("jobs.json").display().to_string(),
            true,
        );
        assert!(engine.queue(Kind::Http, "  ".into()).is_err());
        assert!(engine.jobs().is_empty());
        engine.persist(false);
        engine.persist(true);
        assert!(!engine.any_active());
    }

    #[test]
    fn engine_keeps_keys_in_memory_only() {
        let dir = tempfile::tempdir().unwrap();
        let engine = Engine::open(
            dir.path().display().to_string(),
            dir.path().join("jobs.json").display().to_string(),
            false,
        );
        let magnet = "magnet:?xt=urn:btih:08ada5a7a6183aae1e09d831df6748d566095a10".to_string();
        assert!(!engine.has_account("torbox-1a2b3c".into()));
        let error = engine
            .queue_debrid(magnet.clone(), "torbox".into())
            .unwrap_err();
        assert!(
            error.to_string().contains("add a TorBox API key"),
            "{error}"
        );
        engine
            .set_debrid_account("torbox-1a2b3c".into(), "torbox".into(), Some("k".into()))
            .unwrap();
        assert!(engine.has_account("torbox-1a2b3c".into()));
        // A job saved before accounts names the provider: its only account.
        assert!(engine.has_account("torbox".into()));
        engine
            .set_debrid_account("torbox-1a2b3c".into(), "torbox".into(), None)
            .unwrap();
        assert!(!engine.has_account("torbox-1a2b3c".into()));
        assert!(engine
            .set_debrid_account("x".into(), "nope".into(), Some("k".into()))
            .is_err());
        assert_eq!(debrid_services()[0].id, "torbox");
        assert!(
            !dir.path().join("credentials.json").exists(),
            "mobile never writes a credentials file"
        );
    }

    #[test]
    fn banner_matches_identity() {
        assert_eq!(banner(), identity::banner());
        assert!(banner().starts_with("danted4/torrenter v"));
    }

    #[test]
    fn title_parts_match_identity() {
        let parts = title_parts();
        assert_eq!(parts.name, "torrenter");
        assert_eq!(parts.version, identity::VERSION_TAG);
        assert_eq!(parts.owner, "danted4");
        assert_eq!(parts.release_url, identity::release_url());
        assert_eq!(parts.owner_url, "https://github.com/danted4");
    }
}
