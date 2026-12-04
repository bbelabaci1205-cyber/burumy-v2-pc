// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// 아이디로 못 찾게 (Eric 2026-12-03, new engine): my QR code and 대화 링크
// carry my find code, so they still reach me when my ID is hidden.
import 'package:burumy/core/qr_read.dart';
import 'package:burumy/core/room_links.dart';
import 'package:burumy/ui/qr_page.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  const code = '0123456789abcdef0123456789abcdef';
  final now = DateTime(2026, 12, 3, 12);

  test('my QR code carries the find code', () {
    expect(userLink('@jiwoo:burumy.app'), 'burumy://u/@jiwoo:burumy.app');
    final l = userLink('@jiwoo:burumy.app', find: code);
    expect(l, 'burumy://u/@jiwoo:burumy.app?f=$code');
    final t = QrTarget.of(l, now);
    expect((t.kind, t.userId, t.find), ('person', '@jiwoo:burumy.app', code));
    expect(readUserLink(l, now), '@jiwoo:burumy.app');
    // 5분 QR with the code: both kept, and still refused after its time.
    final short = userLink('@jiwoo:burumy.app', until: now.add(const Duration(minutes: 5)), find: code);
    expect(QrTarget.of(short, now).find, code);
    expect(QrTarget.of(short, now.add(const Duration(minutes: 6))).kind, 'expired');
    // A code with odd letters is not taken.
    expect(QrTarget.of('burumy://u/@jiwoo:burumy.app?f=<script>', now).kind, 'text');
  });

  test('대화 링크 carries it too', () {
    final link = const ChatLink(userId: '@jiwoo:burumy.app', text: '안녕하세요', find: code);
    final back = ChatLink.parse(link.url)!;
    expect((back.userId, back.text, back.find), ('@jiwoo:burumy.app', '안녕하세요', code));
    final bad = ChatLink.parse(link.url.replaceFirst(code, 'x%20y'))!;
    expect(bad.find, '');
    expect(ChatLink.parse(const ChatLink(userId: '@a:b.c').url)!.find, '');
  });
}
