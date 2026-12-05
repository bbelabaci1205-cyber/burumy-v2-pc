// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// The v2 preview's chats (demo/world.dart) as a script for the new-engine
// test page (mls_main.dart): the people in those chats live in the page as
// phones of their own and send everything for real (engine local_world.rs).
// Only the shape is turned around here; what each step means is in the
// engine. Steps keep the preview's time order, so the newest chat ends up
// on top like in the preview.
import 'dart:convert';
import 'dart:typed_data';

import '../core/app_state.dart';
import '../core/backend.dart';
import 'demo_backend.dart';

/// What the engine gets: the script (JSON) and one blob all media points into.
typedef WorldScript = ({String json, Uint8List media});

/// Kinds the script can't send yet (counted, so the gaps stay visible).
final skippedKinds = <String, int>{};

/// Chats added to the preview after the first new-engine worlds were
/// played: an older world gets them too (see [mlsWorldScript], 'catch_up').
const lateRooms = {'!trip-topics', '!study-topics'};

/// The preview's on-device settings that point at chats (folders, where
/// the topic tabs sit), with each chat's id swapped for its name: the
/// new-engine chats get ids of their own, so the app looks them up by
/// name once they are there ([MlsDemoPrefs]).
Map<String, Object> mlsDemoPrefs(FakeBackend b) {
  String nameOf(String key) => b.names[key] ?? key;
  List<String> names(Object? ids) => [for (final id in (ids as List? ?? const [])) nameOf('$id')];
  List<Object> folders;
  try {
    folders = [
      for (final f in jsonDecode(b.prefs['folders'] ?? '[]') as List)
        {...(f as Map<String, dynamic>), 'include': names(f['include']), 'exclude': names(f['exclude'])},
    ];
  } catch (_) {
    folders = const [];
  }
  return {
    'folders': folders,
    if (b.prefs['all_pos'] != null) 'all_pos': b.prefs['all_pos']!,
    'topic_bar': [
      for (final e in b.prefs.entries)
        if (e.key.startsWith('topic_bar:') && e.value == '1') nameOf(e.key.substring(10)),
    ],
  };
}

/// Puts [mlsDemoPrefs] on this phone once its chats are there: folders
/// (Eric 2026-12-03: "폴더 나누는 기능도") and topic tabs on top. Done once
/// per account (the person's own changes stay); chats not there after a few
/// minutes are left out.
class MlsDemoPrefs {
  MlsDemoPrefs(this.plan);
  final Map<String, Object> plan;
  static const doneKey = 'mls_demo_prefs';
  final _firstTry = <String, DateTime>{};

  /// True when done (now or before).
  Future<bool> apply(AppState s, {DateTime? now}) async {
    if (!s.backend.loggedIn || s.pref(doneKey, '') == '1') return true;
    final t = now ?? DateTime.now();
    final user = s.backend.userId ?? '';
    final first = _firstTry.putIfAbsent(user, () => t);
    final late = t.difference(first) > const Duration(minutes: 6);
    // Group names first: a 1:1 chat named like a group never wins.
    final byName = <String, String>{};
    for (final c in s.chats) {
      if (!c.isDirect) byName.putIfAbsent(c.name, () => c.roomId);
    }
    for (final c in s.chats) {
      byName.putIfAbsent(c.name, () => c.roomId);
    }
    final wanted = <String>{
      for (final f in plan['folders'] as List? ?? const []) ...[...(f as Map)['include'] as List, ...f['exclude'] as List].cast<String>(),
      ...(plan['topic_bar'] as List? ?? const []).cast<String>(),
    };
    if (!late && !wanted.every(byName.containsKey)) return false;
    List<String> ids(Object? names) => [
      for (final n in (names as List? ?? const [])) ?byName[n],
    ];
    // My own folders stay; the preview's come after them.
    final mine = <dynamic>[];
    try {
      mine.addAll(jsonDecode(s.pref('folders', '[]')) as List);
    } catch (_) {}
    final have = {for (final f in mine) (f as Map)['id']};
    final add = [
      for (final f in plan['folders'] as List? ?? const [])
        if (!have.contains((f as Map)['id'])) {...f, 'include': ids(f['include']), 'exclude': ids(f['exclude'])},
    ];
    if (add.isNotEmpty) await s.setPref('folders', jsonEncode([...mine, ...add]));
    if (plan['all_pos'] case final String pos when mine.isEmpty) await s.setPref('all_pos', pos);
    for (final id in ids(plan['topic_bar'])) {
      await s.setPref('topic_bar:$id', '1');
    }
    await s.setPref(doneKey, '1');
    return true;
  }
}

/// [late]: messages added to the preview after worlds were first played
/// (an older world gets them once too).
WorldScript mlsWorldScript(FakeBackend b, {List<int> photo = const [], Set<String> late = const {}}) {
  skippedKinds.clear();
  final blob = BytesBuilder(copy: false);
  final mediaAt = <String, List<Object>>{};
  List<Object> media(List<int> bytes, String mime) {
    final key = '${bytes.length}:${_hash(bytes)}:$mime';
    return mediaAt[key] ??= () {
      final at = blob.length;
      blob.add(bytes);
      return <Object>[at, bytes.length, mime];
    }();
  }

  final names = <String, String>{};
  void person(String user, String? name, {bool chatName = false}) {
    final u = _user(user);
    if (u == 'me') return;
    if (name != null && name.isNotEmpty && !name.startsWith('@')) {
      // A 1:1 chat's title is that person's name; otherwise the first real
      // name seen (not just the ID again).
      if (chatName || names[u] == null || names[u] == u) names[u] = name;
    } else {
      names.putIfAbsent(u, () => u);
    }
  }

  final rooms = <String, Object>{};
  // One 1:1 chat per person in the engine: a second preview chat with the
  // same ID gets a person of its own.
  final dmPeers = <String>{};
  final ops = <(DateTime, int, Map<String, Object?>)>[];
  var order = 0;
  void add(DateTime t, Map<String, Object?> op) => ops.add((t, order++, op));

  for (final e in b.rooms.entries) {
    final key = e.key;
    final msgs = e.value;
    // Saved messages (나에게): my own chat, everything in it is mine.
    if (key == 'saved') {
      rooms[key] = {
        'kind': 'saved',
        'by': 'me',
        'with': ['me'],
      };
      for (final m in msgs) {
        final op = _step(b, m, {'room': key, 'from': 'me', 'id': m.id}, media, photo);
        if (op == null) {
          skippedKinds[m.kind] = (skippedKinds[m.kind] ?? 0) + 1;
        } else {
          add(m.time, op);
        }
      }
      continue;
    }
    final channel = b.channels.contains(key), group = b.groups.contains(key) || channel;
    final members = b.roomMembers[key] ?? const <Member>[];
    for (final m in members) {
      person(m.userId, m.name);
    }
    final others = <String>{
      for (final m in members)
        if (_user(m.userId) != 'me') _user(m.userId),
      for (final m in msgs)
        if (!m.mine && _user(m.sender) != 'me') _user(m.sender),
      if (b.peers[key] != null) _user(b.peers[key]!),
    };
    final title = b.names[key] ?? key;
    // A 1:1 chat with nobody in it yet: its person gets an ID of their own.
    if (others.isEmpty) others.add(_user(title.startsWith('@') ? title : 'p${key.hashCode.toUnsigned(20).toRadixString(36)}'));
    // A 1:1 chat stays 1:1: everyone else writing in it (forwarded,
    // imported lines) is that person.
    final swap = <String, String>{};
    if (!group && others.length > 1) {
      final peer = b.peers[key] != null ? _user(b.peers[key]!) : msgs.where((m) => !m.mine).map((m) => _user(m.sender)).first;
      for (final o in others) {
        if (o != peer) swap[o] = peer;
      }
      others
        ..clear()
        ..add(peer);
    }
    final dm = !group;
    if (dm && !dmPeers.add(others.first)) {
      var n = 2;
      while (dmPeers.contains('${others.first}_$n')) {
        n++;
      }
      final o = '${others.first}_$n';
      dmPeers.add(o);
      for (final k in [...swap.keys, others.first]) {
        swap[k] = o;
      }
      others
        ..clear()
        ..add(o);
    }
    // A 1:1 chat's title is normally the person's name; a chat that was
    // given a topic title ("비밀 프로젝트", "중고 거래") keeps the person's
    // real name in the contact list instead.
    final peerId = b.peers[key] ?? (msgs.where((m) => !m.mine).map((m) => m.sender).firstOrNull);
    if (dm) person(others.first, b.directory[peerId] ?? title, chatName: true);
    for (final o in others) {
      person(o, null);
    }
    final owner = members.where((m) => m.role == 'owner').map((m) => _user(m.userId)).firstOrNull;
    final firstOther = msgs.where((m) => !m.mine).map((m) => _user(m.sender)).firstOrNull;
    final by = dm ? others.first : (owner ?? (channel && msgs.isNotEmpty && msgs.first.mine ? 'me' : firstOther ?? others.first));
    final roomPhoto = b.roomPhotos[key];
    rooms[key] = {
      'kind': dm ? 'dm' : (channel ? 'channel' : 'group'),
      if (!dm) 'name': title,
      'by': by,
      'with': ['me', ...others],
      if ((b.abouts[key] ?? '').isNotEmpty) 'about': b.abouts[key],
      if (roomPhoto != null) 'photo': _obj(media(roomPhoto, _mimeOf(roomPhoto))),
    };
    // 주제 (tip 527): the room keeps the list's fingerprint (set by its
    // owner) and an admin's phone hands everyone the encrypted list. An
    // admin other than me sends it (a phone never takes its own notes).
    final topicsPack = b.prefs['topics:$key'];
    final topicsCfg = b.roomConfigs[key]?['topics'];
    if (topicsPack != null && topicsCfg != null && msgs.isNotEmpty) {
      final first = msgs.map((m) => m.time).reduce((a, c) => a.isBefore(c) ? a : c).subtract(const Duration(minutes: 1));
      final admin = members.where((m) => m.role == 'admin' && _user(m.userId) != 'me').map((m) => _user(m.userId)).firstOrNull;
      add(first, {'room': key, 'from': owner ?? by, 'op': 'config', 'key': 'topics', 'value': topicsCfg});
      if (admin != null) add(first, {'room': key, 'from': admin, 'op': 'signal', 'kind': 'room_topics', 'data': jsonDecode(topicsPack)});
    }
    for (final m in msgs) {
      // In a channel only its owner writes (the person's own posts stay theirs).
      var from = m.mine ? 'me' : _user(m.sender);
      from = swap[from] ?? from;
      if (channel && from != 'me' && from != by) from = by;
      final base = {'room': key, 'from': from, 'id': m.id, if (m.topic != null) 'topic': m.topic};
      final op = _step(b, m, base, media, photo);
      if (op == null) {
        skippedKinds[m.kind] = (skippedKinds[m.kind] ?? 0) + 1;
        continue;
      }
      if (op['op'] == 'call') op['to'] = from == 'me' ? (others.firstOrNull ?? by) : 'me';
      add(m.time, op);
      if (m.edited && m.firstBody != null && op['op'] == 'text') {
        op['body'] = m.firstBody;
        add(m.editedAt ?? m.time, {'room': key, 'from': from, 'op': 'edit', 'to': m.id, 'body': m.body});
      }
      // Reactions: mine, then the others in the chat (not the sender).
      final reactors = others.where((o) => o != from).toList();
      for (final r in m.reactions) {
        var left = r.count;
        if (r.mine != null) {
          add(m.time, {'room': key, 'from': 'me', 'op': 'react', 'to': m.id, 'key': r.key});
          left--;
        }
        for (final o in reactors.take(left)) {
          add(m.time, {'room': key, 'from': o, 'op': 'react', 'to': m.id, 'key': r.key});
        }
      }
      // Poll votes by the people named in it.
      final poll = m.poll;
      if (poll != null) {
        for (var i = 0; i < poll.options.length; i++) {
          for (final w in poll.options[i].who) {
            final u = _user(w);
            if (u == 'me' || u == from || !others.contains(u)) continue;
            add(m.time, {
              'room': key,
              'from': u,
              'op': 'vote',
              'to': m.id,
              'choices': ['a$i'],
            });
          }
        }
      }
    }
    // Nothing the script can send yet (or no messages): the chat is still
    // made (an empty step only makes it), at its first message's time.
    if (!ops.any((o) => o.$3['room'] == key)) {
      add(msgs.isEmpty ? DateTime(2000) : msgs.first.time, {'room': key, 'from': by, 'op': ''});
    }
    // My own list settings for the chat (고정 · 보관 · 알림 끔).
    final pinned = b.pinnedChats.contains(key), archived = b.archivedChats.contains(key), muted = b.mutedChats.contains(key);
    if (pinned || archived || muted) {
      add(DateTime(2100), {'room': key, 'from': 'me', 'op': 'chat', 'pinned': pinned, 'archived': archived, 'muted': muted});
    }
    // Pinned messages: pinned by whoever made the chat.
    for (final id in b.pins[key] ?? const <String>[]) {
      if (msgs.any((m) => m.id == id)) add(DateTime(2100), {'room': key, 'from': by, 'op': 'pin', 'to': id});
    }
  }
  // 들어오기 전 퀴즈 (2026-12-05): someone else's group with the join
  // helper on, which a friend's link in a chat points to. Made by that
  // friend (their phone in the page is the admin's phone that checks the
  // answers and lets the person in); the person is not in it.
  for (final e in b.outside.entries) {
    final cfg = b.roomConfigs[e.value.roomId];
    if (cfg == null || !GateSettings.from(cfg).on) continue;
    final key = 'gate:${e.key}';
    final by = _user(b.rooms.values.expand((ms) => ms).where((m) => !m.mine && (m.body ?? '').contains('/c/${e.key}')).map((m) => m.sender).firstOrNull ?? '@sujin:test');
    person(by, null);
    rooms[key] = {
      'kind': 'group',
      'name': e.value.name,
      'by': by,
      'with': [by],
      if (e.value.about.isNotEmpty) 'about': e.value.about,
    };
    var i = 0;
    for (final op in [
      {'op': 'public_link', 'code': e.key},
      {'op': 'approval'},
      {'op': 'config', 'key': 'join_questions', 'value': cfg['join_questions']},
      {'op': 'config', 'key': 'gate', 'value': cfg['gate']},
    ]) {
      add(DateTime(2000), {'room': key, 'from': by, ...op, 'catch_up': '$key#${i++}'});
    }
  }
  // Stories and friend-feed posts (times are from the real now, kept so).
  final now = DateTime.now();
  for (final st in b.storyList) {
    // My own post has no chat; it rides on any chat I am in (the engine
    // posts a 'from: me' story to all my friends, not to that chat).
    final roomKey = st.mine && !rooms.containsKey(st.roomId) && rooms.isNotEmpty ? rooms.keys.first : st.roomId;
    if (!rooms.containsKey(roomKey)) {
      skippedKinds['story'] = (skippedKinds['story'] ?? 0) + 1;
      continue;
    }
    var bytes = b.files[st.eventId] ?? const <int>[];
    if (bytes.isEmpty && st.kind == 'image') bytes = photo;
    final text = st.kind == 'text' || bytes.isEmpty;
    if (text && !st.feed) {
      skippedKinds['story'] = (skippedKinds['story'] ?? 0) + 1;
      continue;
    }
    final mime = text ? '' : (st.kind == 'video' ? 'video/mp4' : _mimeOf(bytes));
    final plan = rooms[roomKey] as Map;
    final from = st.mine ? 'me' : _user(st.sender);
    add(DateTime(2100), {
      'room': roomKey,
      // A friend's story comes from the 1:1 chat's person; a group's own
      // story from whoever made the group.
      'from': st.mine ? 'me' : (plan['kind'] == 'dm' || (st.group && !st.member) ? plan['by'] : from),
      'op': 'story',
      if (!text) 'media': media(bytes, mime),
      'caption': st.caption ?? '',
      'hours': st.feed ? 0 : 24,
      if ((st.extra ?? '').isNotEmpty) 'extra': st.extra,
      'group': st.group && !st.member,
      'member': st.member,
      'ago': now.difference(st.time).inSeconds.clamp(0, 400 * 86400),
    });
  }
  // Communities: made by their owner with everyone in; each chat is added
  // by whoever made it (chats of others the person is not in are made
  // with only that person).
  for (final e in b.communityBook.entries) {
    final c = e.value;
    final members = [for (final m in b.roomMembers[e.key] ?? const <Member>[]) _user(m.userId)];
    for (final m in b.roomMembers[e.key] ?? const <Member>[]) {
      person(m.userId, m.name);
    }
    final owner = c.role == 'owner'
        ? 'me'
        : [
                for (final m in b.roomMembers[e.key] ?? const <Member>[])
                  if (m.role == 'owner') _user(m.userId),
              ].firstOrNull ??
              members.firstOrNull ??
              'me';
    final adds = <(String, String, bool, int?)>[];
    for (final ch in c.chats.entries) {
      final o = b.outsideChats[ch.key];
      if (o != null) {
        final by = _user(o.by);
        person(o.by, null);
        rooms[ch.key] = {
          'kind': o.channel ? 'channel' : 'group',
          'name': o.name,
          'by': by,
          'with': [by],
        };
        add(DateTime(2100), {'room': ch.key, 'from': by, 'op': o.state == 'view' ? 'link' : ''});
        adds.add((ch.key, by, ch.value, o.members));
      } else if (rooms[ch.key] case final Map plan when plan['kind'] != 'dm') {
        adds.add((ch.key, plan['by'] as String, ch.value, null));
      } else {
        skippedKinds['community chat'] = (skippedKinds['community chat'] ?? 0) + 1;
      }
    }
    final everyone = <String>{owner, 'me', ...members, for (final a in adds) a.$2};
    rooms[e.key] = {'kind': 'community', 'name': c.name, 'about': c.about, 'by': owner, 'with': everyone.toList()};
    add(DateTime(2100), {'room': e.key, 'from': owner, 'op': ''});
    // Admins (and whoever adds a hidden chat) get the admin key.
    final admins = <String>{
      for (final m in b.roomMembers[e.key] ?? const <Member>[])
        if (m.role == 'admin') _user(m.userId),
      for (final a in adds)
        if (a.$3) a.$2,
      if (c.role == 'admin') 'me',
    }..remove(owner);
    for (final a in admins) {
      add(DateTime(2100), {'room': e.key, 'from': owner, 'op': 'community_admin', 'user': a});
    }
    for (final a in adds) {
      add(DateTime(2100), {'room': e.key, 'from': a.$2, 'op': 'community_add', 'chat': a.$1, 'hidden': a.$3, if (a.$4 != null) 'members': a.$4});
    }
  }
  // Played chat by chat, the chat whose last message is oldest first, so
  // each chat finishes before the next starts and the newest lands on top:
  // the list no longer reshuffles while the world fills in (실전 시험
  // 2026-12-02). Within a chat: time order, then pins and list settings.
  // Community steps join chats together, so they stay at the very end.
  bool isReal(DateTime t) => t.year > 2000 && t.year < 2100;
  bool global(Map<String, Object?> op) => '${op['op']}'.startsWith('community_');
  final lastOf = <Object?, DateTime>{};
  for (final o in ops) {
    if (!isReal(o.$1) || global(o.$3)) continue;
    final r = o.$3['room'];
    final had = lastOf[r];
    if (had == null || o.$1.isAfter(had)) lastOf[r] = o.$1;
  }
  ops.sort((a, c) {
    final ga = global(a.$3), gc = global(c.$3);
    if (ga != gc) return ga ? 1 : -1;
    if (!ga) {
      final ra = lastOf[a.$3['room']] ?? DateTime(2000), rc = lastOf[c.$3['room']] ?? DateTime(2000);
      final r = ra.compareTo(rc);
      if (r != 0) return r;
      final ka = '${a.$3['room']}', kc = '${c.$3['room']}';
      if (ka != kc) return ka.compareTo(kc);
    }
    final t = a.$1.compareTo(c.$1);
    return t != 0 ? t : a.$2.compareTo(c.$2);
  });
  // Steps a world that was already played (an account made before this
  // script changed) still gets once, after the rest: everything in the
  // chats added later, and the topic list of a group (Eric 2026-12-03: a
  // 과학 동아리 made before 주제 came had no tabs). The engine keeps which
  // ones were done (local_world.rs, Play.done), so nothing comes twice.
  final seenIn = <Object?, int>{};
  for (final o in ops) {
    final op = o.$3, room = op['room'];
    if (lateRooms.contains(room)) {
      final i = seenIn[room] = (seenIn[room] ?? -1) + 1;
      op['catch_up'] = '$room#$i';
    } else if ((op['op'] == 'bubble' && op['kind'] == 'emoji') || late.contains(op['id'])) {
      // 비눗방울 and the import / 사진 제안 samples came 2026-12-03.
      op['catch_up'] = 'late:$room:${op['id']}';
    } else if ((op['op'] == 'config' && op['key'] == 'topics') || (op['op'] == 'signal' && op['kind'] == 'room_topics')) {
      op['catch_up'] = 'topics:$room:${op['op']}';
    }
  }
  // The preview's times, moved so its newest message is "now" when played:
  // each step says how long before that it was sent (seconds).
  final real = ops.map((o) => o.$1).where((t) => t.year > 2000 && t.year < 2100);
  final newest = real.isEmpty ? DateTime(2000) : real.reduce((a, c) => a.isAfter(c) ? a : c);
  for (final o in ops) {
    if (o.$1.year > 2000 && o.$1.year < 2100) o.$3['ago'] = newest.difference(o.$1).inSeconds.clamp(0, 400 * 86400);
  }
  final people = {
    for (final n in names.entries) n.key: {'name': n.value},
  };
  final script = {
    'people': people,
    'rooms': rooms,
    'ops': [for (final o in ops) o.$3],
  };
  return (json: jsonEncode(script), media: blob.takeBytes());
}

Map<String, Object?>? _step(FakeBackend b, Msg m, Map<String, Object?> base, List<Object> Function(List<int>, String) media, List<int> photo) {
  // 비눗방울 (a message sealed in a bubble, 1:1 only): its emoji, photo or
  // voice is the file the preview kept, sent as a bubble again.
  if (m.bubble) {
    final bytes = b.files[m.id] ?? const <int>[];
    if (bytes.isEmpty) return null;
    final kind = switch (m.kind) { 'text' => 'emoji', 'audio' => 'voice', _ => 'photo' };
    final mime = switch (kind) { 'emoji' => 'text/plain', 'voice' => 'audio/ogg', _ => _mimeOf(bytes) };
    return {...base, 'op': 'bubble', 'kind': kind, 'media': media(bytes, mime)};
  }
  switch (m.kind) {
    case 'text':
      if ((m.body ?? '').trim().isEmpty) return null;
      return {
        ...base,
        'op': 'text',
        'body': m.body ?? '',
        if (m.replyTo != null) 'reply': m.replyTo,
        if (m.quote != null) 'quote': m.quote,
        if (m.quoteName != null) 'quote_name': m.quoteName,
      };
    case 'image' || 'video' || 'file':
      var bytes = b.files[m.id] ?? const <int>[];
      final name = (m.body ?? '').isEmpty ? 'file' : m.body!;
      // The preview shows some photos and files without the file itself:
      // the page's sample photo, or a short note as the file.
      if (bytes.isEmpty && m.kind == 'image') bytes = photo;
      if (bytes.isEmpty && m.kind == 'file') bytes = utf8.encode('부루미 미리보기 파일: $name\n');
      if (bytes.isEmpty) return null;
      final mime = _mime(name, m.kind, bytes);
      return {
        ...base,
        'op': 'file',
        'name': name,
        'media': media(bytes, mime),
        if ((m.caption ?? '').isNotEmpty) 'caption': m.caption,
        if (m.captionAbove) 'above': true,
        if (m.viewOnce) 'once': true,
      };
    case 'audio':
      final v = m.voice;
      final ms = v?.duration.inMilliseconds ?? 5000;
      final bytes = b.files[m.id];
      return {
        ...base,
        'op': 'voice',
        'media': media(bytes == null || bytes.isEmpty ? _silentWav(ms) : bytes, bytes == null || bytes.isEmpty ? 'audio/wav' : 'audio/ogg'),
        'ms': ms,
        'wave': v?.waveform ?? const <int>[],
      };
    case 'sticker':
      return {...base, 'op': 'sticker', 'sticker': m.body ?? ''};
    case 'poll':
      final p = m.poll;
      if (p == null) return null;
      final quiz = p.correct == null ? -1 : p.options.indexWhere((o) => o.id == p.correct);
      return {
        ...base,
        'op': 'poll',
        'question': p.question,
        'answers': [for (final o in p.options) o.text],
        'anonymous': p.anonymous,
        'multiple': p.multiple,
        if (quiz >= 0) 'quiz': quiz,
        if (p.explain.isNotEmpty) 'explain': p.explain,
      };
    case 'call':
      final c = m.call;
      if (c == null) return null;
      return {
        ...base,
        'op': 'call',
        'video': c.video,
        'state': c.state == 'declined' ? 'declined' : (c.talked != null ? 'ended' : 'missed'),
        if (c.talked != null) 'secs': c.talked!.inSeconds,
      };
    case 'timer':
      return {...base, 'op': 'timer', 'secs': int.tryParse(m.body ?? '') ?? 0};
    case 'meetup':
      final t = m.meetup;
      if (t == null) return null;
      return {
        ...base,
        'op': 'meetup',
        'title': t.title,
        'starts': t.startsAt.millisecondsSinceEpoch,
        'ends': t.endsAt?.millisecondsSinceEpoch ?? 0,
        'place': t.place ?? '',
      };
    case 'card':
      final c = m.card;
      if (c == null) return null;
      // Files the preview put up (a sticker set, a photo suggestion, an
      // import's parts) go along as bytes; the engine sends them up locked.
      Object? files(Object? v) => switch (v) {
            {'url': final String url} when b.blobs[url] != null => {
                r'$upload': media(b.blobs[url]!, 'application/octet-stream'),
              },
            final Map<Object?, Object?> m => {for (final e in m.entries) e.key: files(e.value)},
            final List<Object?> l => [for (final x in l) files(x)],
            _ => v,
          };
      return {...base, 'op': 'card', 'kind': c.kind, 'data': jsonEncode(files(c.data))};
    default:
      return null;
  }
}

/// '@mina:test' → 'mina' (an ID the server takes: a–z, 0–9, '.', '_', '-').
String _user(String id) {
  final local = (id.startsWith('@') ? id.substring(1).split(':').first : id).toLowerCase();
  final clean = local.replaceAll(RegExp(r'[^a-z0-9._-]'), '_');
  return clean.isEmpty ? 'someone' : clean;
}

Map<String, Object> _obj(List<Object> m) => {'at': m[0], 'len': m[1], 'mime': m[2]};

String _mime(String name, String kind, List<int> bytes) {
  final ext = name.contains('.') ? name.split('.').last.toLowerCase() : '';
  const known = {
    'png': 'image/png',
    'jpg': 'image/jpeg',
    'jpeg': 'image/jpeg',
    'gif': 'image/gif',
    'webp': 'image/webp',
    'mp4': 'video/mp4',
    'mov': 'video/quicktime',
    'pdf': 'application/pdf',
    'mp3': 'audio/mpeg',
    'm4a': 'audio/mp4',
    'zip': 'application/zip',
    'txt': 'text/plain',
  };
  return known[ext] ??
      switch (kind) {
        'image' => _mimeOf(bytes),
        'video' => 'video/mp4',
        _ => 'application/octet-stream',
      };
}

String _mimeOf(List<int> b) {
  if (b.length > 3 && b[0] == 0x89 && b[1] == 0x50) return 'image/png';
  if (b.length > 3 && b[0] == 0xff && b[1] == 0xd8) return 'image/jpeg';
  if (b.length > 3 && b[0] == 0x47 && b[1] == 0x49) return 'image/gif';
  return 'image/jpeg';
}

int _hash(List<int> b) {
  var h = 0x811c9dc5;
  for (final x in b) {
    h = ((h ^ x) * 0x01000193) & 0xffffffff;
  }
  return h;
}

/// A quiet voice message of the right length (the preview's voice
/// messages have a waveform but no sound file).
Uint8List _silentWav(int ms) {
  const rate = 8000;
  final n = (rate * ms / 1000).round().clamp(1, rate * 60);
  final d = ByteData(44 + n);
  void s(int at, String t) {
    for (var i = 0; i < 4; i++) {
      d.setUint8(at + i, t.codeUnitAt(i));
    }
  }

  s(0, 'RIFF');
  d.setUint32(4, 36 + n, Endian.little);
  s(8, 'WAVE');
  s(12, 'fmt ');
  d.setUint32(16, 16, Endian.little);
  d.setUint16(20, 1, Endian.little);
  d.setUint16(22, 1, Endian.little);
  d.setUint32(24, rate, Endian.little);
  d.setUint32(28, rate, Endian.little);
  d.setUint16(32, 1, Endian.little);
  d.setUint16(34, 8, Endian.little);
  s(36, 'data');
  d.setUint32(40, n, Endian.little);
  for (var i = 0; i < n; i++) {
    d.setUint8(44 + i, 128);
  }
  return d.buffer.asUint8List();
}
