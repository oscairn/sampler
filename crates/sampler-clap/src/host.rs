// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the plugin asks of its host: assets resolved (oscairn.assets, drafts 2 to 5), log lines, and to be called.
use std::ffi::{c_char, CStr, CString};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use oscairn_clap_sys::clap_sys::{ext::log::*, ext::state::*, host::clap_host};
use oscairn_clap_sys::{
    ids, oscairn_asset_ref, oscairn_host_assets, oscairn_item, oscairn_sample_location, OSCAIRN_ITEMS_MAX,
};
use oscairn_sample_io::loader::sample_id;
use oscairn_sample_io::Found;

use crate::ffi::{copy, fixed_text};
use crate::models::{self, Models};
use crate::sound::in_folder;
use crate::state::Base;

/// The plugin file's path, as the host gave it to the entry: the models beside it serve a host without library items.
pub static PLUGIN_PATH: Mutex<Option<PathBuf>> = Mutex::new(None);

pub struct Host {
    host: *const clap_host,
    assets: *const oscairn_host_assets,
    /// The draft of `assets`: an older one's table is shorter.
    draft: u8,
    log: *const clap_host_log,
    state: *const clap_host_state,
}

/// A host's function, when it has it.
macro_rules! ask {
    ($table:expr, $f:ident, $($arg:expr),*) => {
        // SAFETY: a table the host keeps while the plugin lives, long enough for `$f` (its draft was checked)
        (!$table.is_null()).then(|| unsafe { (*$table).$f }).flatten().map(|f| unsafe { f($($arg),*) })
    };
}

/// A path from the system's own bytes (UTF-8 on Windows).
fn path(bytes: &CStr) -> PathBuf {
    #[cfg(unix)]
    let path = <std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(bytes.to_bytes());
    #[cfg(not(unix))]
    let path = bytes.to_string_lossy().into_owned();
    PathBuf::from(path)
}

impl Host {
    pub fn new(host: *const clap_host) -> Self {
        Self { host, assets: std::ptr::null(), draft: 0, log: std::ptr::null(), state: std::ptr::null() }
    }

    /// Looks the host's extensions up: from the plugin's `init` on.
    pub fn connect(&mut self) {
        let extension = |id: &CStr| ask!(self.host, get_extension, self.host, id.as_ptr()).unwrap_or(std::ptr::null());
        self.log = extension(CLAP_EXT_LOG).cast();
        self.state = extension(CLAP_EXT_STATE).cast();
        let drafts = [
            (5, ids::OSCAIRN_EXT_ASSETS),
            (4, ids::OSCAIRN_EXT_ASSETS_DRAFT_4),
            (3, ids::OSCAIRN_EXT_ASSETS_DRAFT_3),
            (2, ids::OSCAIRN_EXT_ASSETS_DRAFT_2),
        ];
        let found = drafts.into_iter().map(|(draft, id)| (draft, extension(id))).find(|(_, t)| !t.is_null());
        if let Some((draft, table)) = found {
            (self.draft, self.assets) = (draft, table.cast());
        }
    }

    pub fn log(&self, severity: clap_log_severity, message: &str) {
        let text = CString::new(message.replace('\0', "")).unwrap_or_default();
        if ask!(self.log, log, self.host, severity, text.as_ptr()).is_none() {
            eprintln!("Oscairn Sampler: {message}");
        }
    }
    pub fn mark_dirty(&self) {
        let _ = ask!(self.state, mark_dirty, self.host);
    }
    /// Any thread: the host processes again (it does not while the plugin sleeps).
    pub fn request_process(&self) {
        let _ = ask!(self.host, request_process, self.host);
    }
    /// Any thread: the host calls `on_main_thread`.
    pub fn request_callback(&self) {
        let _ = ask!(self.host, request_callback, self.host);
    }

    /// Whether the host resolves assets at all.
    pub fn resolves(&self) -> Result<(), String> {
        // SAFETY: as in `ask`; every draft has `resolve`
        let has = !self.assets.is_null() && unsafe { (*self.assets).resolve }.is_some();
        if has {
            Ok(())
        } else {
            Err("the host offers no oscairn.assets to resolve samples".into())
        }
    }

    fn resolve(&self, library: &str, path: &str, sha256: &str) -> Result<PathBuf, String> {
        let mut r = reference(library, path, sha256);
        answer(|local, n, message, m| ask!(self.assets, resolve, self.host, &mut r, local, n, message, m))
    }

    /// The file of an installed waveform, `waveform:<id>`. An id names it wherever it is installed: no library.
    pub fn waveform(&self, reference: &str) -> Result<PathBuf, String> {
        self.resolve("", reference, reference.split_once(':').map_or("", |(_, id)| id))
    }

    /// A sample: `sample:<id>`, which the host finds in a pack, or a path from `base`, a one-sample pack.
    pub fn sample(&self, name: &str, base: &Base) -> Result<Found, String> {
        if let Some(id) = sample_id(name.as_bytes()) {
            let mut at = oscairn_sample_location::default();
            let r = reference("", name, &name["sample:".len()..]);
            let file = if self.draft < 4 {
                None
            } else {
                // SAFETY: as in `ask`; draft 4 has `resolve_sample`
                unsafe { (*self.assets).resolve_sample }
            };
            let find = file.ok_or("the host cannot resolve sample references (oscairn.assets draft 4)")?;
            // SAFETY: the host's function, given what its header asks for
            let file =
                answer(|local, n, message, m| Some(unsafe { find(self.host, &r, local, n, &mut at, message, m) }))?;
            return Found::at(&file, at.offset, &id, at.length, at.preload);
        }
        if base.library.is_empty() {
            return Err("a sample path needs a base asset reference".into());
        }
        let path = in_folder(&base.path, name);
        if path.len() >= oscairn_asset_ref::default().path.len() {
            return Err("sample path too long".into());
        }
        Found::only(&self.resolve(&base.library, &path, "")?)
    }

    /// The models installed: the host's library items, or for a host without them the items beside the plugin.
    pub fn models(&self) -> Models {
        let mut refused = Vec::new();
        let has_items = self.draft >= 5 && {
            // SAFETY: as in `ask`; draft 5 has both
            unsafe { (*self.assets).item_count.is_some() && (*self.assets).item_get.is_some() }
        };
        let models = if has_items {
            let format = CString::new(models::FORMAT).unwrap_or_default();
            let count = ask!(self.assets, item_count, self.host, format.as_ptr(), models::VERSION).unwrap_or(0);
            let items = (0..count.min(OSCAIRN_ITEMS_MAX as _)).map_while(|i| {
                let mut item = oscairn_item::default();
                ask!(self.assets, item_get, self.host, i, &mut item)?.then_some(item)
            });
            Models::from_items(items.filter_map(|i| item_file(&i)), &mut refused)
        } else {
            let plugin = PLUGIN_PATH.lock().unwrap_or_else(PoisonError::into_inner).clone();
            match plugin.as_deref().and_then(Path::parent).filter(|dir| !dir.as_os_str().is_empty()) {
                Some(dir) => Models::from_folder(&dir.join("Items").join(models::FORMAT), &mut refused),
                None => Models::default(),
            }
        };
        for why in refused {
            self.log(CLAP_LOG_WARNING, &format!("model refused: {why}"));
        }
        models
    }
}

/// An item's id, hash and file, when it is one this version reads.
fn item_file(item: &oscairn_item) -> Option<(String, String, PathBuf)> {
    let (id, sha256) = (fixed_text(&item.id)?, fixed_text(&item.sha256)?);
    fixed_text(&item.path).filter(|p| !p.is_empty() && item.version <= models::VERSION)?;
    Some((id, sha256, fixed_path(&item.path)?))
}

/// The path in a fixed field.
pub fn fixed_path(field: &[c_char]) -> Option<PathBuf> {
    // SAFETY: the same bytes, read as unsigned ones
    let bytes = unsafe { std::slice::from_raw_parts(field.as_ptr().cast::<u8>(), field.len()) };
    CStr::from_bytes_until_nul(bytes).ok().map(path)
}

/// The path a host gave as a string.
///
/// # Safety
/// `s` is a NUL-terminated string.
pub unsafe fn given_path(s: *const c_char) -> PathBuf {
    path(unsafe { CStr::from_ptr(s) })
}

pub fn reference(library: &str, path: &str, sha256: &str) -> oscairn_asset_ref {
    let mut r = oscairn_asset_ref::default();
    copy(library, &mut r.library);
    copy(path, &mut r.path);
    copy(sha256, &mut r.sha256);
    r
}

/// A path the host answers with, or its reason against it. `f`: the path's buffer and size, the message's, and whether
/// it could.
fn answer(f: impl FnOnce(*mut c_char, u32, *mut c_char, u32) -> Option<bool>) -> Result<PathBuf, String> {
    let (mut local, mut message) = ([0; 4096], [0; 256]);
    if f(local.as_mut_ptr(), local.len() as u32, message.as_mut_ptr(), message.len() as u32) == Some(true) {
        return fixed_path(&local).ok_or("cannot resolve: the host gave no path".into());
    }
    Err(format!("cannot resolve: {}", fixed_text(&message).unwrap_or_default()))
}
