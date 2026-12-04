// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// In-app alerts (Settings > Notifications > While using the app): a glass
// banner at the top like an iPhone notification, and our own message sound.
// Never for the chat that is open, my own messages, muted, hidden or
// switched-off chats, or during focus hours.
import 'chat_windows.dart' show ChatWindows;
import 'dart:async';

import 'package:flutter/cupertino.dart';
import 'package:flutter/services.dart';

import '../core/app_state.dart';
import '../core/backend.dart';
import '../core/my_plans.dart';
import '../core/reminders.dart';
import '../core/rules.dart';
import '../core/my_sounds.dart';
import '../core/sounds.dart';
import '../design/tokens.dart';
import '../l10n/app_localizations.dart';
import 'common.dart';
import 'glass.dart';

/// Sound pref for a chat kind ("sound_direct", "sound_group", "sound_channel").
String soundKey(ChatPreview c) => c.isDirect ? 'sound_direct' : (c.isChannel ? 'sound_channel' : 'sound_group');

class InAppNotices extends StatefulWidget {
  const InAppNotices({super.key, required this.child, required this.onOpen});
  final Widget child;
  final void Function(String roomId, String name) onOpen;

  @override
  State<InAppNotices> createState() => _InAppNoticesState();
}

class _InAppNoticesState extends State<InAppNotices> {
  AppState? s;
  final seen = <String, String>{};
  bool primed = false;
  int reactionSeen = 0;
  (ChatPreview, Msg)? showing;
  Timer? hide;

  /// Checks message reminders ("알림 받기") while the app is open.
  Timer? remindTick;

  @override
  void initState() {
    super.initState();
    remindTick = Timer.periodic(const Duration(seconds: 20), (_) => checkReminders());
  }

  Future<void> checkReminders() async {
    final st = s;
    if (st == null || !st.loggedIn || st.locked || !mounted) return;
    final due = await takeDueReminders(st, DateTime.now());
    if (due.isEmpty || !mounted) return;
    final r = due.last;
    final chat = st.chats.where((c) => c.roomId == r.roomId).firstOrNull;
    if (chat == null) return;
    final l = L.of(context);
    // A plan's reminder says which plan ("1시간 뒤: 저녁 모임").
    final plan = MyPlans.find(st, r.msgId) != null && r.chat.isNotEmpty;
    final m = Msg(id: 'remind:${r.msgId}', sender: '', body: '⏰ ${plan ? r.chat : l.remindDue}', time: r.at, mine: false, kind: 'text');
    if (st.on('in_app_sound', fallback: true)) unawaited(Sounds.play(st, MySounds.forChat(st, chat.roomId, soundKey(chat))));
    hide?.cancel();
    hide = Timer(const Duration(seconds: 6), () {
      if (mounted) setState(() => showing = null);
    });
    setState(() => showing = (chat, m));
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final n = AppScope.read(context);
    if (n != s) {
      s?.removeListener(changed);
      s = n..addListener(changed);
      changed();
    }
  }

  @override
  void dispose() {
    s?.removeListener(changed);
    hide?.cancel();
    remindTick?.cancel();
    super.dispose();
  }

  void changed() {
    final st = s!;
    (ChatPreview, Msg)? fresh;
    for (final c in st.chats) {
      final m = c.last;
      if (m == null) continue;
      final before = seen[c.roomId];
      seen[c.roomId] = m.id;
      if (!primed || before == m.id || m.mine || c.roomId == st.openRoom || ChatWindows.isOpen(c.roomId) || st.locked) continue;
      // Calls ring on their own screen.
      if (m.kind == 'call' || m.call != null) continue;
      // Only news: a message written minutes ago that arrives now (catching
      // up after being offline, a chat's history filling in) shows no
      // banner, so a pile of old messages never covers the top of the screen.
      if (DateTime.now().difference(m.time).abs() > const Duration(minutes: 2)) continue;
      final n = Notice(roomId: c.roomId, chat: c.name, sender: m.sender, kind: m.kind, body: m.body, time: m.time);
      if (!noticeAllowed(n, st.settings, c, DateTime.now(), me: st.backend.userId ?? '')) continue;
      fresh = (c, m);
    }
    primed = true;
    // 반응 알림: someone reacted to my message (not in the chat that is
    // open, nor a quiet or hidden one).
    if (fresh == null && st.reactionSeq != reactionSeen) {
      reactionSeen = st.reactionSeq;
      final r = st.reactionNotice;
      final c = r == null ? null : st.chats.where((c) => c.roomId == r.$1.roomId).firstOrNull;
      if (r != null && c != null && c.roomId != st.openRoom && !ChatWindows.isOpen(c.roomId) && !st.locked && mounted) {
        final n = Notice(roomId: c.roomId, chat: c.name, sender: r.$1.userId, kind: 'text', body: r.$1.key, time: r.$1.time);
        if (noticeAllowed(n, st.settings, c, DateTime.now(), me: st.backend.userId ?? '')) {
          final l = L.of(context);
          final body = c.isDirect ? l.reactedToYours(r.$1.key) : '${r.$2}: ${l.reactedToYours(r.$1.key)}';
          fresh = (c, Msg(id: 'react:${r.$1.eventId}', sender: r.$1.userId, body: body, time: r.$1.time, mine: false, kind: 'text'));
        }
      }
    }
    if (fresh == null) return;
    if (st.on('in_app_sound', fallback: true) && !st.on('quiet:${fresh.$1.roomId}'))
      unawaited(Sounds.play(st, MySounds.forChat(st, fresh.$1.roomId, soundKey(fresh.$1))));
    if (st.on('in_app_vibrate', fallback: true) && !st.on('quiet:${fresh.$1.roomId}')) unawaited(HapticFeedback.mediumImpact());
    if (st.pref('in_app_style', 'banner') != 'banner') return;
    hide?.cancel();
    hide = Timer(const Duration(seconds: 4), () {
      if (mounted) setState(() => showing = null);
    });
    if (mounted) setState(() => showing = fresh);
  }

  @override
  Widget build(BuildContext context) {
    final top = MediaQuery.paddingOf(context).top;
    final shown = showing;
    return Stack(
      children: [
        widget.child,
        AnimatedPositioned(
          duration: const Duration(milliseconds: 280),
          curve: Curves.easeOutCubic,
          left: Tokens.space[2],
          right: Tokens.space[2],
          top: shown == null ? -120 : top + Tokens.space[0],
          child: shown == null ? const SizedBox.shrink() : _Banner(chat: shown.$1, msg: shown.$2, onTap: () => tap(shown.$1), onClose: close),
        ),
      ],
    );
  }

  void close() {
    hide?.cancel();
    setState(() => showing = null);
  }

  void tap(ChatPreview c) {
    close();
    widget.onOpen(c.roomId, c.name);
  }
}

class _Banner extends StatelessWidget {
  const _Banner({required this.chat, required this.msg, required this.onTap, required this.onClose});
  final ChatPreview chat;
  final Msg msg;
  final VoidCallback onTap;
  final VoidCallback onClose;

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    final p = paletteOf(context);
    final s = AppScope.of(context);
    final preview = s.on('in_app_preview', fallback: true);
    final text = preview ? previewTextL(l, kind: msg.kind, body: msg.body, caption: msg.caption) : l.noticeNew;
    return GestureDetector(
      key: const Key('in-app-notice'),
      onTap: onTap,
      onVerticalDragEnd: (d) {
        if ((d.primaryVelocity ?? 0) < 0) onClose();
      },
      child: LiquidGlass(
        radius: Tokens.radius[3],
        child: Padding(
          padding: EdgeInsets.all(Tokens.space[2]),
          child: Row(
            children: [
              Avatar(name: chat.name, size: 38, squircle: !chat.isDirect, userId: chat.isDirect ? chat.peer : null, roomId: chat.roomId),
              SizedBox(width: Tokens.space[2]),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Text(
                      chat.name,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: Tokens.preview.style.copyWith(color: p.label, fontWeight: Tokens.semi),
                    ),
                    Text(
                      text,
                      maxLines: 2,
                      overflow: TextOverflow.ellipsis,
                      style: Tokens.preview.style.copyWith(color: p.label),
                    ),
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
