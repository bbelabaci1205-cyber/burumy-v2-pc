// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// New-engine channel posts: views under the post, comments page.
import 'package:burumy/core/app_state.dart';
import 'package:burumy/main.dart';
import 'package:burumy/ui/glass.dart';
import 'package:flutter/cupertino.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fake_backend.dart';

void main() {
  testWidgets('channel post shows views; comments: write, delete with 5 s undo', (t) async {
    t.view.physicalSize = const Size(393 * 3, 852 * 3);
    t.view.devicePixelRatio = 3;
    addTearDown(t.view.reset);
    final b = FakeBackend();
    final s = AppState(b, locale: const Locale('ko'));
    await b.login(id: 'me', password: 'x');
    final ch = await b.createGroup('회사 공지', const [], channel: true);
    await b.sendText(ch, '12월 워크숍 안내');
    // As the new engine gives it: counted views, no comments yet.
    final post = b.rooms[ch]!.last;
    b.rooms[ch]![b.rooms[ch]!.length - 1] = post.copyWith(views: 1200, comments: 0);
    await s.refresh();
    await t.pumpWidget(BurumyApp(state: s));
    await t.pumpAndSettle();
    await t.tap(find.text('회사 공지'));
    await t.pumpAndSettle();
    expect(find.byKey(const Key('views')), findsOneWidget);
    expect(find.text('1.2천 '), findsOneWidget);
    expect(find.text('댓글 남기기'), findsOneWidget);
    await t.tap(find.byKey(Key('comments-${post.id}')));
    await t.pumpAndSettle();
    expect(find.byKey(const Key('post-comments-page')), findsOneWidget);
    expect(find.byKey(const Key('comments-empty')), findsOneWidget);
    await t.enterText(find.byKey(const Key('comment-input')), '저도 가요');
    await t.pump();
    await t.tap(find.byKey(const Key('comment-send')));
    await t.pumpAndSettle();
    expect(find.text('저도 가요'), findsOneWidget);
    expect(find.text('댓글 1개'), findsOneWidget);
    // Delete, take it back, delete again and let the 5 seconds pass.
    await t.longPress(find.byKey(const Key('comment-1')));
    await t.pumpAndSettle();
    await t.tap(find.byKey(const Key('comment-delete')));
    await t.pumpAndSettle();
    expect(find.text('저도 가요'), findsNothing);
    await t.tap(find.byKey(const Key('comment-undo')));
    await t.pumpAndSettle();
    expect(find.text('저도 가요'), findsOneWidget);
    await t.longPress(find.byKey(const Key('comment-1')));
    await t.pumpAndSettle();
    await t.tap(find.byKey(const Key('comment-delete')));
    await t.pump(const Duration(seconds: 6));
    await t.pumpAndSettle();
    expect(await b.postComments(ch, post.id), isEmpty);
    // Leave the page before the 15 s refresh timer fires again.
    await t.tap(find.byType(GlassBack).last);
    await t.pumpAndSettle();
    expect(find.byKey(const Key('post-comments-page')), findsNothing);
  });
}
