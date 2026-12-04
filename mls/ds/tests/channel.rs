// Step 9: channels. Admins post; followers read; nobody learns who follows.
mod common;
use std::sync::Arc;

use burumy_ds::Ds;
use burumy_mls::{Device, Event};
use burumy_mls_proto::*;
use common::{Local, mem};

fn posts(ev: &[Event]) -> Vec<String> {
    ev.iter()
        .filter_map(|e| if let Event::ChannelPost { body, .. } = e { Some(String::from_utf8_lossy(body).into_owned()) } else { None })
        .collect()
}

#[tokio::test]
async fn admins_post_followers_read() {
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    let mut c = Device::create("carol", "phone", ds.clone(), mem()).await.unwrap();
    let mut d = Device::create("dave", "phone", ds.clone(), mem()).await.unwrap();

    let admins = a.create_channel().await.unwrap();
    a.add(&admins, &["bob"]).await.unwrap(); // second admin
    b.sync().await.unwrap();
    let link = a.channel_link(&admins).unwrap();
    assert_eq!(b.channel_link(&admins).unwrap(), link);
    let ch = c.follow(&link).unwrap();
    assert_eq!(c.following(), vec![ch.clone()]);

    a.channel_post(&admins, "m.room.message", "오늘 공지".as_bytes()).await.unwrap();
    b.channel_post(&admins, "m.room.message", b"from bob").await.unwrap();
    assert_eq!(posts(&c.sync().await.unwrap()), vec!["오늘 공지", "from bob"]);
    assert!(posts(&c.sync().await.unwrap()).is_empty(), "each post once");

    // A late follower reads the whole channel.
    d.follow(&link).unwrap();
    assert_eq!(posts(&d.sync().await.unwrap()).len(), 2);

    // The server holds only sealed, padded posts.
    let feed = hex::decode(&ch).unwrap();
    let items = server.feed_read(FeedRead { id: feed.clone(), after: 0 }).unwrap().items;
    assert_eq!(items.len(), 2);
    for it in &items {
        assert!(!String::from_utf8_lossy(&it.blob).contains("공지"));
        assert_eq!((it.blob.len() - 8 - 64 - 12 - 16) % 256, 0);
    }

    // A follower has the channel key but not the write key: can't post.
    let forged = FeedPost { id: feed.clone(), blob: items[0].blob[72..].to_vec(), ts: now_secs(), sig: vec![0; 64] };
    assert!(server.feed_post(forged).is_err());

    // Unfollow: no more posts.
    c.unfollow(&ch).unwrap();
    a.channel_post(&admins, "m.room.message", b"later").await.unwrap();
    assert!(posts(&c.sync().await.unwrap()).is_empty());
    assert_eq!(posts(&d.sync().await.unwrap()), vec!["later"]);

    assert!(c.follow("burumy-channel:v0:{}").is_err());
    assert!(c.follow("https://example.com").is_err());
}

#[tokio::test]
async fn views_and_reactions() {
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut c = Device::create("carol", "phone", ds.clone(), mem()).await.unwrap();
    let mut d = Device::create("dave", "phone", ds.clone(), mem()).await.unwrap();
    let mut e = Device::create("erin", "phone", ds.clone(), mem()).await.unwrap();
    let admins = a.create_channel().await.unwrap();
    let link = a.channel_link(&admins).unwrap();
    let ch = c.follow(&link).unwrap();
    d.follow(&link).unwrap();
    e.follow(&link).unwrap();
    a.channel_post(&admins, "m.room.message", b"post one").await.unwrap();
    let seq = c
        .sync()
        .await
        .unwrap()
        .iter()
        .find_map(|x| if let Event::ChannelPost { seq, .. } = x { Some(*seq) } else { None })
        .unwrap();
    d.sync().await.unwrap();
    e.sync().await.unwrap();

    for p in [&c, &d, &e] {
        p.channel_view(&ch, seq).await.unwrap();
    }
    c.channel_react(&ch, seq, Some("👍")).await.unwrap();
    d.channel_react(&ch, seq, Some("👍")).await.unwrap();
    e.channel_react(&ch, seq, Some("🔥")).await.unwrap();
    let st = &a.channel_stats(&ch, &[seq]).await.unwrap()[0];
    assert_eq!(st.views, 3);
    assert_eq!(st.total, 3);
    assert_eq!(st.emoji, vec![("👍".to_string(), 2), ("🔥".to_string(), 1)]);

    // Change mine, then take it back: one slot per person.
    c.channel_react(&ch, seq, Some("🔥")).await.unwrap();
    let st = &e.channel_stats(&ch, &[seq]).await.unwrap()[0];
    assert_eq!(st.emoji, vec![("🔥".to_string(), 2), ("👍".to_string(), 1)]);
    c.channel_react(&ch, seq, None).await.unwrap();
    let st = &e.channel_stats(&ch, &[seq]).await.unwrap()[0];
    assert_eq!(st.total, 2);

    // The server holds no emoji in the clear.
    let raw = server.feed_stats(FeedStats { id: hex::decode(&ch).unwrap(), seqs: vec![seq] }).unwrap();
    for b in &raw.posts[0].blobs {
        assert_eq!(b.len(), REACT_BLOB);
        assert!(!b.windows(4).any(|w| w == "👍".as_bytes() || w == "🔥".as_bytes()));
    }
    // Unknown post: refused.
    assert!(c.channel_view(&ch, 999).await.is_err());
    assert!(c.channel_react(&ch, 999, Some("👍")).await.is_err());
}

#[tokio::test]
async fn comments() {
    use burumy_mls::channel::CommentKey;
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut c = Device::create("carol", "phone", ds.clone(), mem()).await.unwrap();
    let mut d = Device::create("dave", "phone", ds.clone(), mem()).await.unwrap();
    let admins = a.create_channel().await.unwrap();
    let link = a.channel_link(&admins).unwrap();
    let ch = c.follow(&link).unwrap();
    d.follow(&link).unwrap();
    a.channel_post(&admins, "m.room.message", b"post").await.unwrap();
    let seq = c
        .sync()
        .await
        .unwrap()
        .iter()
        .find_map(|x| if let Event::ChannelPost { seq, .. } = x { Some(*seq) } else { None })
        .unwrap();
    d.sync().await.unwrap();

    let n1 = c.channel_comment(&ch, seq, "첫 댓글").await.unwrap();
    let n2 = d.channel_comment(&ch, seq, "second").await.unwrap();
    let list = d.channel_comments(&ch, seq, 0).await.unwrap();
    assert_eq!(list.iter().map(|x| (x.n, x.from.as_str(), x.text.as_str())).collect::<Vec<_>>(), vec![(n1, "carol", "첫 댓글"), (n2, "dave", "second")]);
    assert_eq!(list[0].key, CommentKey::NotMet);
    assert!(list[1].mine && list[1].key == CommentKey::Known);
    // The server sees no names and no text.
    let raw = server.feed_comments(FeedComments { id: hex::decode(&ch).unwrap(), seq, after: 0 }).unwrap();
    for it in &raw.items {
        let t = String::from_utf8_lossy(&it.blob);
        assert!(!t.contains("carol") && !t.contains("second"));
    }

    // Only the writer can delete theirs; the admin can delete anyone's.
    assert!(d.channel_uncomment(&ch, seq, n1).await.is_err());
    c.channel_uncomment(&ch, seq, n1).await.unwrap();
    a.channel_remove_comment(&admins, seq, n2).await.unwrap();
    assert!(c.channel_comments(&ch, seq, 0).await.unwrap().is_empty());

    // A follower posing as someone else (signs with their own key but says
    // "alice"): the signature doesn't match alice's key, so it is left out.
    c.channel_comment(&ch, seq, "real").await.unwrap();
    c.channel_comment_as(&ch, seq, "alice", "I am the admin").await.unwrap();
    // A damaged one is left out too.
    let mut bad = vec![1u8; 300];
    bad[0] = 9;
    server.feed_comment(FeedComment { id: hex::decode(&ch).unwrap(), seq, handle: vec![7; 32], blob: bad, pass: c.channel_pass() }).unwrap();
    assert_eq!(d.channel_comments(&ch, seq, 0).await.unwrap().len(), 1);
}

fn seqs(ev: &[Event]) -> Vec<(u64, String)> {
    ev.iter()
        .filter_map(|e| if let Event::ChannelPost { seq, body, .. } = e { Some((*seq, String::from_utf8_lossy(body).into_owned())) } else { None })
        .collect()
}

/// Private channel: admins see who follows, can make a new link and take
/// someone out (who then can't read, comment or react on new posts).
#[tokio::test]
async fn private_channel() {
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut b = Device::create("bob", "phone", ds.clone(), mem()).await.unwrap();
    let mut c = Device::create("carol", "phone", ds.clone(), mem()).await.unwrap();
    let mut d = Device::create("dave", "phone", ds.clone(), mem()).await.unwrap();
    let mut e = Device::create("erin", "phone", ds.clone(), mem()).await.unwrap();

    let admins = a.create_private_channel().await.unwrap();
    assert!(a.channel_is_private(&admins).unwrap());
    a.add(&admins, &["bob"]).await.unwrap();
    b.sync().await.unwrap();
    let link = a.channel_link(&admins).unwrap();
    assert!(!link.contains("\"key\":\"") || link.contains("\"key\":\"\""), "no channel key in a private link");
    assert!(c.follow(&link).is_err(), "private link needs a request");

    a.channel_post(&admins, "m.room.message", b"p1").await.unwrap();
    let ch = c.join_channel(&link).await.unwrap();
    assert!(!c.channel_let_in(&ch));
    assert!(posts(&c.sync().await.unwrap()).is_empty(), "not let in yet");
    assert!(c.channel_react(&ch, 1, Some("👍")).await.is_err());

    // Alice's phone lets Carol in; both admins see her.
    a.sync().await.unwrap();
    assert_eq!(a.channel_followers(&admins).unwrap(), vec!["carol"]);
    b.sync().await.unwrap();
    assert_eq!(b.channel_followers(&admins).unwrap(), vec!["carol"]);
    assert_eq!(posts(&c.sync().await.unwrap()), vec!["p1"]);
    assert!(c.channel_let_in(&ch));

    // New link: the old one stops working; people already in stay.
    let link2 = a.channel_new_link(&admins).await.unwrap();
    assert_ne!(link2, link);
    d.join_channel(&link).await.unwrap();
    e.join_channel(&link2).await.unwrap();
    a.sync().await.unwrap();
    assert_eq!(a.channel_followers(&admins).unwrap(), vec!["carol", "erin"]);
    assert!(posts(&d.sync().await.unwrap()).is_empty(), "old link: not let in");
    assert!(!d.channel_let_in(&ch));
    assert_eq!(posts(&e.sync().await.unwrap()), vec!["p1"]);

    // Take Carol out: new posts are closed to her, open to the rest.
    a.channel_remove_follower(&admins, "carol").await.unwrap();
    assert_eq!(a.channel_followers(&admins).unwrap(), vec!["erin"]);
    a.channel_post(&admins, "m.room.message", b"p2").await.unwrap();
    assert!(posts(&c.sync().await.unwrap()).is_empty(), "removed: can't read new posts");
    let got = seqs(&e.sync().await.unwrap());
    assert_eq!(got.iter().map(|x| x.1.as_str()).collect::<Vec<_>>(), vec!["p2"]);
    let p2 = got[0].0;
    assert_eq!(posts(&a.sync().await.unwrap()), vec!["p2"], "admin reads with the new key");
    b.sync().await.unwrap();
    b.channel_post(&admins, "m.room.message", b"p3").await.unwrap();
    assert_eq!(posts(&e.sync().await.unwrap()), vec!["p3"], "other admins post with the new key");

    // Her comments and reactions on the new post (old key) don't count;
    // the ones of people still in do.
    c.channel_comment(&ch, p2, "still here?").await.unwrap();
    c.channel_react(&ch, p2, Some("😡")).await.unwrap();
    e.channel_comment(&ch, p2, "hi").await.unwrap();
    e.channel_react(&ch, p2, Some("👍")).await.unwrap();
    let list = e.channel_comments(&ch, p2, 0).await.unwrap();
    assert_eq!(list.iter().map(|x| x.text.as_str()).collect::<Vec<_>>(), vec!["hi"]);
    let st = e.channel_stats(&ch, &[p2]).await.unwrap();
    assert_eq!(st[0].emoji, vec![("👍".to_string(), 1)]);
    // On the old post (which she could read) her comment still shows.
    c.channel_comment(&ch, 1, "old one").await.unwrap();
    assert_eq!(e.channel_comments(&ch, 1, 0).await.unwrap().len(), 1);

    // She can't come back with the current link either.
    c.join_channel(&link2).await.unwrap();
    a.sync().await.unwrap();
    assert_eq!(a.channel_followers(&admins).unwrap(), vec!["erin"]);
    a.channel_post(&admins, "m.room.message", b"p4").await.unwrap();
    assert!(posts(&c.sync().await.unwrap()).is_empty());

    // A public channel has no follower list or link change.
    let public = a.create_channel().await.unwrap();
    assert!(a.channel_new_link(&public).await.is_err());
    assert!(a.channel_remove_follower(&public, "erin").await.is_err());
}

fn now_secs() -> u64 {
    burumy_ds::now_secs()
}

mod hex {
    pub fn decode(s: &str) -> Option<Vec<u8>> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
    }
}

#[tokio::test]
async fn one_address_cant_inflate_views() {
    // 실전 시험 2026-12-02 D3: 1000 calls from one network address were
    // 1000 views. Now at most VIEWS_PER_ADDRESS per post per hour.
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut c = Device::create("carol", "phone", ds.clone(), mem()).await.unwrap();
    let admins = a.create_channel().await.unwrap();
    let ch = c.follow(&a.channel_link(&admins).unwrap()).unwrap();
    a.channel_post(&admins, "m.room.message", b"post").await.unwrap();
    let seq = c.sync().await.unwrap().iter().find_map(|x| if let Event::ChannelPost { seq, .. } = x { Some(*seq) } else { None }).unwrap();
    let id: Vec<u8> = (0..ch.len()).step_by(2).map(|i| u8::from_str_radix(&ch[i..i + 2], 16).unwrap()).collect();
    for _ in 0..1000 {
        server.feed_view_from(burumy_mls_proto::FeedView { id: id.clone(), seq, pass: None }, Some("203.0.113.9")).unwrap();
    }
    server.feed_view_from(burumy_mls_proto::FeedView { id: id.clone(), seq, pass: None }, Some("198.51.100.7")).unwrap();
    let st = &a.channel_stats(&ch, &[seq]).await.unwrap()[0];
    assert_eq!(st.views, burumy_ds::VIEWS_PER_ADDRESS as u64 + 1);
}

/// Posts are kept on the follower's phone (history, paging), "state:" posts
/// give the channel's name to people outside the admins' chat, a deletion
/// post takes a post off, and unfollowing forgets them.
#[tokio::test]
async fn posts_kept_on_the_phone() {
    let server = Arc::new(Ds::new());
    let ds = Local(server.clone());
    let mut a = Device::create("alice", "phone", ds.clone(), mem()).await.unwrap();
    let mut c = Device::create("carol", "phone", ds.clone(), mem()).await.unwrap();
    let admins = a.create_channel().await.unwrap();
    let ch = a.channel_of_chat(&admins).unwrap();
    assert_eq!(a.chat_of_channel(&ch).as_deref(), Some(admins.as_str()));
    a.channel_post(&admins, "state:m.room.name", r#"{"name":"한강 러닝"}"#.as_bytes()).await.unwrap();
    let one = a.channel_post(&admins, "m.room.message", br#"{"body":"one"}"#).await.unwrap();
    a.channel_post(&admins, "m.room.message", br#"{"body":"two"}"#).await.unwrap();
    c.follow(&a.channel_link(&admins).unwrap()).unwrap();
    c.sync().await.unwrap();
    assert_eq!(c.channel_state(&ch, "m.room.name").unwrap().unwrap(), r#"{"name":"한강 러닝"}"#.as_bytes().to_vec());
    let kept = c.channel_posts(&ch, 0, 10).unwrap();
    assert_eq!(kept.iter().map(|(_, p)| p.id.as_str()).collect::<Vec<_>>().len(), 2);
    assert_eq!(kept[0].1.id, one);
    assert_eq!(c.channel_posts(&ch, kept[1].0, 10).unwrap().len(), 1);
    a.channel_post(&admins, "m.room.redaction", format!(r#"{{"redacts":"${one}"}}"#).as_bytes()).await.unwrap();
    c.sync().await.unwrap();
    let gone = c.channel_post_by_id(&ch, &one).unwrap().unwrap();
    assert!(gone.redacted && gone.body == b"{}");
    // The admin's own phone keeps them too.
    a.sync().await.unwrap();
    assert_eq!(a.channel_posts(&ch, 0, 10).unwrap().len(), 2);
    c.unfollow(&ch).unwrap();
    assert!(c.channel_posts(&ch, 0, 10).unwrap().is_empty());
}
