// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! Reports (step 8): "this message breaks the rules". Nobody at Burumy can
//! read chats, so the reporter's phone sends what they choose to show: the
//! reported message as their phone has it, plus a note. It is signed with
//! the reporter's identity key (the operator checks it against the phone
//! book, so reports can't be forged in someone's name), padded, and sealed
//! to the operator's report key. The delivery server keeps only the sealed
//! bytes; the operator reads them with `burumy-reports`.
use serde::{Deserialize, Serialize};

use super::*;

const REPORT_PAD: usize = 1024;

/// What the operator sees.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportBody {
    pub reporter: String,
    /// Chat id as the reporter's phone knows it (random; tells the operator
    /// nothing by itself, but ties reports about one chat together).
    pub chat: String,
    pub note: String,
    pub ts: u64,
    /// The reported message (None if this phone no longer has it).
    pub msg: Option<StoredMsg>,
}

/// Sealed form: the body as JSON and the reporter's signature over it.
#[derive(Serialize, Deserialize)]
pub struct SignedReport {
    #[serde(with = "b64")]
    pub body: Vec<u8>,
    #[serde(with = "b64")]
    pub sig: Vec<u8>,
}

impl<D: DsApi> Device<D> {
    /// Report a message to the operator. `op_key` = the operator's report
    /// key (app build setting).
    pub async fn report(&self, chat: &str, msg_id: &str, note: &str, op_key: &[u8]) -> Result<()> {
        if op_key.len() != XWING_PUB_LEN {
            return Err(Error::Other("reports are not set up"));
        }
        let mut msg = self.message(chat, msg_id)?;
        // A big photo etc. stays out (the operator gets the message line).
        if let Some(m) = &mut msg
            && m.body.len() > MAX_REPORT / 2
        {
            m.body.truncate(MAX_REPORT / 2);
        }
        let body = serde_json::to_vec(&ReportBody { reporter: self.user.clone(), chat: chat.to_string(), note: note.to_string(), ts: now(), msg }).map_err(mls)?;
        let sig = self.provider.crypto().sign(SignatureScheme::ED25519, &report_sig_text(&body), &self.uik.0).map_err(mls)?;
        let plain = serde_json::to_vec(&SignedReport { body, sig }).map_err(mls)?;
        let mut padded = (plain.len() as u32).to_be_bytes().to_vec();
        padded.extend_from_slice(&plain);
        padded.resize(padded.len().div_ceil(REPORT_PAD) * REPORT_PAD, 0);
        let ct = self.provider.crypto().hpke_seal(SEAL, op_key, REPORT_INFO, &[], &padded).map_err(mls)?;
        let blob = op_frame(REPORT_MAGIC, ct.kem_output.as_slice(), ct.ciphertext.as_slice());
        if blob.len() > MAX_REPORT {
            return Err(Error::Other("report too big"));
        }
        self.ds.report_put(ReportPut { blob }).await?;
        Ok(())
    }
}
