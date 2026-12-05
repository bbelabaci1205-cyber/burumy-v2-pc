// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! How the engine talks to the delivery server. `HttpDs` is the real one;
//! tests plug the server code in directly.
use burumy_mls_proto::*;

/// A refused request: HTTP-like code (409 = someone else's change won).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("delivery server said {code}")]
pub struct DsErr {
    pub code: u16,
    pub epoch: Option<u64>,
}

#[allow(async_fn_in_trait)]
pub trait DsApi {
    async fn create_queue(&self, r: CreateQueue) -> Result<CreateQueueOk, DsErr>;
    async fn send(&self, r: Send) -> Result<(), DsErr>;
    async fn fetch(&self, r: Fetch) -> Result<FetchOk, DsErr>;
    async fn ack(&self, r: Ack) -> Result<(), DsErr>;
    async fn publish(&self, r: Publish) -> Result<(), DsErr>;
    async fn claim(&self, r: Claim) -> Result<ClaimOk, DsErr>;
    async fn unpublish(&self, r: Unpublish) -> Result<(), DsErr>;
    async fn backup_put(&self, r: BackupPut) -> Result<(), DsErr>;
    async fn backup_get(&self, r: BackupGet) -> Result<BackupGetOk, DsErr>;
    async fn backup_delete(&self, r: BackupDelete) -> Result<(), DsErr>;
    async fn seq_init(&self, r: SeqInit) -> Result<SeqOk, DsErr>;
    async fn seq_commit(&self, r: SeqCommit) -> Result<SeqOk, DsErr>;
    async fn blob_create(&self, r: BlobCreate) -> Result<(), DsErr>;
    async fn blob_put(&self, r: BlobPut) -> Result<(), DsErr>;
    async fn blob_get(&self, r: BlobGet) -> Result<BlobGetOk, DsErr>;
    async fn blob_have(&self, r: BlobHave) -> Result<BlobHaveOk, DsErr>;
    async fn set_wake(&self, r: QueueWake) -> Result<(), DsErr>;
    async fn profile_put(&self, r: ProfilePut) -> Result<(), DsErr>;
    async fn profile_get(&self, r: ProfileGet) -> Result<ProfileGetOk, DsErr>;
    async fn feed_create(&self, r: FeedCreate) -> Result<(), DsErr>;
    async fn feed_post(&self, r: FeedPost) -> Result<(), DsErr>;
    async fn feed_read(&self, r: FeedRead) -> Result<FetchOk, DsErr>;
    async fn feed_view(&self, r: FeedView) -> Result<(), DsErr>;
    async fn feed_react(&self, r: FeedReact) -> Result<(), DsErr>;
    async fn feed_stats(&self, r: FeedStats) -> Result<FeedStatsOk, DsErr>;
    async fn uik_get(&self, r: UikGet) -> Result<UikGetOk, DsErr>;
    async fn report_put(&self, r: ReportPut) -> Result<(), DsErr>;
    async fn id_token(&self, r: IdToken) -> Result<IdTokenOk, DsErr>;
    /// Account standing / appeal (older test servers: not there).
    async fn standing(&self, _r: Standing) -> Result<StandingOk, DsErr> {
        Err(DsErr { code: 404, epoch: None })
    }
    /// The operator's notice (older test servers: none).
    async fn notice(&self, _r: NoticeGet) -> Result<NoticeOk, DsErr> {
        Ok(NoticeOk::default())
    }
    async fn addr_put(&self, r: AddrPut) -> Result<(), DsErr>;
    async fn addr_get(&self, r: AddrGet) -> Result<AddrGetOk, DsErr>;
    async fn addr_del(&self, r: AddrDel) -> Result<(), DsErr>;
    async fn addr_search(&self, r: AddrSearch) -> Result<AddrSearchOk, DsErr>;
    /// A public channel's web page (servers without it say 404).
    async fn addr_web_put(&self, _r: AddrWebPut) -> Result<(), DsErr> {
        Err(DsErr { code: 404, epoch: None })
    }
    async fn addr_web_get(&self, _r: AddrWebGet) -> Result<AddrWebGetOk, DsErr> {
        Err(DsErr { code: 404, epoch: None })
    }
    async fn addr_web_search(&self, _r: AddrWebSearch) -> Result<AddrWebSearchOk, DsErr> {
        Err(DsErr { code: 404, epoch: None })
    }
    /// "아이디로 못 찾게" on or off (servers without it say 404).
    async fn dir_hide(&self, _r: DirHide) -> Result<(), DsErr> {
        Err(DsErr { code: 404, epoch: None })
    }
    /// Servers without it (test doubles) say 404: the app checks locally.
    async fn name_check(&self, _r: NameCheck) -> Result<NameCheckOk, DsErr> {
        Err(DsErr { code: 404, epoch: None })
    }
    /// Log-in by password (servers without it say 404).
    async fn login_put(&self, _r: LoginPut) -> Result<(), DsErr> {
        Err(DsErr { code: 404, epoch: None })
    }
    async fn login_get(&self, _r: LoginGet) -> Result<LoginGetOk, DsErr> {
        Err(DsErr { code: 404, epoch: None })
    }
    /// Password hardening with the server's secret (servers without it say 404).
    async fn login_oprf(&self, _r: LoginOprf) -> Result<LoginOprfOk, DsErr> {
        Err(DsErr { code: 404, epoch: None })
    }
    async fn account_delete(&self, _r: AccountDelete) -> Result<(), DsErr> {
        Err(DsErr { code: 404, epoch: None })
    }
    async fn account_close(&self, _r: AccountClose) -> Result<(), DsErr> {
        Err(DsErr { code: 404, epoch: None })
    }
    async fn call_key(&self, _r: CallKey) -> Result<CallKeyOk, DsErr> {
        Err(DsErr { code: 404, epoch: None })
    }
    async fn call_tickets(&self, _r: CallTickets) -> Result<CallTicketsOk, DsErr> {
        Err(DsErr { code: 404, epoch: None })
    }
    async fn feed_passes(&self, _r: FeedPasses) -> Result<FeedPassesOk, DsErr> {
        Err(DsErr { code: 404, epoch: None })
    }
    /// 404 = a server with no invite rule (claims need no pass).
    async fn invite_passes(&self, _r: InvitePasses) -> Result<FeedPassesOk, DsErr> {
        Err(DsErr { code: 404, epoch: None })
    }
    async fn queue_delete(&self, _r: QueueDelete) -> Result<(), DsErr> {
        Err(DsErr { code: 404, epoch: None })
    }
    async fn feed_comment(&self, r: FeedComment) -> Result<FeedCommentOk, DsErr>;
    async fn feed_uncomment(&self, r: FeedUncomment) -> Result<(), DsErr>;
    async fn feed_comments(&self, r: FeedComments) -> Result<FetchOk, DsErr>;
}

#[cfg(feature = "http")]
pub struct HttpDs {
    base: String,
    http: reqwest::Client,
    /// Step 11: (relay url, the server's OHTTP key config). Every call is
    /// sealed to the server and sent through the relay, so the relay sees
    /// my network address but nothing inside, and the server sees what I
    /// ask but not from which address (RFC 9458).
    relay: Option<(String, Vec<u8>)>,
}

#[cfg(feature = "http")]
impl HttpDs {
    /// `base` like "https://ds.example" (no trailing slash).
    pub fn new(base: &str) -> Self {
        Self { base: base.trim_end_matches('/').into(), http: reqwest::Client::new(), relay: None }
    }
    /// The same server, reached through an Oblivious HTTP relay. `keys` is
    /// the server's key config (application/ohttp-keys, from the app's
    /// build settings: a key fetched from the server itself could be made
    /// different for each phone and so mark it).
    pub fn with_relay(base: &str, relay: &str, keys: &[u8]) -> Result<Self, DsErr> {
        // Check the key config once here, not on every call.
        ohttp::ClientRequest::from_encoded_config_list(keys).map_err(|_| DsErr { code: 400, epoch: None })?;
        Ok(Self { relay: Some((relay.into(), keys.to_vec())), ..Self::new(base) })
    }
    async fn call<Q: serde::Serialize, A: serde::de::DeserializeOwned>(&self, path: &str, q: &Q) -> Result<A, DsErr> {
        if let Some((relay, keys)) = &self.relay {
            let body = serde_json::to_vec(q).map_err(|_| DsErr { code: 400, epoch: None })?;
            let (code, content) = self.through_relay(relay, keys, path, &body).await?;
            if !(200..300).contains(&code) {
                let v: serde_json::Value = serde_json::from_slice(&content).unwrap_or_default();
                return Err(DsErr { code, epoch: v.get("epoch").and_then(|e| e.as_u64()) });
            }
            return serde_json::from_slice(&content).map_err(|_| DsErr { code: 0, epoch: None });
        }
        let r = self
            .http
            .post(format!("{}{path}", self.base))
            .json(q)
            .send()
            .await
            .map_err(|_| DsErr { code: 0, epoch: None })?;
        let code = r.status().as_u16();
        if !(200..300).contains(&code) {
            let v: serde_json::Value = r.json().await.unwrap_or_default();
            return Err(DsErr { code, epoch: v.get("epoch").and_then(|e| e.as_u64()) });
        }
        r.json().await.map_err(|_| DsErr { code: 0, epoch: None })
    }

    /// One POST through the relay: (status, body). Any failure on the way
    /// counts as a network problem (code 0: try again later).
    async fn through_relay(&self, relay: &str, keys: &[u8], path: &str, body: &[u8]) -> Result<(u16, Vec<u8>), DsErr> {
        let net = |_| DsErr { code: 0, epoch: None };
        let authority = self.base.split("://").nth(1).unwrap_or(&self.base).split('/').next().unwrap_or_default();
        let mut m = bhttp::Message::request(b"POST".to_vec(), b"https".to_vec(), authority.as_bytes().to_vec(), path.as_bytes().to_vec());
        m.put_header("content-type", "application/json");
        m.write_content(body);
        let mut plain = vec![];
        m.write_bhttp(bhttp::Mode::KnownLength, &mut plain).map_err(|_| DsErr { code: 400, epoch: None })?;
        let req = ohttp::ClientRequest::from_encoded_config_list(keys).map_err(|_| DsErr { code: 400, epoch: None })?;
        let (sealed, answer) = req.encapsulate(&plain).map_err(|_| DsErr { code: 400, epoch: None })?;
        let r = self.http.post(relay).header("content-type", "message/ohttp-req").body(sealed).send().await.map_err(net)?;
        if !r.status().is_success() {
            return Err(DsErr { code: 0, epoch: None });
        }
        let back = r.bytes().await.map_err(net)?;
        let opened = answer.decapsulate(&back).map_err(|_| DsErr { code: 0, epoch: None })?;
        let mut c = std::io::Cursor::new(&opened[..]);
        let m = bhttp::Message::read_bhttp::<_, std::io::Cursor<&[u8]>>(&mut c).map_err(|_| DsErr { code: 0, epoch: None })?;
        let code = m.control().status().map(|s| s.code()).unwrap_or(0);
        Ok((code, m.content().to_vec()))
    }
}

#[cfg(feature = "http")]
#[derive(serde::Deserialize)]
struct Empty {}

#[cfg(feature = "http")]
impl DsApi for HttpDs {
    async fn create_queue(&self, r: CreateQueue) -> Result<CreateQueueOk, DsErr> {
        self.call("/v0/queue/create", &r).await
    }
    async fn send(&self, r: Send) -> Result<(), DsErr> {
        self.call::<_, Empty>("/v0/send", &r).await.map(|_| ())
    }
    async fn fetch(&self, r: Fetch) -> Result<FetchOk, DsErr> {
        self.call("/v0/queue/fetch", &r).await
    }
    async fn ack(&self, r: Ack) -> Result<(), DsErr> {
        self.call::<_, Empty>("/v0/queue/ack", &r).await.map(|_| ())
    }
    async fn publish(&self, r: Publish) -> Result<(), DsErr> {
        self.call::<_, Empty>("/v0/dir/publish", &r).await.map(|_| ())
    }
    async fn claim(&self, r: Claim) -> Result<ClaimOk, DsErr> {
        self.call("/v0/dir/claim", &r).await
    }
    async fn unpublish(&self, r: Unpublish) -> Result<(), DsErr> {
        self.call::<_, Empty>("/v0/dir/unpublish", &r).await.map(|_| ())
    }
    async fn backup_put(&self, r: BackupPut) -> Result<(), DsErr> {
        self.call::<_, Empty>("/v0/backup/put", &r).await.map(|_| ())
    }
    async fn backup_get(&self, r: BackupGet) -> Result<BackupGetOk, DsErr> {
        self.call("/v0/backup/get", &r).await
    }
    async fn backup_delete(&self, r: BackupDelete) -> Result<(), DsErr> {
        self.call::<_, Empty>("/v0/backup/delete", &r).await.map(|_| ())
    }
    async fn seq_init(&self, r: SeqInit) -> Result<SeqOk, DsErr> {
        self.call("/v0/seq/init", &r).await
    }
    async fn seq_commit(&self, r: SeqCommit) -> Result<SeqOk, DsErr> {
        self.call("/v0/seq/commit", &r).await
    }
    async fn blob_create(&self, r: BlobCreate) -> Result<(), DsErr> {
        self.call::<_, Empty>("/v0/blob/create", &r).await.map(|_| ())
    }
    async fn blob_put(&self, r: BlobPut) -> Result<(), DsErr> {
        self.call::<_, Empty>("/v0/blob/put", &r).await.map(|_| ())
    }
    async fn blob_get(&self, r: BlobGet) -> Result<BlobGetOk, DsErr> {
        self.call("/v0/blob/get", &r).await
    }
    async fn blob_have(&self, r: BlobHave) -> Result<BlobHaveOk, DsErr> {
        self.call("/v0/blob/have", &r).await
    }
    async fn set_wake(&self, r: QueueWake) -> Result<(), DsErr> {
        self.call::<_, Empty>("/v0/queue/wake", &r).await.map(|_| ())
    }
    async fn profile_put(&self, r: ProfilePut) -> Result<(), DsErr> {
        self.call::<_, Empty>("/v0/profile/put", &r).await.map(|_| ())
    }
    async fn profile_get(&self, r: ProfileGet) -> Result<ProfileGetOk, DsErr> {
        self.call("/v0/profile/get", &r).await
    }
    async fn feed_create(&self, r: FeedCreate) -> Result<(), DsErr> {
        self.call::<_, Empty>("/v0/feed/create", &r).await.map(|_| ())
    }
    async fn feed_post(&self, r: FeedPost) -> Result<(), DsErr> {
        self.call::<_, serde_json::Value>("/v0/feed/post", &r).await.map(|_| ())
    }
    async fn feed_read(&self, r: FeedRead) -> Result<FetchOk, DsErr> {
        self.call("/v0/feed/read", &r).await
    }
    async fn feed_view(&self, r: FeedView) -> Result<(), DsErr> {
        self.call::<_, Empty>("/v0/feed/view", &r).await.map(|_| ())
    }
    async fn feed_react(&self, r: FeedReact) -> Result<(), DsErr> {
        self.call::<_, Empty>("/v0/feed/react", &r).await.map(|_| ())
    }
    async fn feed_stats(&self, r: FeedStats) -> Result<FeedStatsOk, DsErr> {
        self.call("/v0/feed/stats", &r).await
    }
    async fn uik_get(&self, r: UikGet) -> Result<UikGetOk, DsErr> {
        self.call("/v0/dir/uik", &r).await
    }
    async fn report_put(&self, r: ReportPut) -> Result<(), DsErr> {
        self.call::<_, Empty>("/v0/report", &r).await.map(|_| ())
    }
    async fn id_token(&self, r: IdToken) -> Result<IdTokenOk, DsErr> {
        self.call("/v0/id/token", &r).await
    }
    async fn standing(&self, r: Standing) -> Result<StandingOk, DsErr> {
        self.call("/v0/account/standing", &r).await
    }
    async fn notice(&self, r: NoticeGet) -> Result<NoticeOk, DsErr> {
        self.call("/v0/notice", &r).await
    }
    async fn addr_put(&self, r: AddrPut) -> Result<(), DsErr> {
        self.call::<_, Empty>("/v0/addr/put", &r).await.map(|_| ())
    }
    async fn addr_get(&self, r: AddrGet) -> Result<AddrGetOk, DsErr> {
        self.call("/v0/addr/get", &r).await
    }
    async fn addr_del(&self, r: AddrDel) -> Result<(), DsErr> {
        self.call::<_, Empty>("/v0/addr/del", &r).await.map(|_| ())
    }
    async fn addr_search(&self, r: AddrSearch) -> Result<AddrSearchOk, DsErr> {
        self.call("/v0/addr/search", &r).await
    }
    async fn addr_web_put(&self, r: AddrWebPut) -> Result<(), DsErr> {
        self.call::<_, Empty>("/v0/addr/web/put", &r).await.map(|_| ())
    }
    async fn addr_web_get(&self, r: AddrWebGet) -> Result<AddrWebGetOk, DsErr> {
        self.call("/v0/addr/web/get", &r).await
    }
    async fn addr_web_search(&self, r: AddrWebSearch) -> Result<AddrWebSearchOk, DsErr> {
        self.call("/v0/addr/web/search", &r).await
    }
    async fn name_check(&self, r: NameCheck) -> Result<NameCheckOk, DsErr> {
        self.call("/v0/name/check", &r).await
    }
    async fn dir_hide(&self, r: DirHide) -> Result<(), DsErr> {
        self.call::<_, Empty>("/v0/dir/hide", &r).await.map(|_| ())
    }
    async fn login_put(&self, r: LoginPut) -> Result<(), DsErr> {
        self.call::<_, Empty>("/v0/login/put", &r).await.map(|_| ())
    }
    async fn login_get(&self, r: LoginGet) -> Result<LoginGetOk, DsErr> {
        self.call("/v0/login/get", &r).await
    }
    async fn login_oprf(&self, r: LoginOprf) -> Result<LoginOprfOk, DsErr> {
        self.call("/v0/login/oprf", &r).await
    }
    async fn account_delete(&self, r: AccountDelete) -> Result<(), DsErr> {
        self.call::<_, Empty>("/v0/account/delete", &r).await.map(|_| ())
    }
    async fn account_close(&self, r: AccountClose) -> Result<(), DsErr> {
        self.call::<_, Empty>("/v0/account/close", &r).await.map(|_| ())
    }
    async fn call_key(&self, r: CallKey) -> Result<CallKeyOk, DsErr> {
        self.call("/v0/call/key", &r).await
    }
    async fn call_tickets(&self, r: CallTickets) -> Result<CallTicketsOk, DsErr> {
        self.call("/v0/call/tickets", &r).await
    }
    async fn feed_passes(&self, r: FeedPasses) -> Result<FeedPassesOk, DsErr> {
        self.call("/v0/feed/passes", &r).await
    }
    async fn invite_passes(&self, r: InvitePasses) -> Result<FeedPassesOk, DsErr> {
        self.call("/v0/dir/invites", &r).await
    }
    async fn queue_delete(&self, r: QueueDelete) -> Result<(), DsErr> {
        self.call::<_, Empty>("/v0/queue/delete", &r).await.map(|_| ())
    }
    async fn feed_comment(&self, r: FeedComment) -> Result<FeedCommentOk, DsErr> {
        self.call("/v0/feed/comment", &r).await
    }
    async fn feed_uncomment(&self, r: FeedUncomment) -> Result<(), DsErr> {
        self.call::<_, Empty>("/v0/feed/uncomment", &r).await.map(|_| ())
    }
    async fn feed_comments(&self, r: FeedComments) -> Result<FetchOk, DsErr> {
        self.call("/v0/feed/comments", &r).await
    }
}
