// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// The v2 preview's chats (demo/world.dart) as a script for the new-engine
// test page (mls_main.dart): the people in those chats live in the page as
// phones of their own and send everything for real (engine local_world.rs).
// Only the shape is turned around here; what each step means is in the
// engine. Steps keep the preview's time order, so the newest chat ends up
// on top like in the preview.
import 'dart:convert';
import 'dart:typed_data';

import '../core/backend.dart';
import 'demo_backend.dart';

/// What the engine gets: the script (JSON) and one blob all media points into.
typedef WorldScript = ({String json, Uint8List media});

/// Kinds the script can't send yet (counted, so the gaps stay visible).
final skippedKinds = <String, int>{};

WorldScript mlsWorldScript(FakeBackend b, {List<int> photo = const []}) {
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
    if (dm) person(others.first, title, chatName: true);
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
    for (final m in msgs) {
      // In a channel only its owner writes (the person's own posts stay theirs).
      var from = m.mine ? 'me' : _user(m.sender);
      from = swap[from] ?? from;
      if (channel && from != 'me' && from != by) from = by;
      final base = {'room': key, 'from': from, 'id': m.id};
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
  // Stories and friend-feed posts (times are from the real now, kept so).
  final now = DateTime.now();
  for (final st in b.storyList) {
    if (!rooms.containsKey(st.roomId)) {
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
    final plan = rooms[st.roomId] as Map;
    final from = st.mine ? 'me' : _user(st.sender);
    add(DateTime(2100), {
      'room': st.roomId,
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
  ops.sort((a, c) {
    final t = a.$1.compareTo(c.$1);
    return t != 0 ? t : a.$2.compareTo(c.$2);
  });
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
  switch (m.kind) {
    case 'text':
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
      return {...base, 'op': 'card', 'kind': c.kind, 'data': jsonEncode(c.data)};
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
