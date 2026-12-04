// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// 방마다 다른 프로필 사진 (v1, gap sweep 2026-12-03): group info > 이 그룹에서
// 내 사진, and back to my usual photo.
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter/cupertino.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:burumy/ui/my_look.dart';

import 'room_tools_test.dart' show start, tapKey;

void main() {
  testWidgets('my photo in one group, then back to my usual one', (t) async {
    final (s, b) = await start(t);
    final pic = Uint8List.fromList(File('test/assets/sample_photo.png').readAsBytesSync());
    debugRoomPhoto = () async => pic;
    addTearDown(() => debugRoomPhoto = null);
    await t.tap(find.text('디자인 팀'));
    await t.pumpAndSettle();
    await t.tap(find.byKey(const Key('chat-title')));
    await t.pumpAndSettle();
    await tapKey(t, 'info-my-photo');
    await t.pumpAndSettle();
    expect(find.byKey(const Key('room-photo-remove')), findsNothing);
    await t.tap(find.byKey(const Key('room-photo-pick')));
    await t.pumpAndSettle();
    final room = b.rooms.keys.firstWhere((k) => b.names[k] == '디자인 팀');
    expect(b.memberPhotos['$room|@me:test'], pic);
    expect(s.memberPhoto(room, '@me:test'), pic);
    await tapKey(t, 'info-my-photo');
    await t.pumpAndSettle();
    await t.tap(find.byKey(const Key('room-photo-remove')));
    await t.pumpAndSettle();
    expect(b.memberPhotos.containsKey('$room|@me:test'), isFalse);
  });
}
