use std::collections::HashSet;
use std::fs::File;
use std::sync::{Arc, Mutex};

use futures_util::Stream;
use sqlx::SqlitePool;
use tokio::io::AsyncReadExt;
use uuid::Uuid;

use crate::auth::MeResponse;
use crate::clock::Clock;
use crate::error::Error;

use super::{archive, internal, repo::Snapshot};

/// Total time a client has to finish reading a built export stream before the
/// server cuts off slow-drip reads and reclaims the temp file and slot.
const EXPORT_DOWNLOAD_TIMEOUT_SECS: i64 = 5 * 60;
const DOWNLOADS_PER_BUILD_SLOT: usize = 4;

pub(crate) enum ExportKind {
    Posts,
    Account {
        profile: MeResponse,
        email_verified_at: Option<i64>,
    },
}

#[derive(Default)]
struct ExportSlots {
    owners: HashSet<Uuid>,
    active_builds: usize,
    active_spool_bytes: u64,
}

#[derive(Clone)]
pub(crate) struct ExportService {
    pool: SqlitePool,
    clock: Arc<dyn Clock>,
    slots: Arc<Mutex<ExportSlots>>,
    max_concurrent_builds: usize,
    max_active_downloads: usize,
    max_spool_bytes: u64,
    max_bytes: usize,
}

impl ExportService {
    pub(crate) fn new(
        pool: SqlitePool,
        clock: Arc<dyn Clock>,
        max_concurrent: usize,
        max_bytes: usize,
    ) -> Self {
        let max_concurrent_builds = max_concurrent.max(1);
        let max_active_downloads = max_concurrent_builds.saturating_mul(DOWNLOADS_PER_BUILD_SLOT);
        let max_spool_bytes = u64::try_from(max_bytes)
            .unwrap_or(u64::MAX)
            .saturating_mul(u64::try_from(max_concurrent_builds).unwrap_or(u64::MAX));
        Self {
            pool,
            clock,
            slots: Arc::default(),
            max_concurrent_builds,
            max_active_downloads,
            max_spool_bytes,
            max_bytes,
        }
    }

    pub(crate) async fn build(
        &self,
        owner: Uuid,
        kind: ExportKind,
    ) -> Result<ExportDownload, Error> {
        let (mut lease, build_guard) = self.acquire(owner)?;
        let pool = self.pool.clone();
        let max_bytes = self.max_bytes;
        let exported_at = self.clock.now();
        let runtime = tokio::runtime::Handle::current();
        // If HTTP cancels before the response starts, stop building at the
        // next yield instead of letting a detached blocking job keep writing.
        let (_cancel, canceled) = tokio::sync::oneshot::channel::<()>();
        let (file, size) = tokio::task::spawn_blocking(move || {
            let _build_guard = build_guard;
            runtime.block_on(async move {
                let build = async {
                    let snapshot = Snapshot::open(&pool, owner).await?;
                    archive::build(snapshot, kind, max_bytes, exported_at).await
                };
                tokio::select! {
                    biased;
                    _ = canceled => Err(Error::RequestTimeout),
                    result = build => result,
                }
            })
        })
        .await
        .map_err(internal)??;
        lease.commit_spool(size, self.max_spool_bytes)?;
        let deadline = self
            .clock
            .now()
            .saturating_add(EXPORT_DOWNLOAD_TIMEOUT_SECS);
        Ok(ExportDownload {
            file,
            size,
            deadline,
            clock: self.clock.clone(),
            lease,
        })
    }

    fn acquire(&self, owner: Uuid) -> Result<(ActiveExport, BuildGuard), Error> {
        let mut slots = self
            .slots
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if slots.owners.contains(&owner) {
            return Err(Error::RateLimited {
                retry_after_secs: 5,
            });
        }
        if slots.active_builds >= self.max_concurrent_builds
            || slots.owners.len() >= self.max_active_downloads
            || slots.active_spool_bytes >= self.max_spool_bytes
        {
            return Err(Error::ServiceUnavailable);
        }
        slots.owners.insert(owner);
        slots.active_builds += 1;
        Ok((
            ActiveExport {
                owner,
                spool_bytes: 0,
                slots: self.slots.clone(),
            },
            BuildGuard {
                slots: self.slots.clone(),
            },
        ))
    }
}

struct BuildGuard {
    slots: Arc<Mutex<ExportSlots>>,
}

impl Drop for BuildGuard {
    fn drop(&mut self) {
        let mut slots = self
            .slots
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        slots.active_builds = slots.active_builds.saturating_sub(1);
    }
}

struct ActiveExport {
    owner: Uuid,
    spool_bytes: u64,
    slots: Arc<Mutex<ExportSlots>>,
}

impl ActiveExport {
    fn commit_spool(&mut self, size: u64, max_spool_bytes: u64) -> Result<(), Error> {
        let mut slots = self
            .slots
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if slots.active_spool_bytes.saturating_add(size) > max_spool_bytes {
            return Err(Error::ServiceUnavailable);
        }
        slots.active_spool_bytes = slots.active_spool_bytes.saturating_add(size);
        self.spool_bytes = size;
        Ok(())
    }
}

impl Drop for ActiveExport {
    fn drop(&mut self) {
        let mut slots = self
            .slots
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        slots.owners.remove(&self.owner);
        slots.active_spool_bytes = slots.active_spool_bytes.saturating_sub(self.spool_bytes);
    }
}

pub(crate) struct ExportDownload {
    file: File,
    pub(crate) size: u64,
    deadline: i64,
    clock: Arc<dyn Clock>,
    lease: ActiveExport,
}

impl ExportDownload {
    /// The file and download lease live until EOF, timeout, or drop.
    pub(crate) fn into_stream(self) -> impl Stream<Item = std::io::Result<Vec<u8>>> {
        let reader = tokio::fs::File::from_std(self.file);
        let state = (reader, self.deadline, self.clock, self.lease);
        futures_util::stream::try_unfold(state, |(mut reader, deadline, clock, lease)| async move {
            if clock.now() > deadline {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "export download timed out",
                ));
            }
            let mut chunk = vec![0; 64 * 1024];
            let size = reader.read(&mut chunk).await?;
            if size == 0 {
                return Ok(None);
            }
            chunk.truncate(size);
            Ok(Some((chunk, (reader, deadline, clock, lease))))
        })
    }
}
