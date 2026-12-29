//! Incremental MIDI file store.
//!
//! Parsing a MIDI file is the expensive step, so watch mode keeps every parsed
//! session cached by file path and only re-parses the files whose content
//! actually changed (new files, modified files, or files that vanished).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::Result;
use chrono::Duration;
use log::info;
use rayon::prelude::*;
use walkdir::WalkDir;

use tracker_core::{parse_filename, parse_midi, DayRecord, Ingest, NoteData, SessionMeta};

/// A parsed session paired with the file it came from.
pub type ParsedSession = (SessionMeta, NoteData);

/// Filesystem signature used to detect whether a file changed on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FileStat {
    mtime: Option<SystemTime>,
    len: u64,
}

struct Stored {
    stat: FileStat,
    parsed: Option<ParsedSession>,
}

/// In-memory cache of the archive's MIDI files, keyed by path.
pub struct FileStore {
    by_path: HashMap<PathBuf, Stored>,
}

impl FileStore {
    /// Walk `input`, parse every `.mid` file (in parallel), and cache the
    /// results. Files with an unparseable name or MIDI body are cached as
    /// present-but-unparseable so they aren't re-parsed on every scan.
    pub fn scan(input: &Path, jobs: usize) -> Self {
        let files = find_midi(input);
        info!(
            "Found {} MIDI files under '{}'",
            files.len(),
            input.display()
        );
        let mut parsed: HashMap<PathBuf, ParsedSession> = parse_files(&files, jobs)
            .into_iter()
            .map(|(path, meta, data)| (path, (meta, data)))
            .collect();

        let mut by_path: HashMap<PathBuf, Stored> = HashMap::with_capacity(files.len());
        for path in files {
            let stat = stat_file(&path);
            let parsed = parsed.remove(&path);
            by_path.insert(path, Stored { stat, parsed });
        }
        FileStore { by_path }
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
            let parsed = parse_files(&stale, jobs);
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

        Ok(changed)
    }
}

fn stat_file(path: &Path) -> FileStat {
    match std::fs::metadata(path) {
        Ok(m) => FileStat {
            mtime: m.modified().ok(),
            len: m.len(),
        },
        Err(_) => FileStat {
            mtime: None,
            len: 0,
        },
    }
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

/// Parse every file in parallel into `(path, meta, note_data)` pairs.
fn parse_files(files: &[PathBuf], jobs: usize) -> Vec<(PathBuf, SessionMeta, NoteData)> {
    let parse = || {
        files
            .par_iter()
            .filter_map(|path| parse_file(path).map(|(meta, data)| (path.clone(), meta, data)))
            .collect()
    };
    match rayon::ThreadPoolBuilder::new()
        .num_threads(jobs.max(1))
        .build()
    {
        Ok(pool) => pool.install(parse),
        // Fall back to rayon's global pool if a local pool can't be created.
        Err(_) => parse(),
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
