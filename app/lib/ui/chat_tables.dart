// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// 대화 테이블 (Eric 2026-11-28, stage 1): long-press a chat → "대화 테이블에
// 올리기" puts it on a small glass "table" above the chat list, with its own
// writing bar, so you can answer without going in. One table takes the top
// half and the list moves below it; two tables fill the space above the tab
// bar, one over the other. With the keyboard up both shrink above it and the
// tab bar hides. A third replaces the oldest. Nothing is stored apart from
// the list of room ids on this phone; sending goes the same encrypted way as
// in the chat itself. Numbers: design-features/chat-tables-2026-11-28.
import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/cupertino.dart';
import 'package:flutter/gestures.dart' show GestureBinding;
import 'package:intl/intl.dart';

import '../brand/mark.dart';
import '../core/app_state.dart';
import '../core/backend.dart';
import '../core/features.dart';
import '../design/tokens.dart';
import '../l10n/app_localizations.dart';
import 'chat_folders.dart' show FolderTabsHeader;
import 'common.dart';
import 'glass.dart';
import 'ios_route.dart';
import 'keep_keyboard.dart';
import 'login_safety_ui.dart' show showUndoCountdown;
import 'profile_page.dart' show ChatInfoPage;
import 'saved_page.dart' show SavedInfoPage;
import 'stories.dart' show showStoryToast;
import '../design/icons.dart';

/// A table's photo / name: the chat's info page (the person's profile in
/// a 1:1, the group or channel info), as from the chat's own header.
Future<void> openChatInfo(BuildContext context, ChatPreview c) {
  final s = AppScope.read(context);
  return Navigator.of(context).push(
    IosPageRoute<void>(
      builder: (_) => c.roomId == s.savedRoomId
          ? SavedInfoPage(roomId: c.roomId)
          : ChatInfoPage(roomId: c.roomId, title: nameOf(s, c), isGroup: !c.isDirect && !c.isChannel, isChannel: c.isChannel),
    ),
  );
}

/// The tables I have open (room ids, top first), the ones tucked at the
/// left edge beside each of them, and their layout.
class ChatTables {
  const ChatTables._();

  static const pref = 'chat_tables', tuckedPref = 'chat_tables_tucked';

  /// Two open at most; each keeps up to three tucked beside it (Eric
  /// 2026-11-28 "위에 2-3개, 아래로 2-3개").
  static const max = 2, maxTucked = 3;

  /// Gap between tables and at the sides (8 pt).
  static double get gap => Tokens.space[1];

  /// Header row: photo 30, name 15, round buttons 32 (header 50).
  static const head = 50.0, photo = 30.0, button = 32.0;

  /// Writing bar: field and send circle 36; words 16 (iPhone web zooms in
  /// on anything smaller).
  static const field = 36.0, fieldFont = 16.0;

  /// Tucked tab (YouTube mini player, iOS picture in picture): 64 tall,
  /// 50 showing from the left edge, photo 36, up to 80 apart. A table
  /// swiped more than 80 pt to the left tucks; a tab pulled 30 pt comes out.
  static const tabHeight = 64.0, tabShow = 50.0, tabPhoto = 36.0, tabStep = 80.0, tuckAt = 80.0, pullAt = 30.0;

  /// The table that has the keyboard (dims the other one).
  static final focused = ValueNotifier<String?>(null);

  /// Tabs that just tucked (they fly in), and a chat just pulled onto a
  /// table with the point it came from (the table grows out of it).
  static final fresh = <String>{};
  static (String, Offset)? arrive;

  /// Where each tab was last drawn (screen), so a tab traded in by a swipe
  /// grows out of its own spot.
  static final tabAt = <String, Offset>{};

  /// How far (0–1) the only open table has been swiped away: the chat list
  /// rises into its place as it goes, so no empty white space shows behind
  /// it (Eric 2026-11-28).
  static final leaving = ValueNotifier<double>(0);

  /// A drag never puts a chat away: a full side (three) hands it to the
  /// other side instead.
  static int _roomIn(List<(int, String)> tuck, int want, int other) =>
      tuck.where((t) => t.$1 == want).length < maxTucked || tuck.where((t) => t.$1 == other).length >= maxTucked ? want : other;

  static List<String> _ids(AppState s, String key) => s.pref(key, '').split(',').where((x) => x.isNotEmpty).toList();
  static List<String> saved(AppState s) => _ids(s, pref);

  /// Tucked, as (slot, room id): slot 0 beside the upper table, 1 the lower.
  static List<(int, String)> _tucks(AppState s) => [
    for (final e in _ids(s, tuckedPref)) e.contains(':') && e.indexOf(':') == 1 ? (int.tryParse(e[0]) ?? 0, e.substring(2)) : (0, e),
  ];
  static List<String> tuckedIds(AppState s) => [for (final t in _tucks(s)) t.$2];
  static List<String> tuckedIn(AppState s, int slot) => [
    for (final t in _tucks(s))
      if (t.$1 == slot) t.$2,
  ];

  /// Chats that still exist and are not hidden (hidden chats and the
  /// emergency hide take their table with them).
  static ChatPreview? _chat(AppState s, String id) {
    final c = s.chats.where((x) => x.roomId == id).firstOrNull;
    return c != null && !s.on('list_hidden:$id') ? c : null;
  }

  static List<ChatPreview> shown(AppState s) => Features.chatTables ? [for (final id in saved(s)) ?_chat(s, id)] : const [];

  /// Tucked chats with their slot.
  static List<(int, ChatPreview)> tucked(AppState s) => Features.chatTables
      ? [
          for (final t in _tucks(s))
            if (_chat(s, t.$2) case final c?) (t.$1, c),
        ]
      : const [];

  /// Anything to draw over the list (open tables or tucked tabs).
  static bool any(AppState s) => shown(s).isNotEmpty || tucked(s).isNotEmpty;

  static bool has(AppState s, String roomId) => saved(s).contains(roomId) || tuckedIds(s).contains(roomId);

  static String _name(AppState s, String id) => s.chats.where((x) => x.roomId == id).firstOrNull?.name ?? '';

  /// Writes both; a slot with more than three tucked puts its oldest away
  /// (returns that chat's name to tell).
  static Future<String?> _save(AppState s, List<String> open, List<(int, String)> tuck) async {
    String? dropped;
    for (final slot in [0, 1]) {
      while (tuck.where((t) => t.$1 == slot).length > maxTucked) {
        final old = tuck.firstWhere((t) => t.$1 == slot);
        tuck.remove(old);
        dropped = _name(s, old.$2);
      }
    }
    await s.setPref(tuckedPref, [for (final t in tuck) '${t.$1}:${t.$2}'].join(','));
    await s.setPref(pref, open.join(','));
    return dropped;
  }

  static void _told(BuildContext context, String? dropped) {
    if (dropped != null && context.mounted) showStoryToast(context, L.of(context).chatTableReplaced(dropped));
  }

  static List<(int, String)> _without(AppState s, String id) => [
    for (final t in _tucks(s))
      if (t.$2 != id && _chat(s, t.$2) != null) t,
  ];

  /// Puts a chat on a table; with two already open the upper (oldest) one
  /// tucks away beside the upper table.
  static Future<void> add(BuildContext context, ChatPreview c) async {
    final s = AppScope.read(context);
    final open = shown(s).map((x) => x.roomId).where((x) => x != c.roomId).toList();
    final tuck = _without(s, c.roomId);
    while (open.length >= max) {
      final out = open.removeAt(0);
      fresh.add(out);
      // Beside the upper table, or the lower one when that side is full.
      tuck.add((_roomIn(tuck, 0, 1), out));
    }
    open.add(c.roomId);
    final dropped = await _save(s, open, tuck);
    if (context.mounted) _told(context, dropped);
  }

  /// Swiped to the left: the table becomes a small tab beside its place.
  static Future<void> tuck(BuildContext context, String roomId) async {
    final s = AppScope.read(context);
    if (focused.value == roomId) focused.value = null;
    final want = saved(s).indexOf(roomId).clamp(0, 1);
    final rest = _without(s, roomId);
    fresh.add(roomId);
    final side = rest.where((t) => t.$1 == want).toList();
    // Only when both sides are full (Eric 2026-11-28: with room on the
    // other side it should still just tuck, over there).
    if (side.length >= maxTucked && rest.where((t) => t.$1 != want).length >= maxTucked) {
      // Both sides full (Eric 2026-11-28: it vanished): it trades with one
      // of the tabs there instead, so the table never empties and nothing
      // is put away. Which one: a chat with new messages first (the newest
      // of them), otherwise the one tucked away longest.
      final news = [
        for (final t in side)
          if (_chat(s, t.$2) case final c? when c.unread > 0) (t, c.last?.time ?? DateTime(0)),
      ]..sort((x, y) => y.$2.compareTo(x.$2));
      final pick = news.isNotEmpty ? news.first.$1 : side.first;
      if (tabAt[pick.$2] case final at?) arrive = (pick.$2, at);
      final open = [for (final x in saved(s)) x == roomId ? pick.$2 : x];
      final tuck = [for (final t in rest) t == pick ? (want, roomId) : t];
      await _save(s, open, tuck);
      return;
    }
    final open = saved(s).where((x) => x != roomId).toList();
    final tuck = [...rest, (_roomIn(rest, want, 1 - want), roomId)];
    final dropped = await _save(s, open, tuck);
    if (context.mounted) _told(context, dropped);
  }

  /// A tab pulled out onto the upper ([slot] 0) or lower (1) table: it
  /// takes that table's place and that chat tucks beside it, where the tab
  /// was (or, that side being full, where the tab came from: nothing is
  /// ever put away by a drag, Eric 2026-11-28). With only one table open,
  /// pulling one into the lower half opens a second.
  static Future<void> pull(BuildContext context, String roomId, int slot, {Offset? from}) async {
    final s = AppScope.read(context);
    final open = shown(s).map((x) => x.roomId).toList();
    final tucks = _tucks(s);
    final i = tucks.indexWhere((t) => t.$2 == roomId);
    final was = i < 0 ? slot : tucks[i].$1;
    final tuck = _without(s, roomId);
    if (from != null) arrive = (roomId, from);
    if (slot >= open.length) {
      open.add(roomId);
    } else {
      final out = open[slot];
      open[slot] = roomId;
      fresh.add(out);
      tuck.insert(i < 0 ? tuck.length : i.clamp(0, tuck.length), (_roomIn(tuck, slot, was), out));
    }
    if (focused.value != null && !open.contains(focused.value)) focused.value = null;
    final dropped = await _save(s, open, tuck);
    if (context.mounted) _told(context, dropped);
  }

  /// A tab dragged up or down (not out): it moves beside the other table.
  /// When that side already has three, it trades places with [swap] (the
  /// one it was dropped on), so none disappears.
  static Future<void> moveTab(BuildContext context, String roomId, int slot, {String? swap}) async {
    final s = AppScope.read(context);
    final tucks = _tucks(s);
    final from = tucks.where((t) => t.$2 == roomId).firstOrNull?.$1 ?? 0;
    final full = tucks.where((t) => t.$1 == slot && t.$2 != roomId).length >= maxTucked;
    List<(int, String)> tuck;
    if (full && swap != null) {
      // Each takes the other's side and place in the line.
      tuck = [for (final t in _without(s, '')) t.$2 == roomId ? (from, swap) : (t.$2 == swap ? (slot, roomId) : t)];
      fresh.add(swap);
    } else {
      final rest = _without(s, roomId);
      tuck = [...rest, (_roomIn(rest, slot, from), roomId)];
    }
    final dropped = await _save(s, saved(s), tuck);
    if (context.mounted) _told(context, dropped);
  }

  /// Upper and lower tables trade places (a table dragged by its top bar
  /// over the other one).
  static Future<void> swapTables(AppState s) async {
    final open = saved(s);
    if (open.length < 2) return;
    await _save(s, [open[1], open[0], ...open.skip(2)], _without(s, ''));
  }

  /// Swiped right: off the table, with 5 s to put it back where it was.
  static void close(BuildContext context, String roomId) {
    final s = AppScope.read(context);
    final l = L.of(context);
    final open = s.pref(pref, ''), tucks = s.pref(tuckedPref, '');
    final name = _name(s, roomId);
    unawaited(remove(s, roomId).whenComplete(() => leaving.value = 0));
    showUndoCountdown(
      context,
      (_) => l.chatTableClosed(name),
      () async {},
      onUndo: () async {
        await s.setPref(tuckedPref, tucks);
        await s.setPref(pref, open);
      },
    );
  }

  static Future<void> remove(AppState s, String roomId) async {
    if (focused.value == roomId) focused.value = null;
    await _save(s, saved(s).where((x) => x != roomId).toList(), _without(s, roomId));
  }

  /// Top of the tables: just under the status bar. iPhone web apps can
  /// report a too-big top inset after coming back from another app (Eric
  /// 2026-11-28: the tables slid down and left the top empty), so it is
  /// capped at the tallest real one (59 pt, Dynamic Island).
  static const maxStatusBar = 59.0;
  static double top(BuildContext context) => math.min(MediaQuery.paddingOf(context).top, maxStatusBar) + gap;

  /// Bottom edge of the space the tables share: above the keyboard, or
  /// above the tab bar.
  static double bottom(BuildContext context) {
    final mq = MediaQuery.of(context);
    final kb = mq.viewInsets.bottom;
    return mq.size.height - (kb > 0 ? kb : FloatingTabBar.room(context)) - gap;
  }

  /// One table's height when two share the space (343 on an iPhone 393×852;
  /// a single table keeps the same top-half size so the list stays below).
  static double half(BuildContext context) => (bottom(context) - top(context) - gap) / 2;

  /// Where the chat list starts while tables are open (one table: right
  /// under it; null = the list keeps its own top bar).
  static double? listTop(BuildContext context, AppState s) {
    final n = shown(s).length;
    if (n == 0) return null;
    if (n == 1) return top(context) + half(context) + gap;
    return top(context);
  }
}

/// The tables over the chat list, and the tucked tabs at the left edge.
/// [onOpen] opens a chat full size; [onInfo] opens its profile / info.
class ChatTablesLayer extends StatefulWidget {
  const ChatTablesLayer({super.key, required this.onOpen, required this.onInfo});
  final void Function(String roomId, String name) onOpen;
  final void Function(ChatPreview chat) onInfo;

  @override
  State<ChatTablesLayer> createState() => _ChatTablesLayerState();
}

class _ChatTablesLayerState extends State<ChatTablesLayer> {
  /// A table being dragged by its top bar (up / down to trade places).
  String? lifting;
  double lift = 0;

  /// From the last build: a table's height and the open ids (the drag end
  /// reads them, not a closure from an older frame).
  double tableH = 0;
  List<String> order = const [];

  Future<void> drop() async {
    final i = order.indexOf(lifting ?? '');
    final swap = i >= 0 && order.length > 1 && (i == 0 ? lift > tableH / 2 : lift < -tableH / 2);
    if (swap) await ChatTables.swapTables(AppScope.read(context));
    if (mounted) {
      setState(() {
        lifting = null;
        lift = 0;
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    final s = AppScope.of(context);
    final tables = ChatTables.shown(s);
    final tucked = ChatTables.tucked(s);
    final kb = MediaQuery.viewInsetsOf(context).bottom > 0;
    final top = ChatTables.top(context);
    final gap = ChatTables.gap;
    // With the keyboard up the tables share what is left above it; without
    // it each keeps the half size (one table = top half).
    final h = kb && tables.length == 1 ? ChatTables.bottom(context) - top : ChatTables.half(context);
    tableH = h;
    order = [for (final t in tables) t.roomId];
    // Tabs sit beside their own table, inside its height (so they never
    // reach the folder bar under a single table). With one table open the
    // lower ones line up beside it too.
    final groups = <int, List<(int, ChatPreview)>>{};
    for (final (slot, c) in tucked) {
      groups.putIfAbsent(tables.isEmpty ? 0 : slot.clamp(0, tables.length - 1), () => []).add((slot, c));
    }
    final tabSlots = <(ChatPreview, int, double)>[];
    for (final MapEntry(key: slot, value: list) in groups.entries) {
      // No table open: under the top bar and the folder bar, never over
      // them (Eric 2026-11-28), down to the tab bar.
      final base = tables.isEmpty
          ? MediaQuery.paddingOf(context).top + GlassTopBar.height + FolderTabsHeader.extent + gap
          : top + slot * (h + gap) + ChatTables.head + gap;
      final room = tables.isEmpty ? ChatTables.bottom(context) - base - ChatTables.tabHeight : h - ChatTables.head - gap * 2 - ChatTables.tabHeight;
      final step = list.length < 2 ? 0.0 : math.min(ChatTables.tabStep, math.max(0.0, room) / (list.length - 1));
      for (var k = 0; k < list.length; k++) {
        // The tab keeps its own slot (where it belongs), drawn here.
        tabSlots.add((list[k].$2, list[k].$1, base + k * step));
        ChatTables.tabAt[list[k].$2.roomId] = Offset(ChatTables.tabShow / 2, base + k * step + ChatTables.tabHeight / 2);
      }
    }
    // Where a dropped tab lands: above the line = upper table, below = lower.
    final line = top + h + gap / 2;
    // Dragging a table past half a table's height trades the two: the other
    // one already slides into the free place while the finger is down.
    final liftIndex = tables.indexWhere((t) => t.roomId == lifting);
    final crossed = liftIndex >= 0 && tables.length > 1 && (liftIndex == 0 ? lift > h / 2 : lift < -h / 2);
    double tableTop(int i) {
      if (i == liftIndex) return top + i * (h + gap) + lift;
      if (crossed) return top + liftIndex * (h + gap);
      return top + i * (h + gap);
    }

    Widget table(int i) {
      final t = tables[i];
      final held = t.roomId == lifting;
      return AnimatedPositioned(
        key: ValueKey('table-slot-${t.roomId}'),
        duration: held ? Duration.zero : const Duration(milliseconds: 320),
        curve: Curves.easeOutBack,
        left: gap,
        right: gap,
        top: tableTop(i),
        height: h,
        child: AnimatedScale(
          scale: held ? 1.03 : 1,
          duration: const Duration(milliseconds: 180),
          curve: Curves.easeOut,
          child: ValueListenableBuilder<String?>(
            valueListenable: ChatTables.focused,
            builder: (context, f, child) {
              // The table I am not writing in steps back a little: a soft
              // veil over it (not see-through, or the list behind would
              // show through the glass). A tap still goes to its field.
              final p = paletteOf(context);
              return Stack(
                children: [
                  Positioned.fill(child: child!),
                  Positioned.fill(
                    child: IgnorePointer(
                      child: AnimatedOpacity(
                        key: Key('table-dim-${t.roomId}'),
                        opacity: kb && f != null && f != t.roomId ? 1 : 0,
                        duration: const Duration(milliseconds: 200),
                        child: DecoratedBox(
                          decoration: BoxDecoration(
                            color: p.dark ? const Color(0x73000000) : const Color(0x80FFFFFF),
                            borderRadius: BorderRadius.circular(Tokens.radius[3]),
                          ),
                        ),
                      ),
                    ),
                  ),
                ],
              );
            },
            child: _SwipeToTuck(
              key: ValueKey('table-swipe-${t.roomId}'),
              roomId: t.roomId,
              child: _Appear(
                key: ValueKey('appear-${t.roomId}'),
                roomId: t.roomId,
                child: ChatTable(
                  key: ValueKey('chat-table-${t.roomId}'),
                  chat: t,
                  onOpen: () => widget.onOpen(t.roomId, nameOf(s, t)),
                  onInfo: () => widget.onInfo(t),
                  onLift: tables.length < 2
                      ? null
                      : (dy) => setState(() {
                          lifting = t.roomId;
                          lift = dy;
                        }),
                  onLiftEnd: drop,
                ),
              ),
            ),
          ),
        ),
      );
    }

    return Stack(
      children: [
        // The lifted table is drawn last, over the other one.
        for (var i = 0; i < tables.length; i++)
          if (i != liftIndex) table(i),
        if (liftIndex >= 0) table(liftIndex),
        for (final (c, slot, y) in tabSlots)
          AnimatedPositioned(
            key: ValueKey('tab-slot-${c.roomId}'),
            duration: const Duration(milliseconds: 380),
            curve: Curves.easeOutBack,
            left: 0,
            top: y,
            width: ChatTables.tabShow + Tokens.space[3],
            height: ChatTables.tabHeight,
            child: _TuckedTab(
              key: ValueKey('tucked-${c.roomId}'),
              chat: c,
              onDrop: (moved, out) {
                final at = y + ChatTables.tabHeight / 2 + moved.dy;
                final target = at < line ? 0 : 1;
                final box = context.findRenderObject() as RenderBox?;
                final local = Offset(ChatTables.tabShow / 2 + moved.dx, at);
                final from = box?.localToGlobal(local) ?? local;
                if (out || tables.isEmpty) {
                  // Tapped (no move): back beside where it belongs.
                  return ChatTables.pull(context, c.roomId, moved == Offset.zero ? math.min(slot, tables.length) : target, from: from);
                }
                if (target != slot && tables.length > 1) {
                  // Dropped on the other side: beside it, or trading places
                  // with the tab it landed on when that side is full.
                  final there = [
                    for (final (o, os, oy) in tabSlots)
                      if (os == target && o.roomId != c.roomId) (o.roomId, (oy + ChatTables.tabHeight / 2 - at).abs()),
                  ]..sort((x, y) => x.$2.compareTo(y.$2));
                  return ChatTables.moveTab(context, c.roomId, target, swap: there.firstOrNull?.$1);
                }
                if (target >= tables.length && tables.length == 1) return ChatTables.pull(context, c.roomId, 1, from: from);
                return Future.value();
              },
            ),
          ),
      ],
    );
  }
}

/// Swipe a table to the left: it follows the finger and, past 80 pt (or a
/// quick flick), slides off and tucks; otherwise it springs back.
class _SwipeToTuck extends StatefulWidget {
  const _SwipeToTuck({super.key, required this.roomId, required this.child});
  final String roomId;
  final Widget child;
  @override
  State<_SwipeToTuck> createState() => _SwipeToTuckState();
}

class _SwipeToTuckState extends State<_SwipeToTuck> with SingleTickerProviderStateMixin {
  late final dx = AnimationController.unbounded(vsync: this);
  bool gone = false;

  @override
  void dispose() {
    dx.dispose();
    super.dispose();
  }

  double width = 400;

  @override
  void initState() {
    super.initState();
    dx.addListener(follow);
  }

  /// Tells the list how far the table is gone: closing always empties the
  /// space, tucking unless it trades with a tab (both sides full).
  void follow() {
    final s = AppScope.read(context);
    if (ChatTables.saved(s).length != 1) return;
    final t = (dx.value.abs() / width).clamp(0.0, 1.0);
    final trades = dx.value < 0 && ChatTables.tuckedIds(s).length >= ChatTables.maxTucked * 2;
    ChatTables.leaving.value = trades ? 0 : t;
  }

  void move(DragUpdateDetails d) {
    if (gone) return;
    final next = dx.value + d.delta.dx;
    dx.value = next;
  }

  Future<void> end(DragEndDetails d) async {
    if (gone) return;
    final w = context.size?.width ?? 400;
    final v = d.velocity.pixelsPerSecond.dx;
    if (dx.value > ChatTables.tuckAt || v > 700) {
      // Swiped right (Eric 2026-11-28): the table closes, with 5 s to undo.
      gone = true;
      await dx.animateTo(w + ChatTables.gap * 2, duration: const Duration(milliseconds: 220), curve: Curves.easeIn);
      if (mounted) ChatTables.close(context, widget.roomId);
      return;
    }
    if (-dx.value > ChatTables.tuckAt || v < -700) {
      gone = true;
      await dx.animateTo(-w - ChatTables.gap * 2, duration: const Duration(milliseconds: 220), curve: Curves.easeIn);
      if (mounted) await ChatTables.tuck(context, widget.roomId);
      ChatTables.leaving.value = 0;
    } else {
      await dx.animateTo(0, duration: const Duration(milliseconds: 300), curve: Curves.easeOutBack);
    }
  }

  @override
  Widget build(BuildContext context) => GestureDetector(
    onHorizontalDragStart: (_) => width = MediaQuery.sizeOf(context).width,
    onHorizontalDragUpdate: move,
    onHorizontalDragEnd: end,
    child: AnimatedBuilder(
      animation: dx,
      child: widget.child,
      // Going right it fades and shrinks a little: it is being closed.
      builder: (_, c) {
        final t = (dx.value / MediaQuery.sizeOf(context).width).clamp(0.0, 1.0);
        return Transform.translate(
          offset: Offset(dx.value, 0),
          child: Opacity(
            opacity: 1 - t * 0.7,
            child: Transform.scale(scale: 1 - t * 0.08, child: c),
          ),
        );
      },
    ),
  );
}

/// A tucked table: its photo peeking from the left edge on a glass tab,
/// with the unread count. It follows the finger anywhere: pull it out to
/// the right over the upper or lower table to put it there (that table
/// tucks in its place), or drag it up / down to keep it beside the other
/// table. A tap brings it back where it was.
class _TuckedTab extends StatefulWidget {
  const _TuckedTab({super.key, required this.chat, required this.onDrop});
  final ChatPreview chat;

  /// How far it was moved, and whether it was pulled out (or tapped).
  final Future<void> Function(Offset moved, bool out) onDrop;
  @override
  State<_TuckedTab> createState() => _TuckedTabState();
}

class _TuckedTabState extends State<_TuckedTab> with SingleTickerProviderStateMixin {
  Offset drag = Offset.zero;
  bool held = false;

  /// A table that just tucked flies in from the right and settles with a
  /// small overshoot (the table "shrinks into" its tab).
  late final enter = AnimationController(vsync: this, duration: const Duration(milliseconds: 480), value: 1);

  @override
  void initState() {
    super.initState();
    if (ChatTables.fresh.remove(widget.chat.roomId)) enter.forward(from: 0);
  }

  @override
  void dispose() {
    enter.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final p = paletteOf(context);
    final c = widget.chat;
    final hidden = ChatTables.tabHeight - ChatTables.tabShow; // part off screen
    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: () => widget.onDrop(Offset.zero, true),
      onPanStart: (_) => setState(() => held = true),
      onPanUpdate: (d) => setState(() => drag += d.delta),
      onPanEnd: (d) {
        final moved = drag;
        final out = moved.dx > ChatTables.pullAt || d.velocity.pixelsPerSecond.dx > 500;
        setState(() {
          drag = Offset.zero;
          held = false;
        });
        widget.onDrop(moved == Offset.zero ? const Offset(0, 0.1) : moved, out);
      },
      child: AnimatedBuilder(
        animation: enter,
        builder: (_, child) {
          final e = Curves.easeOutBack.transform(enter.value);
          return Opacity(
            opacity: Curves.easeOut.transform(enter.value),
            child: Transform.translate(
              offset: Offset((1 - e) * 160, 0),
              child: Transform.scale(scale: 0.5 + 0.5 * e, alignment: Alignment.centerLeft, child: child),
            ),
          );
        },
        child: Align(
          alignment: Alignment.centerLeft,
          child: Transform.translate(
            offset: Offset(drag.dx.clamp(-hidden, 160.0) - hidden, drag.dy),
            child: AnimatedScale(
              scale: held ? 1.08 : 1,
              duration: const Duration(milliseconds: 150),
              child: SizedBox(
                width: ChatTables.tabHeight,
                height: ChatTables.tabHeight,
                child: Stack(
                  clipBehavior: Clip.none,
                  children: [
                    Positioned.fill(
                      child: LiquidGlass(
                        key: Key('tucked-tab-${c.roomId}'),
                        radius: Tokens.radius[2],
                        child: Padding(
                          padding: EdgeInsets.only(left: hidden),
                          child: Center(
                            child: Avatar(name: c.name, size: ChatTables.tabPhoto, squircle: !c.isDirect, userId: c.isDirect ? c.peer : null, roomId: c.roomId),
                          ),
                        ),
                      ),
                    ),
                    if (c.unread > 0)
                      Positioned(
                        right: Tokens.space[0],
                        top: Tokens.space[0],
                        child: Container(
                          key: Key('tucked-badge-${c.roomId}'),
                          constraints: const BoxConstraints(minWidth: 18),
                          height: 18,
                          padding: const EdgeInsets.symmetric(horizontal: 5),
                          alignment: Alignment.center,
                          decoration: BoxDecoration(color: c.muted ? p.secondaryLabel : p.accent, borderRadius: BorderRadius.circular(9)),
                          child: Text(
                            c.unread > 99 ? '99+' : '${c.unread}',
                            style: Tokens.bubbleMeta.style.copyWith(color: p.onAccent, fontWeight: Tokens.semi),
                          ),
                        ),
                      ),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// A table slides up a little and fades in when it is put down. One pulled
/// out of a tab grows out of the spot where the tab was let go, with a
/// springy overshoot, so it is clearly "brought over" (Eric 2026-11-28).
class _Appear extends StatefulWidget {
  const _Appear({super.key, required this.roomId, required this.child});
  final String roomId;
  final Widget child;
  @override
  State<_Appear> createState() => _AppearState();
}

class _AppearState extends State<_Appear> with SingleTickerProviderStateMixin {
  late final a = AnimationController(
    vsync: this,
    duration: Duration(milliseconds: from == null ? 320 : 560),
  );

  /// Where it comes from (global), when pulled out of a tab.
  Offset? from;
  Alignment origin = Alignment.center;
  bool placed = false;

  @override
  void initState() {
    super.initState();
    final arrive = ChatTables.arrive;
    if (arrive != null && arrive.$1 == widget.roomId) {
      ChatTables.arrive = null;
      from = arrive.$2;
      // Measure once laid out, then grow out of that point.
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!mounted) return;
        final box = context.findRenderObject() as RenderBox?;
        if (box != null && box.hasSize) {
          final p = box.globalToLocal(from!);
          origin = Alignment((p.dx / box.size.width) * 2 - 1, (p.dy / box.size.height) * 2 - 1);
        }
        setState(() => placed = true);
        a.forward();
      });
    } else {
      placed = true;
      a.forward();
    }
  }

  @override
  void dispose() {
    a.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    if (!placed) return Opacity(opacity: 0, child: widget.child);
    if (from == null) {
      final t = CurvedAnimation(parent: a, curve: Curves.easeOutCubic);
      return FadeTransition(
        opacity: t,
        child: ScaleTransition(scale: Tween(begin: 0.94, end: 1.0).animate(t), child: widget.child),
      );
    }
    // From a tab-sized dot to the full table, overshooting a little.
    final grow = CurvedAnimation(parent: a, curve: Curves.easeOutBack);
    final fade = CurvedAnimation(
      parent: a,
      curve: const Interval(0, 0.35, curve: Curves.easeOut),
    );
    return FadeTransition(
      opacity: fade,
      child: ScaleTransition(alignment: origin, scale: Tween(begin: 0.16, end: 1.0).animate(grow), child: widget.child),
    );
  }
}

/// One table: the chat's name on top, its latest messages, and a writing
/// bar that sends straight into the chat.
class ChatTable extends StatefulWidget {
  const ChatTable({
    super.key,
    required this.chat,
    required this.onOpen,
    this.onInfo,
    this.onLift,
    this.onLiftEnd,
    this.tag = 'table',
    this.closeIcon = Ic.close,
    this.onClose,
    this.solid = false,
  });

  /// A card in the list (대화 펼치기): no blur behind it (cheaper while the
  /// list scrolls), a quiet grey fill instead of glass.
  final bool solid;
  final ChatPreview chat;

  /// Key prefix ('table', or 'expand' for a chat open in the list).
  final String tag;

  /// The right-hand button: off the table (x), or folded back into its row
  /// (⌃, 대화 펼치기).
  final IconData closeIcon;
  final VoidCallback? onClose;

  /// The top bar dragged up / down (how far), and let go: the tables
  /// trade places. Null with one table.
  final ValueChanged<double>? onLift;
  final VoidCallback? onLiftEnd;

  /// ↖↘: the chat full size. [onInfo]: the photo and name open the
  /// person's profile (group / channel info), like the chat's own header.
  final VoidCallback onOpen;
  final VoidCallback? onInfo;
  @override
  State<ChatTable> createState() => _ChatTableState();
}

class _ChatTableState extends State<ChatTable> with AutomaticKeepAliveClientMixin {
  final input = TextEditingController();
  final focus = FocusNode();
  double liftDy = 0;
  AppState? state;
  List<Msg> msgs = const [];
  Map<String, String> names = const {};
  int members = 0;
  bool loading = false, again = false;
  int tries = 0;

  String get room => widget.chat.roomId;

  @override
  void initState() {
    super.initState();
    focus.addListener(() {
      // A card being written in stays alive while scrolled out of view, so
      // the keyboard does not drop (대화 펼치기, Eric 2026-12-04).
      updateKeepAlive();
      if (focus.hasFocus) {
        ChatTables.focused.value = room;
      } else if (ChatTables.focused.value == room) {
        ChatTables.focused.value = null;
      }
    });
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final s = AppScope.of(context);
    if (s != state) {
      state?.removeListener(load);
      state = s..addListener(load);
      input.text = s.pref('draft:$room', '');
      load();
      if (!widget.chat.isDirect) {
        s.backend.members(room).then((m) {
          if (!mounted) return;
          setState(() {
            members = m.length;
            names = {for (final x in m) x.userId: x.name};
          });
        }, onError: (_) {});
      }
    }
  }

  @override
  void dispose() {
    state?.removeListener(load);
    // What I was writing stays as the chat's draft.
    // (After this frame: the app may not change while the tree is locked.)
    final s = state, text = input.text;
    // A hide session keeps no drafts (검수 F9; 2026-12-04: cards skipped it).
    if (s != null && !s.keepsNoTraces && s.pref('draft:$room', '') != text) unawaited(Future.microtask(() => s.setPref('draft:$room', text)));
    if (ChatTables.focused.value == room) ChatTables.focused.value = null;
    input.dispose();
    focus.dispose();
    super.dispose();
  }

  /// New messages come in live (the app tells every listener).
  Future<void> load() async {
    if (loading) {
      again = true;
      return;
    }
    loading = true;
    try {
      final s = state!;
      final m = await s.backend.timeline(room, limit: 30);
      if (!mounted) return;
      final changed = m.length != msgs.length || (m.isNotEmpty && (msgs.isEmpty || m.last.id != msgs.last.id || m.last.body != msgs.last.body));
      if (changed) setState(() => msgs = m);
      // The table is on screen, so what came in is read (like the chat).
      if (m.isNotEmpty && !m.last.mine && widget.chat.unread > 0 && !s.isRequest(room)) unawaited(s.backend.markRead(room).catchError((_) {}));
      tries = 0;
    } catch (_) {
      // The engine was busy (several cards asking at once): try again soon
      // instead of staying empty until the next new message.
      if (tries++ < 5) Future.delayed(const Duration(milliseconds: 700), () => mounted ? load() : null);
    } finally {
      loading = false;
      if (again && mounted) {
        again = false;
        unawaited(load());
      }
    }
  }

  Future<void> send() async {
    final text = input.text.trim();
    if (text.isEmpty) return;
    input.clear();
    final s = state!;
    unawaited(s.setPref('draft:$room', ''));
    try {
      await s.backend.sendText(room, text);
      await s.refresh();
    } catch (_) {
      // Not sent: the words come back so nothing is lost.
      if (mounted && input.text.isEmpty) input.text = text;
    }
  }

  @override
  bool get wantKeepAlive => focus.hasFocus;

  @override
  Widget build(BuildContext context) {
    super.build(context);
    final p = paletteOf(context);
    final l = L.of(context);
    final s = AppScope.of(context);
    final c = widget.chat;
    final lang = Localizations.localeOf(context).languageCode;
    final sub = c.isDirect ? '' : (c.isChannel ? l.subscribersCount(members) : l.membersCount(members));
    final bubbleMax = MediaQuery.sizeOf(context).width * 0.68;
    final fill = widget.solid ? Color(p.dark ? 0x66000000 : 0x0B000000) : Color(p.dark ? 0x402C2C2E : 0x40FFFFFF);
    return LiquidGlass(
      key: Key('${widget.tag}-$room'),
      radius: Tokens.radius[3],
      flat: widget.solid,
      // A little more fill than plain glass so the list behind shows less
      // (Eric 2026-11-28: "조금만" less see-through).
      child: ColoredBox(
        color: fill,
        child: Column(
          children: [
            // Messages scroll on under the name bar and show through it,
            // fading into the card (Eric 2026-12-05: "글씨 좀 보이게").
            Expanded(
              child: Stack(
                children: [
                  // Latest messages, newest at the bottom.
                  Positioned.fill(
                    child: _UnderHead(
                      name: nameOf(s, c),
                      sub: sub.isNotEmpty && members > 0 ? sub : '',
                      child: ListView.builder(
                        key: Key('${widget.tag}-list-$room'),
                        reverse: true,
                        // Runs on under the name bar (it shows through), but the
                        // oldest message stops below it.
                        padding: EdgeInsets.fromLTRB(Tokens.space[2], ChatTables.head + Tokens.space[0], Tokens.space[2], Tokens.space[0]),
                        itemCount: msgs.length,
                        itemBuilder: (_, i) {
                          final m = msgs[msgs.length - 1 - i];
                          final who = !c.isDirect && !m.mine ? (names[m.sender] ?? '') : '';
                          final ink = m.mine ? p.onAccent : p.label;
                          return Align(
                            alignment: m.mine ? Alignment.centerRight : Alignment.centerLeft,
                            child: Container(
                              margin: const EdgeInsets.symmetric(vertical: 2),
                              padding: EdgeInsets.symmetric(horizontal: Tokens.space[2], vertical: Tokens.space[0] + 2),
                              constraints: BoxConstraints(maxWidth: bubbleMax),
                              decoration: BoxDecoration(color: m.mine ? p.accent : p.incoming, borderRadius: BorderRadius.circular(Tokens.radius[2] + 2)),
                              child: Column(
                                crossAxisAlignment: CrossAxisAlignment.start,
                                mainAxisSize: MainAxisSize.min,
                                children: [
                                  if (who.isNotEmpty)
                                    Text(
                                      who,
                                      maxLines: 1,
                                      style: Tokens.caption.style.copyWith(color: p.accent, fontWeight: FontWeight.w500),
                                    ),
                                  Text.rich(
                                    TextSpan(
                                      children: [
                                        TextSpan(
                                          text: m.viewOnce
                                              ? (m.kind == 'audio' ? l.onceVoice : l.viewOncePhoto)
                                              : previewText(context, kind: m.kind, body: m.body),
                                          style: Tokens.preview.style.copyWith(color: ink),
                                        ),
                                        TextSpan(
                                          text: '  ${DateFormat.jm(lang).format(m.time)}',
                                          style: Tokens.bubbleMeta.style.copyWith(color: ink.withValues(alpha: 0.6)),
                                        ),
                                      ],
                                    ),
                                  ),
                                ],
                              ),
                            ),
                          );
                        },
                      ),
                    ),
                  ),
                  // Header: photo + name (tap = open the chat), open and close.
                  // Dragged up / down it carries the table over the other one.
                  Positioned(
                    top: 0,
                    left: 0,
                    right: 0,
                    child: GestureDetector(
                      key: Key('${widget.tag}-head-$room'),
                      // The whole bar is the handle (its empty middle too, not the list under it).
                      behavior: HitTestBehavior.opaque,
                      onVerticalDragStart: widget.onLift == null ? null : (_) => liftDy = 0,
                      onVerticalDragUpdate: widget.onLift == null ? null : (d) => widget.onLift!(liftDy += d.delta.dy),
                      onVerticalDragEnd: widget.onLift == null ? null : (_) => widget.onLiftEnd?.call(),
                      onVerticalDragCancel: widget.onLift == null ? null : () => widget.onLiftEnd?.call(),
                      child: SizedBox(
                        height: ChatTables.head,
                        child: Padding(
                          padding: EdgeInsets.symmetric(horizontal: Tokens.space[2]),
                          child: Row(
                            children: [
                              Expanded(
                                // Only as wide as photo + name: messages step aside
                                // right behind it (_UnderHead) and show through the
                                // rest of the bar.
                                child: Align(
                                  alignment: Alignment.centerLeft,
                                  child: GestureDetector(
                                    key: Key('${widget.tag}-open-$room'),
                                    behavior: HitTestBehavior.opaque,
                                    onTap: widget.onInfo ?? widget.onOpen,
                                    child: Container(
                                      padding: EdgeInsets.zero,
                                      child: Row(
                                        mainAxisSize: MainAxisSize.min,
                                        children: [
                                          Avatar(
                                            name: c.name,
                                            size: ChatTables.photo,
                                            squircle: !c.isDirect,
                                            userId: c.isDirect ? c.peer : null,
                                            roomId: c.roomId,
                                          ),
                                          SizedBox(width: Tokens.space[1]),
                                          Flexible(
                                            child: Column(
                                              mainAxisAlignment: MainAxisAlignment.center,
                                              crossAxisAlignment: CrossAxisAlignment.start,
                                              children: [
                                                Text(
                                                  nameOf(s, c),
                                                  maxLines: 1,
                                                  overflow: TextOverflow.ellipsis,
                                                  style: Tokens.preview.style.copyWith(color: p.label, fontWeight: FontWeight.w500),
                                                ),
                                                if (sub.isNotEmpty && members > 0)
                                                  Text(sub, maxLines: 1, style: Tokens.navSubtitle.style.copyWith(color: p.secondaryLabel)),
                                              ],
                                            ),
                                          ),
                                        ],
                                      ),
                                    ),
                                  ),
                                ),
                              ),
                              _RoundButton(key: Key('${widget.tag}-full-$room'), icon: Ic.expand, onTap: widget.onOpen),
                              SizedBox(width: Tokens.space[1]),
                              _RoundButton(
                                key: Key('${widget.tag}-close-$room'),
                                icon: widget.closeIcon,
                                onTap: widget.onClose ?? () => ChatTables.remove(s, room),
                              ),
                            ],
                          ),
                        ),
                      ),
                    ),
                  ),
                ],
              ),
            ),
            // Writing bar.
            Padding(
              padding: EdgeInsets.fromLTRB(Tokens.space[2], Tokens.space[0], Tokens.space[2], Tokens.space[2]),
              child: Row(
                children: [
                  Expanded(
                    child: SizedBox(
                      height: ChatTables.field,
                      child: CupertinoTextField(
                        key: Key('${widget.tag}-input-$room'),
                        controller: input,
                        focusNode: focus,
                        // Only a tap outside closes the keyboard, not a swipe
                        // that scrolls the list (Eric 2026-12-04: "대화를 내리고
                        // 올리면 키보드판이 내려간다"; Flutter on phone web drops
                        // focus on any touch outside).
                        // (CupertinoTextField takes onTapUpOutside but never
                        // calls it, so the touch is followed to its end here.)
                        onTapOutside: (e) {
                          final at = e.position, id = e.pointer;
                          void up(PointerEvent u) {
                            if (u is! PointerUpEvent && u is! PointerCancelEvent) return;
                            GestureBinding.instance.pointerRouter.removeRoute(id, up);
                            if (u is PointerUpEvent && mounted && (u.position - at).distance < Tokens.space[2]) focus.unfocus();
                          }

                          GestureBinding.instance.pointerRouter.addRoute(id, up);
                        },
                        placeholder: l.messageHint,
                        textInputAction: TextInputAction.send,
                        onSubmitted: (_) {
                          unawaited(send());
                          focus.requestFocus();
                        },
                        padding: EdgeInsets.symmetric(horizontal: Tokens.space[2]),
                        // 16, not 15: iPhone web zooms the whole page into a
                        // field written smaller than 16 px (Eric 2026-11-28:
                        // the screen came back too big, cut on the right).
                        style: Tokens.preview.style.copyWith(color: p.label, fontSize: ChatTables.fieldFont),
                        placeholderStyle: Tokens.preview.style.copyWith(color: p.secondaryLabel, fontSize: ChatTables.fieldFont),
                        decoration: BoxDecoration(
                          color: p.card.withValues(alpha: p.dark ? 0.55 : 0.75),
                          borderRadius: BorderRadius.circular(ChatTables.field / 2),
                        ),
                      ),
                    ),
                  ),
                  SizedBox(width: Tokens.space[1]),
                  ValueListenableBuilder<TextEditingValue>(
                    valueListenable: input,
                    builder: (_, v, _) => KeepKeyboard(
                      // Phone web: tapping send must not close the keyboard.
                      child: GestureDetector(
                        key: Key('${widget.tag}-send-$room'),
                        onTap: send,
                        // Nothing written yet: a quiet grey circle (never a dark
                        // green one); words in it: the theme colour.
                        child: AnimatedContainer(
                          duration: const Duration(milliseconds: 150),
                          width: ChatTables.field,
                          height: ChatTables.field,
                          decoration: BoxDecoration(
                            color: v.text.trim().isEmpty ? p.label.withValues(alpha: p.dark ? 0.14 : 0.08) : p.accent,
                            shape: BoxShape.circle,
                          ),
                          alignment: Alignment.center,
                          child: BurumyMark(color: v.text.trim().isEmpty ? p.secondaryLabel : p.onAccent, size: 22),
                        ),
                      ),
                    ),
                  ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}

/// Messages run on under the name bar (Eric 2026-12-05 "글씨 좀 보이게"):
/// there they fade a little ([Tokens.cardHeadFade], gone
/// [Tokens.cardHeadFadeBelow] pt below the bar, no hard edge), and they
/// step aside right behind the photo + name and the two round buttons so
/// those stay clear. Fading the messages themselves (not painting a cover
/// over them) keeps the card's own colour in light and dark.
class _UnderHead extends StatelessWidget {
  const _UnderHead({required this.name, required this.sub, required this.child});
  final String name, sub;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final dir = Directionality.of(context);
    double wide(String t, TextStyle st) {
      if (t.isEmpty) return 0;
      final tp = TextPainter(
        text: TextSpan(text: t, style: st),
        textDirection: dir,
        maxLines: 1,
      )..layout();
      final w = tp.width;
      tp.dispose();
      return w;
    }

    final nameW = wide(name, Tokens.preview.style.copyWith(fontWeight: FontWeight.w500));
    final subW = wide(sub, Tokens.navSubtitle.style);
    final words = nameW > subW ? nameW : subW;
    return LayoutBuilder(
      builder: (_, box) {
        final w = box.maxWidth, side = Tokens.space[2], b = ChatTables.button, gap = Tokens.space[1];
        final chipH = ChatTables.photo + Tokens.cardHeadInset * 2;
        final room = w - side * 2 - b * 2 - gap * 2;
        final chipW = (Tokens.cardHeadInset + ChatTables.photo + gap + words + side).clamp(chipH, room < chipH ? chipH : room).toDouble();
        final mid = ChatTables.head / 2;
        final holes = Path()
          ..addRRect(RRect.fromRectAndRadius(Rect.fromLTWH(side - Tokens.cardHeadInset, mid - chipH / 2, chipW, chipH), Radius.circular(chipH / 2)))
          ..addOval(Rect.fromCircle(center: Offset(w - side - b / 2, mid), radius: b / 2 + 1))
          ..addOval(Rect.fromCircle(center: Offset(w - side - b * 1.5 - gap, mid), radius: b / 2 + 1));
        final f = Tokens.cardHeadFade;
        return ShaderMask(
          blendMode: BlendMode.dstIn,
          shaderCallback: (r) => LinearGradient(
            begin: Alignment.topCenter,
            end: Alignment.bottomCenter,
            colors: [for (final a in f) Color.fromRGBO(0, 0, 0, 1 - a)],
            stops: [0, (ChatTables.head / r.height).clamp(0.0, 1.0), ((ChatTables.head + Tokens.cardHeadFadeBelow) / r.height).clamp(0.0, 1.0)],
          ).createShader(r),
          child: ClipPath(clipper: _Holes(holes), child: child),
        );
      },
    );
  }
}

class _Holes extends CustomClipper<Path> {
  _Holes(this.holes);
  final Path holes;

  @override
  // Even-odd (the holes inside the whole) rather than Path.combine, which
  // the web build ignored (2026-12-05).
  Path getClip(Size size) => Path()
    ..fillType = PathFillType.evenOdd
    ..addRect(Offset.zero & size)
    ..addPath(holes, Offset.zero);

  @override
  bool shouldReclip(_Holes old) => true;
}

class _RoundButton extends StatelessWidget {
  const _RoundButton({super.key, required this.icon, required this.onTap});
  final IconData icon;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final p = paletteOf(context);
    return GestureDetector(
      onTap: onTap,
      child: Container(
        width: ChatTables.button,
        height: ChatTables.button,
        decoration: BoxDecoration(
          color: p.label.withValues(alpha: p.dark ? 0.12 : 0.06),
          shape: BoxShape.circle,
        ),
        alignment: Alignment.center,
        child: Icon(icon, size: 16, color: p.label),
      ),
    );
  }
}
