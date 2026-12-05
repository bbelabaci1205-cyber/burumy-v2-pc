// Shared test glue: the engine talking to the server code directly.
#![allow(dead_code)]
use std::sync::Arc;

use burumy_ds::{Ds, DsError};
use burumy_mls::{DsApi, DsErr};
use burumy_mls_proto::*;

#[derive(Clone)]
pub struct Local(pub Arc<Ds>);

fn e(x: DsError) -> DsErr {
    let code = match x {
        DsError::Bad(_) => 400,
        DsError::Forbidden => 403,
        DsError::NotFound => 404,
        DsError::Conflict(_) => 409,
        DsError::Full => 507,
        DsError::TooMany => 429,
        DsError::Locked => 423,
    };
    let epoch = if let DsError::Conflict(n) = x { Some(n) } else { None };
    DsErr { code, epoch }
}

impl DsApi for Local {
    async fn create_queue(&self, r: CreateQueue) -> Result<CreateQueueOk, DsErr> {
        self.0.create_queue(r).map_err(e)
    }
    async fn send(&self, r: Send) -> Result<(), DsErr> {
        self.0.send(r).map_err(e)
    }
    async fn fetch(&self, r: Fetch) -> Result<FetchOk, DsErr> {
        self.0.fetch(r).map_err(e)
    }
    async fn ack(&self, r: Ack) -> Result<(), DsErr> {
        self.0.ack(r).map_err(e)
    }
    async fn publish(&self, r: Publish) -> Result<(), DsErr> {
        self.0.publish(r).map_err(e)
    }
    async fn claim(&self, r: Claim) -> Result<ClaimOk, DsErr> {
        self.0.claim(r).map_err(e)
    }
    async fn unpublish(&self, r: Unpublish) -> Result<(), DsErr> {
        self.0.unpublish(r).map_err(e)
    }
    async fn dir_hide(&self, r: DirHide) -> Result<(), DsErr> {
        self.0.dir_hide(r).map_err(e)
    }
    async fn backup_put(&self, r: BackupPut) -> Result<(), DsErr> {
        self.0.backup_put(r).map_err(e)
    }
    async fn backup_get(&self, r: BackupGet) -> Result<BackupGetOk, DsErr> {
        self.0.backup_get(r).map_err(e)
    }
    async fn backup_delete(&self, r: BackupDelete) -> Result<(), DsErr> {
        self.0.backup_delete(r).map_err(e)
    }
    async fn login_put(&self, r: LoginPut) -> Result<(), DsErr> {
        self.0.login_put(r).map_err(e)
    }
    async fn login_get(&self, r: LoginGet) -> Result<LoginGetOk, DsErr> {
        self.0.login_get(r).map_err(e)
    }
    async fn login_oprf(&self, r: LoginOprf) -> Result<LoginOprfOk, DsErr> {
        self.0.login_oprf(r).map_err(e)
    }
    async fn account_delete(&self, r: AccountDelete) -> Result<(), DsErr> {
        self.0.account_delete(r).map_err(e)
    }
    async fn account_close(&self, r: AccountClose) -> Result<(), DsErr> {
        self.0.account_close(r).map_err(e)
    }
    async fn call_key(&self, _r: CallKey) -> Result<CallKeyOk, DsErr> {
        self.0.call_key().map_err(e)
    }
    async fn call_tickets(&self, r: CallTickets) -> Result<CallTicketsOk, DsErr> {
        self.0.call_tickets(r).map_err(e)
    }
    async fn feed_passes(&self, r: FeedPasses) -> Result<FeedPassesOk, DsErr> {
        self.0.feed_passes(r).map_err(e)
    }
    async fn invite_passes(&self, r: InvitePasses) -> Result<FeedPassesOk, DsErr> {
        self.0.invite_passes(r).map_err(e)
    }
    async fn queue_delete(&self, r: QueueDelete) -> Result<(), DsErr> {
        self.0.queue_delete(r).map_err(e)
    }
    async fn seq_init(&self, r: SeqInit) -> Result<SeqOk, DsErr> {
        self.0.seq_init(r).map_err(e)
    }
    async fn seq_commit(&self, r: SeqCommit) -> Result<SeqOk, DsErr> {
        self.0.seq_commit(r).map_err(e)
    }
    async fn blob_create(&self, r: BlobCreate) -> Result<(), DsErr> {
        self.0.blob_create(r).map_err(e)
    }
    async fn blob_put(&self, r: BlobPut) -> Result<(), DsErr> {
        self.0.blob_put(r).map_err(e)
    }
    async fn blob_get(&self, r: BlobGet) -> Result<BlobGetOk, DsErr> {
        self.0.blob_get(r).map_err(e)
    }
    async fn blob_have(&self, r: BlobHave) -> Result<BlobHaveOk, DsErr> {
        self.0.blob_have(r).map_err(e)
    }
    async fn set_wake(&self, r: QueueWake) -> Result<(), DsErr> {
        self.0.set_wake(r).map_err(e)
    }
    async fn profile_put(&self, r: ProfilePut) -> Result<(), DsErr> {
        self.0.profile_put(r).map_err(e)
    }
    async fn profile_get(&self, r: ProfileGet) -> Result<ProfileGetOk, DsErr> {
        self.0.profile_get(r).map_err(e)
    }
    async fn feed_create(&self, r: FeedCreate) -> Result<(), DsErr> {
        self.0.feed_create(r).map_err(e)
    }
    async fn feed_post(&self, r: FeedPost) -> Result<(), DsErr> {
        self.0.feed_post(r).map_err(e).map(|_| ())
    }
    async fn feed_read(&self, r: FeedRead) -> Result<FetchOk, DsErr> {
        self.0.feed_read(r).map_err(e)
    }
    async fn feed_view(&self, r: FeedView) -> Result<(), DsErr> {
        self.0.feed_view(r).map_err(e)
    }
    async fn feed_react(&self, r: FeedReact) -> Result<(), DsErr> {
        self.0.feed_react(r).map_err(e)
    }
    async fn feed_stats(&self, r: FeedStats) -> Result<FeedStatsOk, DsErr> {
        self.0.feed_stats(r).map_err(e)
    }
    async fn uik_get(&self, r: UikGet) -> Result<UikGetOk, DsErr> {
        self.0.uik_get(r).map_err(e)
    }
    async fn report_put(&self, r: ReportPut) -> Result<(), DsErr> {
        self.0.report_put(r).map_err(e)
    }
    async fn standing(&self, r: Standing) -> Result<StandingOk, DsErr> {
        self.0.standing(r).map_err(e)
    }
    async fn notice(&self, _r: NoticeGet) -> Result<NoticeOk, DsErr> {
        self.0.notice(_r).map_err(e)
    }
    async fn id_token(&self, r: IdToken) -> Result<IdTokenOk, DsErr> {
        self.0.id_token(r).map_err(e)
    }
    async fn addr_put(&self, r: AddrPut) -> Result<(), DsErr> {
        self.0.addr_put(r).map_err(e)
    }
    async fn addr_get(&self, r: AddrGet) -> Result<AddrGetOk, DsErr> {
        self.0.addr_get(r).map_err(e)
    }
    async fn addr_del(&self, r: AddrDel) -> Result<(), DsErr> {
        self.0.addr_del(r).map_err(e)
    }
    async fn addr_search(&self, r: AddrSearch) -> Result<AddrSearchOk, DsErr> {
        self.0.addr_search(r).map_err(e)
    }
    async fn addr_web_put(&self, r: AddrWebPut) -> Result<(), DsErr> {
        self.0.addr_web_put(r).map_err(e)
    }
    async fn addr_web_get(&self, r: AddrWebGet) -> Result<AddrWebGetOk, DsErr> {
        self.0.addr_web_get(r).map_err(e)
    }
    async fn feed_comment(&self, r: FeedComment) -> Result<FeedCommentOk, DsErr> {
        self.0.feed_comment(r).map_err(e)
    }
    async fn feed_uncomment(&self, r: FeedUncomment) -> Result<(), DsErr> {
        self.0.feed_uncomment(r).map_err(e)
    }
    async fn feed_comments(&self, r: FeedComments) -> Result<FetchOk, DsErr> {
        self.0.feed_comments(r).map_err(e)
    }
}

/// A phone database in memory.
pub fn mem() -> burumy_mls::Db {
    burumy_mls::Db::in_memory("test passphrase").unwrap()
}
