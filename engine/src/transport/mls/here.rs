// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! Which delivery server a device talks to.
//!
//! Real builds: always the network one ([`HttpDs`]). With the `mls-local`
//! test feature, the server address "local" means our delivery server code
//! running inside the same page (no network at all); the people living in
//! it are in crate::local_world. Every message still goes the real way:
//! sealed by the sender's MLS group, through the server code, opened by the
//! other side. In the browser the server's data is kept in the page's
//! storage, so a reload keeps it.
use burumy_mls::{DsApi, DsErr, HttpDs};
use burumy_mls_proto::*;

#[cfg(feature = "mls-local")]
pub use local::{LOCAL, ds, save};

pub enum Server {
    Http(HttpDs),
    #[cfg(feature = "mls-local")]
    Here(std::sync::Arc<burumy_ds::Ds>),
}

/// The server for an address ("local" = the one inside this page).
pub async fn server_for(addr: &str) -> anyhow::Result<Server> {
    #[cfg(feature = "mls-local")]
    if addr == LOCAL {
        return Ok(Server::Here(local::ds().await?));
    }
    Ok(Server::Http(super::ds_for(addr)?))
}

#[cfg(feature = "mls-local")]
fn code(x: burumy_ds::DsError) -> DsErr {
    use burumy_ds::DsError as E;
    let epoch = if let E::Conflict(n) = x { Some(n) } else { None };
    let code = match x {
        E::Bad(_) => 400,
        E::Forbidden => 403,
        E::NotFound => 404,
        E::Conflict(_) => 409,
        E::Full => 507,
        E::TooMany => 429,
        E::Locked => 423,
    };
    DsErr { code, epoch }
}

macro_rules! both {
    ($($name:ident($req:ty) -> $ok:ty;)*) => {
        impl DsApi for Server {
            $(async fn $name(&self, r: $req) -> Result<$ok, DsErr> {
                match self {
                    Server::Http(h) => h.$name(r).await,
                    #[cfg(feature = "mls-local")]
                    Server::Here(d) => d.$name(r).map(|_x| conv(_x)).map_err(code),
                }
            })*
        }
    };
}

/// The server code answers some calls with more than the engine needs.
trait Conv<T> {
    fn conv(self) -> T;
}
impl<T> Conv<T> for T {
    fn conv(self) -> T {
        self
    }
}
#[cfg(feature = "mls-local")]
impl Conv<()> for u64 {
    fn conv(self) {}
}
#[allow(dead_code)]
fn conv<A: Conv<B>, B>(a: A) -> B {
    a.conv()
}

both! {
    create_queue(CreateQueue) -> CreateQueueOk;
    send(Send) -> ();
    fetch(Fetch) -> FetchOk;
    ack(Ack) -> ();
    publish(Publish) -> ();
    claim(Claim) -> ClaimOk;
    unpublish(Unpublish) -> ();
    backup_put(BackupPut) -> ();
    backup_get(BackupGet) -> BackupGetOk;
    backup_delete(BackupDelete) -> ();
    seq_init(SeqInit) -> SeqOk;
    seq_commit(SeqCommit) -> SeqOk;
    blob_create(BlobCreate) -> ();
    blob_put(BlobPut) -> ();
    blob_get(BlobGet) -> BlobGetOk;
    blob_have(BlobHave) -> BlobHaveOk;
    set_wake(QueueWake) -> ();
    profile_put(ProfilePut) -> ();
    profile_get(ProfileGet) -> ProfileGetOk;
    feed_create(FeedCreate) -> ();
    feed_post(FeedPost) -> ();
    feed_read(FeedRead) -> FetchOk;
    feed_view(FeedView) -> ();
    feed_passes(FeedPasses) -> FeedPassesOk;
    invite_passes(InvitePasses) -> FeedPassesOk;
    feed_react(FeedReact) -> ();
    feed_stats(FeedStats) -> FeedStatsOk;
    uik_get(UikGet) -> UikGetOk;
    report_put(ReportPut) -> ();
    id_token(IdToken) -> IdTokenOk;
    standing(Standing) -> StandingOk;
    notice(NoticeGet) -> NoticeOk;
    addr_put(AddrPut) -> ();
    addr_get(AddrGet) -> AddrGetOk;
    addr_del(AddrDel) -> ();
    addr_search(AddrSearch) -> AddrSearchOk;
    addr_web_put(AddrWebPut) -> ();
    addr_web_get(AddrWebGet) -> AddrWebGetOk;
    addr_web_search(AddrWebSearch) -> AddrWebSearchOk;
    name_check(NameCheck) -> NameCheckOk;
    dir_hide(DirHide) -> ();
    login_put(LoginPut) -> ();
    login_get(LoginGet) -> LoginGetOk;
    login_oprf(LoginOprf) -> LoginOprfOk;
    account_delete(AccountDelete) -> ();
    account_close(AccountClose) -> ();
    queue_delete(QueueDelete) -> ();
    feed_comment(FeedComment) -> FeedCommentOk;
    feed_uncomment(FeedUncomment) -> ();
    feed_comments(FeedComments) -> FetchOk;
}

#[cfg(feature = "mls-local")]
mod local {
    use std::sync::Arc;

    use anyhow::Result;
    use burumy_ds::Ds;
    use tokio::sync::OnceCell;

    /// The server address that means "inside this page".
    pub const LOCAL: &str = "local";
    #[cfg(target_arch = "wasm32")]
    const SAVE_KEY: &str = "burumy-local-ds-v8";

    struct Here {
        ds: Arc<Ds>,
        #[cfg(target_arch = "wasm32")]
        saved: std::sync::Mutex<u64>,
    }
    static HERE: OnceCell<Here> = OnceCell::const_new();

    async fn here() -> Result<&'static Here> {
        HERE.get_or_try_init(async || {
            #[cfg(target_arch = "wasm32")]
            if let Some(b) = super::super::web_store::load(SAVE_KEY).await?
                && let Ok(ds) = Ds::import(&b)
            {
                ds.test_world();
                return Ok(Here { ds: Arc::new(ds), saved: std::sync::Mutex::new(0) });
            }
            // The page's friends have names like "burumy" and sign up together.
            let ds = Ds::new();
            ds.test_world();
            Ok(Here {
                ds: Arc::new(ds),
                #[cfg(target_arch = "wasm32")]
                saved: std::sync::Mutex::new(0),
            })
        })
        .await
    }

    /// The delivery server running in this page.
    pub async fn ds() -> Result<Arc<Ds>> {
        Ok(here().await?.ds.clone())
    }

    /// Browser: keep the server's data in the page's storage when it
    /// changed (the people's phones keep their own, like real phones).
    pub async fn save() {
        #[cfg(target_arch = "wasm32")]
        {
            let Ok(h) = here().await else { return };
            let n = h.ds.change_count();
            if *h.saved.lock().unwrap() == n {
                return;
            }
            let Ok(b) = h.ds.export() else { return };
            if super::super::web_store::save(SAVE_KEY, &b).await.is_ok() {
                *h.saved.lock().unwrap() = n;
            }
        }
    }
}
