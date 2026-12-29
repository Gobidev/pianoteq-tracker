//! Incremental MIDI file store.
//!
//! Parsing a MIDI file is the expensive step, so watch mode keeps every parsed
//! session cached by file path and only re-parses the files whose content
//! actually changed (new files, modified files, or files that vanished).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Result;
use chrono::Duration;
use log::{info, warn};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

use tracker_core::{
    parse_filename, parse_midi, DayRecord, Ingest, NoteData, SessionMeta, NUM_KEYS,
};

/// A parsed session paired with the file it came from.
pub type ParsedSession = (SessionMeta, NoteData);

/// Filesystem signature used to detect whether a file changed on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct FileStat {
    mtime: Option<(u64, u32)>,
    len: u64,
}

/// On-disk cache format version. Bump when serialized session data changes.
const CACHE_VERSION: u32 = 2;

#[derive(Serialize, Deserialize)]
struct CachedEntry {
    stat: FileStat,
    parsed: Option<ParsedSession>,
}

#[derive(Serialize, Deserialize)]
struct ParseCache {
    version: u32,
    /// Keys are UTF-8 path strings; non-UTF-8 paths are simply not persisted.
    entries: BTreeMap<String, CachedEntry>,
}

impl Default for ParseCache {
    fn default() -> Self {
        ParseCache {
            version: CACHE_VERSION,
            entries: BTreeMap::new(),
        }
    }
}

struct Stored {
    stat: FileStat,
    parsed: Option<ParsedSession>,
}

/// In-memory cache of the archive's MIDI files, keyed by path, optionally
/// backed by a persistent on-disk parse cache.
pub struct FileStore {
    by_path: HashMap<PathBuf, Stored>,
    /// Cached parse pool together with the worker count it was built for.
    pool: Option<(usize, rayon::ThreadPool)>,
    cache_path: Option<PathBuf>,
}

impl FileStore {
    /// Walk `input`, parse every `.mid` file (in parallel), and cache the
    /// results. Files with an unparseable name or MIDI body are cached as
    /// present-but-unparseable so they aren't re-parsed on every scan.
    pub fn scan(input: &Path, jobs: usize) -> Self {
        Self::scan_with_cache(input, jobs, None)
    }

    /// Like [`FileStore::scan`], but reuse and persist parsed sessions through
    /// the on-disk cache at `cache_path` when provided.
    pub fn scan_with_cache(input: &Path, jobs: usize, cache_path: Option<&Path>) -> Self {
        let files = find_midi(input);
        info!(
            "Found {} MIDI files under '{}'",
            files.len(),
            input.display()
        );

        let mut cache = ParseCache::default();
        let mut cache_loaded = false;
        let mut cache_present = false;
        let mut cache_invalid_entries = false;
        if let Some(path) = cache_path {
            cache_present = path.exists();
            if let Some((loaded, cleaned)) = load_cache(path) {
                cache = loaded;
                cache_loaded = true;
                cache_invalid_entries = cleaned;
            }
        }

        let mut by_path: HashMap<PathBuf, Stored> = HashMap::with_capacity(files.len());
        let mut stale: Vec<PathBuf> = Vec::new();
        let mut cached_count = 0usize;
        for path in &files {
            let stat = stat_file(path);
            let cached = path.to_str().and_then(|key| cache.entries.remove(key));
            if let Some(entry) = cached {
                if entry.stat == stat {
                    by_path.insert(
                        path.clone(),
                        Stored {
                            stat,
                            parsed: entry.parsed,
                        },
                    );
                    cached_count += 1;
                    continue;
                }
            }
            stale.push(path.clone());
        }
        let cache_had_extra = !cache.entries.is_empty();
        if cached_count > 0 {
            info!("Reused {} files from parse cache", cached_count);
        }

        let had_stale = !stale.is_empty();
        let mut pool = None;
        if had_stale {
            pool = build_pool(jobs);
            let parsed = parse_files(&stale, pool.as_ref().map(|(_, p)| p));
            let mut parsed_map: HashMap<PathBuf, ParsedSession> = parsed
                .into_iter()
                .map(|(path, meta, data)| (path, (meta, data)))
                .collect();
            for path in stale {
                let stat = stat_file(&path);
                let parsed = parsed_map.remove(&path);
                by_path.insert(path, Stored { stat, parsed });
            }
        }

        let store = FileStore {
            by_path,
            pool,
            cache_path: cache_path.map(Path::to_path_buf),
        };
        let cache_needs_write =
            !cache_loaded || had_stale || cache_had_extra || cache_invalid_entries;
        let should_persist = cache_path.is_some()
            && cache_needs_write
            && (cache_present
                || !files.is_empty()
                || had_stale
                || cache_had_extra
                || cache_invalid_entries);
        if should_persist {
            store.persist_cache();
        }
        store
    }

    pub fn is_empty(&self) -> bool {
        self.by_path.is_empty()
    }

    /// Number of entries (including present-but-unparseable files).
    pub fn len(&self) -> usize {
        self.by_path.len()
    }

    /// Number of sessions that parsed successfully.
    pub fn parsed_count(&self) -> usize {
        self.by_path.values().filter(|s| s.parsed.is_some()).count()
    }

    /// Aggregate all parsed sessions into chronologically sorted daily records.
    pub fn records(&self) -> Vec<DayRecord> {
        let mut ingest = Ingest::new();
        for stored in self.by_path.values() {
            if let Some((meta, data)) = &stored.parsed {
                ingest.add(meta, data);
            }
        }
        ingest.finish()
    }

    /// Rescan `input` and re-parse only the files that are new or whose mtime
    /// or length changed since the last scan; drop entries whose file
    /// disappeared. Returns `true` if the dataset changed and the dashboard
    /// should be regenerated.
    pub fn reconcile(&mut self, input: &Path, jobs: usize) -> Result<bool> {
        let current = find_midi(input);
        let current_set: HashSet<&PathBuf> = current.iter().collect();

        // Collect paths that need (re)parsing: new files, or changed stat.
        let mut stale: Vec<PathBuf> = Vec::new();
        for path in &current {
            let stat = stat_file(path);
            let needs_parse = match self.by_path.get(path) {
                Some(existing) => existing.stat != stat,
                None => true,
            };
            if needs_parse {
                stale.push(path.clone());
            }
        }

        // Drop entries whose file disappeared.
        let mut changed = !stale.is_empty();
        self.by_path.retain(|path, _| {
            let keep = current_set.contains(path);
            if !keep {
                changed = true;
            }
            keep
        });

        if !stale.is_empty() {
            let wanted = jobs.max(1);
            if self.pool.as_ref().is_none_or(|(n, _)| *n != wanted) {
                self.pool = build_pool(jobs);
            }
            let parsed = parse_files(&stale, self.pool.as_ref().map(|(_, p)| p));
            let mut parsed_map: HashMap<PathBuf, ParsedSession> = parsed
                .into_iter()
                .map(|(path, meta, data)| (path, (meta, data)))
                .collect();
            for path in stale {
                let stat = stat_file(&path);
                let parsed = parsed_map.remove(&path);
                self.by_path.insert(path, Stored { stat, parsed });
            }
        }

        if changed {
            self.persist_cache();
        }
        Ok(changed)
    }

    /// Write the current parsed entries to the persistent cache, logging
    /// (rather than failing) on I/O errors.
    fn persist_cache(&self) {
        if let Some(path) = &self.cache_path {
            if let Err(e) = save_cache(path, &self.by_path) {
                warn!("failed to write parse cache {}: {:#}", path.display(), e);
            }
        }
    }
}

fn stat_file(path: &Path) -> FileStat {
    match std::fs::metadata(path) {
        Ok(m) => FileStat {
            mtime: m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| (d.as_secs(), d.subsec_nanos())),
            len: m.len(),
        },
        Err(_) => FileStat {
            mtime: None,
            len: 0,
        },
    }
}

/// Load a persistent parse cache, ignoring missing, unreadable, corrupt, or
/// incompatible files (the caller will re-parse and overwrite them). Returns
/// the cache plus whether malformed entries were dropped.
fn load_cache(path: &Path) -> Option<(ParseCache, bool)> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(e) => {
            warn!("failed to read parse cache {}: {}", path.display(), e);
            return None;
        }
    };
    match serde_json::from_slice::<ParseCache>(&bytes) {
        Ok(mut cache) if cache.version == CACHE_VERSION => {
            let before = cache.entries.len();
            cache.entries.retain(|_, entry| match &entry.parsed {
                None => true,
                Some((_, data)) => data.hits.len() == NUM_KEYS && data.vel_sums.len() == NUM_KEYS,
            });
            let cleaned = cache.entries.len() != before;
            Some((cache, cleaned))
        }
        Ok(_) => {
            warn!(
                "ignoring parse cache {} with unsupported version",
                path.display()
            );
            None
        }
        Err(e) => {
            warn!("ignoring unreadable parse cache {}: {}", path.display(), e);
            None
        }
    }
}

/// Atomically write the current parsed entries to `path`. Paths that are not
/// valid UTF-8 are skipped rather than failing the whole cache.
fn save_cache(path: &Path, by_path: &HashMap<PathBuf, Stored>) -> Result<()> {
    let cache = ParseCache {
        version: CACHE_VERSION,
        entries: by_path
            .iter()
            .filter_map(|(path, stored)| {
                let key = path.to_str()?.to_string();
                Some((
                    key,
                    CachedEntry {
                        stat: stored.stat,
                        parsed: stored.parsed.clone(),
                    },
                ))
            })
            .collect(),
    };
    let json = serde_json::to_vec(&cache)?;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let file_name = path
        .file_name()
        .ok_or_else(|| anyhow::anyhow!("parse cache path has no file name"))?;
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp = path.with_file_name(format!(
        "{}.{}.{}.tmp",
        file_name.to_string_lossy(),
        std::process::id(),
        unique
    ));
    if let Err(e) = std::fs::write(&tmp, json) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.into());
    }
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(())
}

/// Recursively collect `*.mid` file paths under `input`.
pub fn find_midi(input: &Path) -> Vec<PathBuf> {
    WalkDir::new(input)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| {
            e.file_type().is_file()
                && e.path()
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("mid"))
        })
        .map(|e| e.into_path())
        .collect()
}

/// Build a bounded parsing thread pool, returning `None` to fall back to
/// rayon's global pool if creation fails.
fn build_pool(jobs: usize) -> Option<(usize, rayon::ThreadPool)> {
    let threads = jobs.max(1);
    rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build()
        .ok()
        .map(|pool| (threads, pool))
}

/// Parse every file in parallel into `(path, meta, note_data)` pairs.
fn parse_files(
    files: &[PathBuf],
    pool: Option<&rayon::ThreadPool>,
) -> Vec<(PathBuf, SessionMeta, NoteData)> {
    let parse = || {
        files
            .par_iter()
            .filter_map(|path| parse_file(path).map(|(meta, data)| (path.clone(), meta, data)))
            .collect()
    };
    match pool {
        Some(pool) => pool.install(parse),
        None => parse(),
    }
}

/// Parse one file's name + MIDI body, returning `None` if it isn't a valid
/// Pianoteq session or the body can't be read.
fn parse_file(path: &Path) -> Option<(SessionMeta, NoteData)> {
    let name = path.file_name()?.to_str()?;
    let (start, notes, seconds) = parse_filename(name)?;
    let bytes = std::fs::read(path).ok()?;
    let data = match parse_midi(&bytes) {
        Ok(d) => d,
        Err(e) => {
            log::warn!("failed to parse MIDI {}: {}", path.display(), e);
            return None;
        }
    };
    let meta = SessionMeta {
        start,
        end: start + Duration::seconds(seconds as i64),
        notes,
    };
    Some((meta, data))
}
