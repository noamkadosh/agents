//! The saved records: one private JSON file, replaced whole.

use super::Data;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs::{self, DirBuilder, File, OpenOptions, TryLockError};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

const VERSION: u32 = 1;

/// Read through [`Version`] first: serde cannot refuse unknown fields beside a flattened one.
#[derive(Serialize)]
struct Saved<'a> {
    version: u32,
    #[serde(flatten)]
    data: &'a Data,
}

#[derive(Deserialize)]
struct Version {
    version: u32,
}

/// `$XDG_STATE_HOME/agent-log/scorecard.json`, under `~/.local/state` when that is unset.
pub fn default_file() -> Result<PathBuf, String> {
    Ok(crate::state_home()?.join("agent-log/scorecard.json"))
}

/// `None` when nothing has been saved. A file that cannot be read in full is an error, so that
/// it is never replaced.
pub fn load(file: &Path) -> Result<Option<Data>, String> {
    let fail = |e: String| format!("{}: {e}", file.display());
    let bytes = match fs::read(file) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(fail(e.to_string())),
    };
    let mut saved: Value = serde_json::from_slice(&bytes).map_err(|e| fail(e.to_string()))?;
    let Version { version } = Version::deserialize(&saved).map_err(|e| fail(e.to_string()))?;
    if version != VERSION {
        return Err(fail(format!(
            "schema version {version}, this program reads {VERSION}"
        )));
    }
    if let Some(saved) = saved.as_object_mut() {
        saved.remove("version");
    }
    Data::deserialize(saved)
        .map(Some)
        .map_err(|e| fail(e.to_string()))
}

/// Takes the lock beside `file`, held for as long as what this returns. It stays on disk:
/// removing it would let a third run lock a new one.
pub fn lock(file: &Path) -> Result<File, String> {
    let mut name = file.as_os_str().to_owned();
    name.push(".lock");
    let name = PathBuf::from(name);
    let fail = |e: std::io::Error| format!("{}: {e}", name.display());
    create_folder(&name).map_err(fail)?;
    let lock = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(&name)
        .map_err(fail)?;
    match lock.try_lock() {
        Ok(()) => Ok(lock),
        Err(TryLockError::WouldBlock) => Err(format!(
            "another update is running; it holds {}",
            name.display()
        )),
        Err(TryLockError::Error(e)) => Err(fail(e)),
    }
}

/// The folder `file` goes in, private when this creates it.
fn create_folder(file: &Path) -> std::io::Result<()> {
    match file.parent().filter(|p| !p.as_os_str().is_empty()) {
        Some(folder) => DirBuilder::new().recursive(true).mode(0o700).create(folder),
        None => Ok(()),
    }
}

/// Writes a temporary file beside the target and renames it over it.
pub fn save(file: &Path, data: &Data) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("{}: {e}", file.display());
    let saved = Saved {
        version: VERSION,
        data,
    };
    let mut text = serde_json::to_string_pretty(&saved).map_err(|e| e.to_string())?;
    text.push('\n');

    create_folder(file).map_err(fail)?;
    let mut temporary = file.as_os_str().to_owned();
    temporary.push(format!(".{}.tmp", std::process::id()));
    let temporary = PathBuf::from(temporary);
    let written = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temporary)
        .and_then(|mut out| {
            out.write_all(text.as_bytes())?;
            out.sync_all()
        })
        .and_then(|()| fs::rename(&temporary, file));
    if written.is_err() {
        // The write failure is what gets reported.
        let _ = fs::remove_file(&temporary);
    }
    written.map_err(fail)
}
