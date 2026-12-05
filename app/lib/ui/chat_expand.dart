// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// 대화 펼치기 (Eric 2026-12-04): long-press a chat → "펼치기" and the row
// itself grows into a small chat card right where it is in the list, with
// its latest messages and a writing bar, so you can answer without going
// in. Several can be open; they stay in list order, one under the other.
// While any are open a glass bar over the tab bar offers "돌아가기" (fold
// them all) and "위로 모으기" (gather them at the top, the search and
// folder tabs step aside, three fill the screen exactly before the
// keyboard comes up); pressed again ("제자리로") they slide back to their
// own rows. An open chat that gets a new message does not jump to the top
// while it is open. Five at most: a sixth folds the oldest. Nothing is
// stored apart from the room ids on this phone; sending goes the same
// encrypted way as in the chat. Mockup and numbers:
// design-features/chat-expand-2026-12-04.
import 'dart:async';

import 'package:flutter/cupertino.dart';

import '../core/app_state.dart';
import '../core/backend.dart';
import '../core/features.dart';
import '../design/tokens.dart';
import '../l10n/app_localizations.dart';
import 'chat_page.dart' show openChat;
import 'chat_tables.dart';
import 'common.dart';
import 'glass.dart';
import 'stories.dart' show showStoryToast;
import 'wide.dart';
import '../design/icons.dart';

class ChatExpand {
  const ChatExpand._();

  static const pref = 'chat_expand', gatherPref = 'chat_expand_gather';

  /// Five open at most (a sixth folds the oldest).
  static const max = 5;

  /// The glass bar over the tab bar: 44 tall, like iOS 27 floating buttons.
  static const barHeight = 44.0;

  /// Gap between cards and at the sides (8 pt).
  static double get gap => Tokens.space[1];

  /// Phones only (the PC opens chats in windows instead), like the tables.
  static bool get enabled => Features.chatExpand && !Wide.on;

  /// Open room ids, oldest first.
  static List<String> open(AppState s) => enabled ? s.pref(pref, '').split(',').where((x) => x.isNotEmpty).toList() : const [];

  static bool isOpen(AppState s, String roomId) => open(s).contains(roomId);

  /// "위로 모으기" is on (and there is something to gather).
  static bool gathered(AppState s) => s.on(gatherPref) && open(s).isNotEmpty;

  /// Where each open chat sat when it was opened (row index), so it keeps
  /// its place while new messages reorder the rest (Eric 2026-12-04:
  /// rows must not move while you answer). Memory only: after a restart
  /// open chats take their place in the list from then on.
  static final _at = <String, int>{};

  static Future<void> expand(BuildContext context, ChatPreview c) async {
    final s = AppScope.read(context);
    final l = L.of(context);
    // One chat is either on a table or open in the list, not both.
    if (ChatTables.has(s, c.roomId)) await ChatTables.remove(s, c.roomId);
    final ids = open(s).where((x) => x != c.roomId).toList();
    String? folded;
    while (ids.length >= max) {
      final out = ids.removeAt(0);
      _at.remove(out);
      folded = s.chats.where((x) => x.roomId == out).firstOrNull?.name;
    }
    ids.add(c.roomId);
    await s.setPref(pref, ids.join(','));
    if (folded != null && context.mounted) showStoryToast(context, l.chatExpandFolded(folded));
  }

  static Future<void> fold(AppState s, String roomId) async {
    if (!open(s).contains(roomId)) return;
    _at.remove(roomId);
    final ids = open(s).where((x) => x != roomId).toList();
    await s.setPref(pref, ids.join(','));
    if (ids.isEmpty) await s.setPref(gatherPref, '');
  }

  /// "돌아가기": every open chat folds and the list is as before.
  static Future<void> foldAll(AppState s) async {
    _at.clear();
    await s.setPref(gatherPref, '');
    await s.setPref(pref, '');
  }

  static Future<void> toggleGather(AppState s) => s.setPref(gatherPref, gathered(s) ? '' : '1');

  /// The list as shown: open chats keep the row they were opened at (or
  /// all come first, in list order, when gathered).
  static List<ChatPreview> arrange(AppState s, List<ChatPreview> listed) {
    final ids = open(s);
    if (ids.isEmpty) {
      _at.clear();
      return listed;
    }
    final opened = <ChatPreview>[];
    final rest = <ChatPreview>[];
    for (var i = 0; i < listed.length; i++) {
      final c = listed[i];
      if (ids.contains(c.roomId)) {
        _at.putIfAbsent(c.roomId, () => i);
        opened.add(c);
      } else {
        rest.add(c);
      }
    }
    opened.sort((a, b) => _at[a.roomId]!.compareTo(_at[b.roomId]!));
    if (gathered(s)) return [...opened, ...rest];
    final out = [...rest];
    for (final c in opened) {
      out.insert(_at[c.roomId]!.clamp(0, out.length), c);
    }
    return out;
  }

  /// One card's height: three of them (and their gaps) fill the space
  /// between the top bar and the glass bar over the tab bar exactly
  /// (Eric 2026-12-04 "키보드 키기 전에 3개 연속된 게 꽉 차게"; the
  /// tables fill it with two). 193 on an iPhone 393×852.
  static double card(BuildContext context) {
    final mq = MediaQuery.of(context);
    // Inside the chat list page the top inset already holds the top bar.
    final top = mq.padding.top;
    final bottom = FloatingTabBar.room(context) + barHeight + gap;
    return ((mq.size.height - top - bottom) / 3 - gap).clamp(150.0, 320.0).toDouble();
  }
}

/// An open chat in the list: the same small chat as a table (latest
/// messages + writing bar); ⌃ folds it back into its row.
class ExpandedChatCard extends StatelessWidget {
  const ExpandedChatCard({super.key, required this.chat});
  final ChatPreview chat;

  @override
  Widget build(BuildContext context) {
    final s = AppScope.of(context);
    final g = ChatExpand.gap;
    return Padding(
      padding: EdgeInsets.fromLTRB(g, g / 2, g, g / 2),
      child: SizedBox(
        height: ChatExpand.card(context),
        child: ChatTable(
          key: ValueKey('expand-card-${chat.roomId}'),
          tag: 'expand',
          chat: chat,
          onOpen: () => openChat(context, chat.roomId, nameOf(s, chat)),
          onInfo: () => openChatInfo(context, chat),
          closeIcon: Ic.caretUp,
          onClose: () => ChatExpand.fold(s, chat.roomId),
          solid: true,
        ),
      ),
    );
  }
}

/// The glass bar over the tab bar while chats are open: how many,
/// "돌아가기" and "위로 모으기" ↔ "제자리로".
class ChatExpandBar extends StatelessWidget {
  const ChatExpandBar({super.key});

  @override
  Widget build(BuildContext context) {
    final s = AppScope.of(context);
    final l = L.of(context);
    final p = paletteOf(context);
    final n = ChatExpand.open(s).length;
    final on = ChatExpand.gathered(s);
    Widget button(Key key, String text, IconData icon, VoidCallback tap, {bool lit = false}) => GestureDetector(
      key: key,
      behavior: HitTestBehavior.opaque,
      onTap: tap,
      child: AnimatedContainer(
        duration: const Duration(milliseconds: 200),
        height: ChatExpand.barHeight - Tokens.space[1],
        padding: EdgeInsets.symmetric(horizontal: Tokens.space[2] + 2),
        decoration: BoxDecoration(color: lit ? p.accent : const Color(0x00000000), borderRadius: BorderRadius.circular(Tokens.capsule)),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Icon(icon, size: 17, color: lit ? p.onAccent : p.label),
            SizedBox(width: Tokens.space[0] + 2),
            Text(
              text,
              style: Tokens.preview.style.copyWith(color: lit ? p.onAccent : p.label, fontWeight: FontWeight.w500),
            ),
          ],
        ),
      ),
    );
    return Center(
      child: LiquidGlass(
        key: const Key('expand-bar'),
        radius: ChatExpand.barHeight / 2,
        child: Padding(
          padding: EdgeInsets.all(Tokens.space[0]),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Padding(
                padding: EdgeInsets.only(left: Tokens.space[2], right: Tokens.space[0]),
                child: Text(l.chatExpandCount(n), style: Tokens.caption.style.copyWith(color: p.secondaryLabel)),
              ),
              button(const Key('expand-back'), l.chatExpandBack, Ic.undo, () => unawaited(ChatExpand.foldAll(s))),
              button(
                const Key('expand-gather'),
                on ? l.chatExpandRelease : l.chatExpandGather,
                on ? Ic.toBottom : Ic.toTop,
                () => unawaited(ChatExpand.toggleGather(s)),
                lit: on,
              ),
            ],
          ),
        ),
      ),
    );
  }
}
