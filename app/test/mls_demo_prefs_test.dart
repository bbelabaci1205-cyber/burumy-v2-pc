// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// New-engine preview (Eric 2026-12-03): the v2 preview's folders and the
// place of topic tabs come over by chat NAME (the new engine gives chats
// ids of its own), once, and the person's own folders stay.
import 'dart:convert';

import 'package:burumy/core/app_state.dart';
import 'package:burumy/core/backend.dart';
import 'package:burumy/demo/demo_backend.dart';
import 'package:burumy/demo/mls_world.dart';
import 'package:burumy/demo/topics_sample.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

ChatPreview chat(String id, String name, {bool direct = false}) =>
    ChatPreview(roomId: id, name: name, isDirect: direct, encrypted: true, unread: 0);

void main() {
  test('folders and top tabs come over by name, once', () async {
    final w = FakeBackend();
    addTopicsSample(w, true);
    addMoreTopicsSample(w, true);
    w.prefs['folders'] = jsonEncode([
      {'id': 'st-clubs', 'name': '모임', 'kinds': <String>[], 'include': ['!science', '!trip-topics', '!study-topics'], 'exclude': <String>[], 'skip': <String>[], 'emoji': '', 'color': -1},
      {'id': 'st-personal', 'name': '개인', 'kinds': ['contacts'], 'include': <String>[], 'exclude': <String>[], 'skip': <String>[], 'emoji': '', 'color': -1},
    ]);
    final plan = mlsDemoPrefs(w);
    expect((plan['folders'] as List).first['include'], ['과학 동아리', '제주 여행 모임', '코딩 스터디']);
    expect(plan['topic_bar'], ['제주 여행 모임']);

    final phone = FakeBackend();
    await phone.login(id: 'eric', password: 'x');
    final s = AppState(phone, locale: const Locale('ko'));
    await s.setPref('folders', jsonEncode([
      {'id': 'mine', 'name': '내 폴더', 'kinds': ['group'], 'include': <String>[], 'exclude': <String>[], 'skip': <String>[], 'emoji': '', 'color': -1},
    ]));
    final p = MlsDemoPrefs(plan);
    final t0 = DateTime(2026, 12, 3, 9);
    // Chats still coming in: waits.
    s.chats = [chat('!a', '과학 동아리')];
    expect(await p.apply(s, now: t0), isFalse);
    expect(s.pref(MlsDemoPrefs.doneKey, ''), '');
    // All there (a 1:1 chat with the same name never wins over the group).
    s.chats = [chat('!dm', '제주 여행 모임', direct: true), chat('!a', '과학 동아리'), chat('!b', '제주 여행 모임'), chat('!c', '코딩 스터디')];
    expect(await p.apply(s, now: t0.add(const Duration(seconds: 30))), isTrue);
    final folders = jsonDecode(s.pref('folders', '[]')) as List;
    expect([for (final f in folders) f['id']], ['mine', 'st-clubs', 'st-personal'], reason: 'my own folder stays first');
    expect(folders[1]['include'], ['!a', '!b', '!c']);
    expect(s.on('topic_bar:!b'), isTrue);
    // Once: deleting a preview folder later sticks.
    await s.setPref('folders', jsonEncode([folders.first]));
    expect(await p.apply(s), isTrue);
    expect((jsonDecode(s.pref('folders', '[]')) as List).length, 1);
  });

  test('chats that never come are left out after a few minutes', () async {
    final phone = FakeBackend();
    await phone.login(id: 'eric', password: 'x');
    final s = AppState(phone, locale: const Locale('ko'));
    final p = MlsDemoPrefs({
      'folders': [
        {'id': 'f', 'name': '모임', 'kinds': <String>[], 'include': ['과학 동아리', '없는 방'], 'exclude': <String>[], 'skip': <String>[], 'emoji': '', 'color': -1},
      ],
      'topic_bar': <String>[],
    });
    s.chats = [chat('!a', '과학 동아리')];
    final t0 = DateTime(2026, 12, 3, 9);
    expect(await p.apply(s, now: t0), isFalse);
    expect(await p.apply(s, now: t0.add(const Duration(minutes: 7))), isTrue);
    expect((jsonDecode(s.pref('folders', '[]')) as List).single['include'], ['!a']);
  });
}
