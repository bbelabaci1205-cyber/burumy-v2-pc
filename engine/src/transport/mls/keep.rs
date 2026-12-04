// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! Photos and videos kept on this phone (v2: the Matrix media cache), so a
//! file opens again without the server: in a plane, and after our server
//! drops it (1 year). Each copy is the file's pieces exactly as the server
//! keeps them, still locked with the file's own key, which lives only in
//! the chat message: when a message or a whole chat is erased, its copies
//! can't be opened any more, and the copies are removed too.
//!
//! 저장 공간 settings: [MlsTransport::set_media_keep] (biggest file kept,
//! days since last opened) and a 4 GB ceiling, oldest-opened first out.
//! Browser: no copies (the page's storage is small); files come from the
//! server each time, as before.
use super::*;

/// Most this phone keeps in all (like the Matrix cache).
#[cfg(not(target_arch = "wasm32"))]
const KEEP_MAX_BYTES: u64 = 4 * 1024 * 1024 * 1024;

#[derive(Default)]
pub(super) struct KeepRules {
    pub max_file: Option<u64>,
    pub keep_secs: Option<u64>,
}

fn file_name(r: &MMedia) -> String {
    r.id.iter().map(|b| format!("{b:02x}")).collect()
}

impl MlsTransport {
    #[cfg(not(target_arch = "wasm32"))]
    fn keep_dir(&self) -> PathBuf {
        self.0.path.parent().map(|p| p.join("media")).unwrap_or_else(|| PathBuf::from("media"))
    }

    /// The file, from this phone's copy when there is one, else from the
    /// server (and kept when `keep` and the size rule allow).
    pub(super) async fn keep_or_fetch(&self, r: &MMedia, keep: bool) -> Result<Vec<u8>> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let p = self.keep_dir().join(file_name(r));
            if let Ok(sealed) = std::fs::read(&p) {
                match self.with(async |d| Ok(d.open_sealed(r, &sealed)?)).await {
                    Ok(plain) => {
                        // Opened now: last to go when space runs out.
                        if let Ok(f) = std::fs::File::options().append(true).open(&p) {
                            let _ = f.set_modified(std::time::SystemTime::now());
                        }
                        return Ok(plain);
                    }
                    // A damaged copy: drop it, fetch again.
                    Err(_) => {
                        let _ = std::fs::remove_file(&p);
                    }
                }
            }
            let sealed = self.with(async |d| Ok(d.download_sealed(r).await?)).await?;
            let plain = self.with(async |d| Ok(d.open_sealed(r, &sealed)?)).await?;
            let small_enough = self.0.keep.lock().unwrap().max_file.is_none_or(|m| r.size <= m);
            if keep && small_enough {
                let dir = self.keep_dir();
                if std::fs::create_dir_all(&dir).is_ok() {
                    let tmp = dir.join(format!("{}.part", file_name(r)));
                    if std::fs::write(&tmp, &sealed).is_ok() {
                        let _ = std::fs::rename(&tmp, &p);
                    }
                }
            }
            Ok(plain)
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = keep;
            self.with(async |d| Ok(d.download(r).await?)).await
        }
    }

    pub(super) fn keep_forget(&self, r: &MMedia) {
        #[cfg(not(target_arch = "wasm32"))]
        let _ = std::fs::remove_file(self.keep_dir().join(file_name(r)));
        #[cfg(target_arch = "wasm32")]
        let _ = r;
    }

    /// Removes copies past the rules: not opened for `keep_secs`, bigger
    /// than `max_file`, and the oldest-opened ones over 4 GB.
    pub(super) fn keep_clean(&self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let (max_file, keep_secs) = {
                let k = self.0.keep.lock().unwrap();
                (k.max_file, k.keep_secs)
            };
            let Ok(rd) = std::fs::read_dir(self.keep_dir()) else { return };
            let now = std::time::SystemTime::now();
            let mut left = vec![];
            for e in rd.flatten() {
                let Ok(m) = e.metadata() else { continue };
                let age = m.modified().ok().and_then(|t| now.duration_since(t).ok()).unwrap_or_default().as_secs();
                // A sealed copy is 16 bytes bigger per 64 KB piece.
                let plain = m.len() / (burumy_mls_proto::MEDIA_CHUNK as u64 + 16) * burumy_mls_proto::MEDIA_CHUNK as u64;
                let stale = keep_secs.is_some_and(|k| age > k) || max_file.is_some_and(|mx| plain > mx);
                if stale || e.file_name().to_string_lossy().ends_with(".part") {
                    let _ = std::fs::remove_file(e.path());
                } else {
                    left.push((age, m.len(), e.path()));
                }
            }
            // Over the ceiling: the longest not opened go first.
            left.sort_by(|a, b| b.0.cmp(&a.0));
            let mut total: u64 = left.iter().map(|x| x.1).sum();
            for (_, len, path) in left {
                if total <= KEEP_MAX_BYTES {
                    break;
                }
                let _ = std::fs::remove_file(path);
                total = total.saturating_sub(len);
            }
        }
    }

    /// Every copy (log out, erase everything).
    pub(super) fn keep_drop_all(&self) {
        #[cfg(not(target_arch = "wasm32"))]
        let _ = std::fs::remove_dir_all(self.keep_dir());
    }

    /// The files a chat's messages point to (to drop their copies when the
    /// chat is erased from this phone).
    pub(super) fn media_in(bodies: impl Iterator<Item = Value>) -> Vec<MMedia> {
        fn walk(v: &Value, out: &mut Vec<MMedia>) {
            match v {
                Value::Object(o) => {
                    if let Some(m) = o.get("mls").and_then(|m| serde_json::from_value::<MMedia>(m.clone()).ok()) {
                        out.push(m);
                    }
                    for x in o.values() {
                        walk(x, out);
                    }
                }
                Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
                _ => {}
            }
        }
        let mut out = vec![];
        for b in bodies {
            walk(&b, &mut out);
        }
        out
    }
}
