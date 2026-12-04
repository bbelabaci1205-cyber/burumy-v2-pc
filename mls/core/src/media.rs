// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! Photos, videos, voice, files (step 6).
//!
//! The phone makes a fresh random key per file, cuts the file into 64 KB
//! pieces, pads the last one, encrypts each piece (ChaCha20-Poly1305, piece
//! number + piece count + file id in the AAD, so pieces can't be swapped,
//! reordered or cut off) and uploads only ciphertext. The returned
//! [`MediaRef`] (id, key, size, hash) goes inside an MLS message, so only chat
//! members can open the file. The server sees: a random id, how many 64 KB
//! pieces, and when. A thumbnail is just a second, small upload.
use openmls_traits::types::AeadType;
use serde::{Deserialize, Serialize};

use super::*;

/// Everything needed to fetch and open one file. Secret (it holds the key):
/// send it only inside a chat message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaRef {
    #[serde(with = "b64")]
    pub id: Vec<u8>,
    #[serde(with = "b64")]
    pub key: Vec<u8>,
    /// Real size in bytes.
    pub size: u64,
    /// SHA-256 of the plain file.
    #[serde(with = "b64")]
    pub sha256: Vec<u8>,
}

impl MediaRef {
    /// How many 64 KB pieces.
    pub fn chunks(&self) -> u32 {
        (self.size as usize).div_ceil(MEDIA_CHUNK).max(1) as u32
    }
}

fn aad(id: &[u8], index: u32, chunks: u32) -> Vec<u8> {
    let mut v = b"burumy media v0".to_vec();
    v.extend_from_slice(id);
    v.extend_from_slice(&index.to_be_bytes());
    v.extend_from_slice(&chunks.to_be_bytes());
    v
}
fn nonce(index: u32) -> [u8; 12] {
    let mut n = [0u8; 12];
    n[8..].copy_from_slice(&index.to_be_bytes());
    n
}

/// One small upload (under 64 KB) without a device yet: the new phone's
/// link card (its mailbox address is too long for a QR that scans well).
pub(crate) async fn upload_small<D: DsApi>(provider: &BurumyProvider, ds: &D, data: &[u8]) -> Result<MediaRef> {
    if data.len() > MEDIA_CHUNK {
        return Err(Error::Other("too big"));
    }
    let rand = provider.rand();
    let crypto = provider.crypto();
    let r = MediaRef {
        id: rand.random_vec(32).map_err(mls)?,
        key: rand.random_vec(32).map_err(mls)?,
        size: data.len() as u64,
        sha256: crypto.hash(HashType::Sha2_256, data).map_err(mls)?,
    };
    let token = rand.random_vec(32).map_err(mls)?;
    ds.blob_create(BlobCreate { id: r.id.clone(), token: token.clone(), chunks: 1 }).await?;
    let mut piece = data.to_vec();
    piece.resize(MEDIA_CHUNK, 0);
    let ct = crypto.aead_encrypt(AeadType::ChaCha20Poly1305, &r.key, &piece, &nonce(0), &aad(&r.id, 0, 1)).map_err(mls)?;
    ds.blob_put(BlobPut { id: r.id.clone(), token, index: 0, data: ct }).await?;
    Ok(r)
}

/// An upload in progress. Keep it (it is secret: it holds the key) to
/// continue after a broken connection with [`Device::upload_continue`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaUpload {
    pub r: MediaRef,
    #[serde(with = "b64")]
    token: Vec<u8>,
    created: bool,
}

impl<D: DsApi> Device<D> {
    /// Encrypt and upload a file. Put the returned ref (as json) in a message.
    pub async fn upload(&self, data: &[u8]) -> Result<MediaRef> {
        let mut u = self.upload_begin(data)?;
        self.upload_continue(&mut u, data).await
    }

    /// Step 1 of an upload that can be continued: makes the key and id (no
    /// network). Save the result, then call `upload_continue` (again after
    /// any failure) with the same file.
    pub fn upload_begin(&self, data: &[u8]) -> Result<MediaUpload> {
        if data.len().div_ceil(MEDIA_CHUNK) > MEDIA_MAX_CHUNKS as usize {
            return Err(Error::Other("file too big (2 GB max)"));
        }
        let rand = self.provider.rand();
        let r = MediaRef {
            id: rand.random_vec(32).map_err(mls)?,
            key: rand.random_vec(32).map_err(mls)?,
            size: data.len() as u64,
            sha256: self.sha(data)?,
        };
        Ok(MediaUpload { r, token: rand.random_vec(32).map_err(mls)?, created: false })
    }

    /// Send the pieces the server doesn't have yet.
    pub async fn upload_continue(&self, u: &mut MediaUpload, data: &[u8]) -> Result<MediaRef> {
        if data.len() as u64 != u.r.size || self.sha(data)? != u.r.sha256 {
            return Err(Error::Other("not the same file"));
        }
        let n = u.r.chunks();
        let (id, token, key) = (u.r.id.clone(), u.token.clone(), u.r.key.clone());
        let mut have = vec![];
        if !u.created {
            match self.ds.blob_create(BlobCreate { id: id.clone(), token: token.clone(), chunks: n }).await {
                // 409: the create went through before the connection broke.
                Ok(()) | Err(DsErr { code: 409, .. }) => {}
                Err(e) => return Err(e.into()),
            }
            u.created = true;
        }
        if let Ok(h) = self.ds.blob_have(BlobHave { id: id.clone(), token: token.clone() }).await {
            have = h.have;
        }
        for i in (0..n).filter(|i| !have.contains(i)) {
            let start = i as usize * MEDIA_CHUNK;
            let mut piece = data[start..(start + MEDIA_CHUNK).min(data.len())].to_vec();
            piece.resize(MEDIA_CHUNK, 0);
            let ct = self
                .provider
                .crypto()
                .aead_encrypt(AeadType::ChaCha20Poly1305, &key, &piece, &nonce(i), &aad(&id, i, n))
                .map_err(mls)?;
            match self.ds.blob_put(BlobPut { id: id.clone(), token: token.clone(), index: i, data: ct }).await {
                Ok(()) | Err(DsErr { code: 409, .. }) => {}
                Err(e) => return Err(e.into()),
            }
        }
        Ok(u.r.clone())
    }

    /// One 64 KB piece (for playing a video while it downloads). Not checked
    /// against the whole-file hash; each piece is still authenticated.
    pub async fn download_piece(&self, r: &MediaRef, index: u32) -> Result<Vec<u8>> {
        let n = r.chunks();
        if index >= n || r.key.len() != 32 {
            return Err(Error::Other("bad piece"));
        }
        let ct = self.ds.blob_get(BlobGet { id: r.id.clone(), index }).await?.data;
        let mut pt = self
            .provider
            .crypto()
            .aead_decrypt(AeadType::ChaCha20Poly1305, &r.key, &ct, &nonce(index), &aad(&r.id, index, n))
            .map_err(|_| Error::Other("file piece was changed"))?;
        if index == n - 1 {
            pt.truncate(r.size as usize - index as usize * MEDIA_CHUNK);
        }
        Ok(pt)
    }

    /// Download and open a file (checks every piece and the whole-file hash).
    pub async fn download(&self, r: &MediaRef) -> Result<Vec<u8>> {
        let sealed = self.download_sealed(r).await?;
        self.open_sealed(r, &sealed)
    }

    /// The file's pieces exactly as the server keeps them (still locked
    /// with the file's key, which only the chat message holds). A phone
    /// keeps this copy to show the file again without the server: deleting
    /// the message, or the chat, leaves the copy unreadable.
    pub async fn download_sealed(&self, r: &MediaRef) -> Result<Vec<u8>> {
        if r.size > MEDIA_MAX_CHUNKS as u64 * MEDIA_CHUNK as u64 || r.key.len() != 32 {
            return Err(Error::Other("bad media ref"));
        }
        let n = r.chunks();
        let mut out = Vec::with_capacity(n as usize * (MEDIA_CHUNK + 16));
        for i in 0..n {
            let ct = self.ds.blob_get(BlobGet { id: r.id.clone(), index: i }).await?.data;
            if ct.len() != MEDIA_CHUNK + 16 {
                return Err(Error::Other("file piece was changed"));
            }
            out.extend_from_slice(&ct);
        }
        Ok(out)
    }

    /// Opens a copy made by [`Device::download_sealed`] (every piece and
    /// the whole-file hash checked again).
    pub fn open_sealed(&self, r: &MediaRef, sealed: &[u8]) -> Result<Vec<u8>> {
        if r.size > MEDIA_MAX_CHUNKS as u64 * MEDIA_CHUNK as u64 || r.key.len() != 32 {
            return Err(Error::Other("bad media ref"));
        }
        let n = r.chunks();
        let piece = MEDIA_CHUNK + 16;
        if sealed.len() != n as usize * piece {
            return Err(Error::Other("file copy is damaged"));
        }
        let mut out = Vec::with_capacity(r.size as usize);
        for (i, ct) in sealed.chunks(piece).enumerate() {
            let i = i as u32;
            let pt = self
                .provider
                .crypto()
                .aead_decrypt(AeadType::ChaCha20Poly1305, &r.key, ct, &nonce(i), &aad(&r.id, i, n))
                .map_err(|_| Error::Other("file piece was changed"))?;
            out.extend_from_slice(&pt);
        }
        out.truncate(r.size as usize);
        if self.sha(&out)? != r.sha256 {
            return Err(Error::Other("file does not match its hash"));
        }
        Ok(out)
    }
}
