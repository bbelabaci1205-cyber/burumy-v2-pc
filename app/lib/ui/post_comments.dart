// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// 댓글 (new-engine channels): comments under one channel post.
// - Anyone following writes; the writer signs it and every phone checks
//   the signature, so a name can't be faked. The server holds only a
//   sealed blob (it doesn't see who wrote what).
// - Long-press my comment (or any, when I run the channel) to delete it,
//   with 5 seconds to take it back like every delete in the app.
// - Layout follows our chat screen: glass title capsule, the post on top,
//   Telegram-size bubbles and composer.
import 'dart:async';

import 'package:flutter/cupertino.dart';

import '../core/app_state.dart';
import '../core/backend.dart';
import '../design/tokens.dart';
import '../l10n/app_localizations.dart';
import 'chat_row_actions.dart' show showInfoBanner;
import 'common.dart';
import 'glass.dart';
import 'ios_route.dart';
import 'keep_keyboard.dart';
import 'name_colors.dart';
import 'wide.dart';
import 'undo.dart';
import '../design/icons.dart';

/// Opens the comments of [post]; the chat refreshes its count after.
Future<void> openPostComments(BuildContext context, String roomId, Msg post) => paneNav(context).push(
  IosPageRoute<void>(
    builder: (_) => PostCommentsPage(roomId: roomId, post: post),
  ),
);

class PostCommentsPage extends StatefulWidget {
  const PostCommentsPage({super.key, required this.roomId, required this.post});
  final String roomId;
  final Msg post;

  @override
  State<PostCommentsPage> createState() => _PostCommentsPageState();
}

class _PostCommentsPageState extends State<PostCommentsPage> {
  final input = TextEditingController();
  List<PostComment>? list;
  bool failed = false;
  bool sending = false;

  /// Deleted on screen, really deleted when the 5 seconds run out.
  PostComment? pending;
  Timer? pendingTimer;
  Timer? poll;

  Backend get b => AppScope.of(context).backend;

  @override
  void initState() {
    super.initState();
    input.addListener(() => setState(() {}));
    WidgetsBinding.instance.addPostFrameCallback((_) => load());
    // New comments from others while the page is open.
    poll = Timer.periodic(const Duration(seconds: 15), (_) => load());
  }

  @override
  void dispose() {
    poll?.cancel();
    if (pendingTimer?.isActive ?? false) {
      pendingTimer!.cancel();
      unawaited(reallyDelete());
    }
    input.dispose();
    super.dispose();
  }

  Future<void> load() async {
    try {
      final got = await b.postComments(widget.roomId, widget.post.id);
      if (mounted) {
        setState(() {
          list = got;
          failed = false;
        });
      }
    } catch (_) {
      if (mounted) setState(() => failed = list == null);
    }
  }

  Future<void> send() async {
    final text = input.text.trim();
    if (text.isEmpty || sending) return;
    setState(() => sending = true);
    try {
      await b.commentPost(widget.roomId, widget.post.id, text);
      input.clear();
      await load();
    } catch (_) {
      if (mounted) showNotice(L.of(context).commentFailed);
    } finally {
      if (mounted) setState(() => sending = false);
    }
  }

  void showNotice(String text) => showInfoBanner(context, L.of(context).comments, text, icon: Ic.warningCircle);

  Future<void> askDelete(PostComment c) async {
    final l = L.of(context);
    final yes = await showCupertinoModalPopup<bool>(
      context: context,
      builder: (ctx) => CupertinoActionSheet(
        actions: [
          CupertinoActionSheetAction(
            key: const Key('comment-delete'),
            isDestructiveAction: true,
            onPressed: () => Navigator.pop(ctx, true),
            child: Text(l.commentDelete),
          ),
        ],
        cancelButton: CupertinoActionSheetAction(onPressed: () => Navigator.pop(ctx, false), child: Text(l.cancel)),
      ),
    );
    if (yes != true || !mounted) return;
    if (pendingTimer?.isActive ?? false) {
      pendingTimer!.cancel();
      await reallyDelete();
    }
    setState(() => pending = c);
    pendingTimer = Timer(const Duration(seconds: 5), reallyDelete);
    // The app closing in the 5 seconds still deletes it.
    Undo.hold(this, () async {
      pendingTimer?.cancel();
      await reallyDelete();
    });
  }

  Future<void> reallyDelete() async {
    Undo.release(this);
    final c = pending;
    if (c == null) return;
    try {
      await b.deleteComment(widget.roomId, widget.post.id, c.n);
    } catch (_) {
      if (mounted) showNotice(L.of(context).commentFailed);
    }
    if (mounted) {
      setState(() => pending = null);
      await load();
    }
  }

  String nameOf(PostComment c) {
    final saved = aliasOf(AppScope.of(context), c.sender);
    return saved.isNotEmpty ? saved : displayId(c.sender).replaceFirst('@', '');
  }

  Widget postCard(Palette p) {
    final m = widget.post;
    final text = (m.body ?? m.caption ?? '').trim();
    return Container(
      key: const Key('comments-post'),
      margin: EdgeInsets.only(bottom: Tokens.space[2]),
      padding: EdgeInsets.symmetric(horizontal: Tokens.space[3], vertical: Tokens.space[2]),
      decoration: BoxDecoration(color: p.incoming, borderRadius: BorderRadius.circular(18)),
      child: Text(
        text.isEmpty ? previewText(context, kind: m.kind, body: m.body, caption: m.caption) : text,
        maxLines: 6,
        overflow: TextOverflow.ellipsis,
        style: Tokens.body.style.copyWith(color: p.label),
      ),
    );
  }

  Widget bubble(Palette p, PostComment c) {
    final l = L.of(context);
    final name = nameOf(c);
    final time = shortTime(context, c.time);
    final row = Row(
      crossAxisAlignment: CrossAxisAlignment.end,
      mainAxisAlignment: c.mine ? MainAxisAlignment.end : MainAxisAlignment.start,
      children: [
        if (!c.mine) ...[Avatar(name: name, size: 30, userId: c.sender), SizedBox(width: Tokens.space[1])],
        Flexible(
          child: Container(
            padding: EdgeInsets.symmetric(horizontal: Tokens.space[3] - 2, vertical: Tokens.space[1] + 1),
            decoration: BoxDecoration(color: c.mine ? p.accent : p.incoming, borderRadius: BorderRadius.circular(18)),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                if (!c.mine) Text(name, style: Tokens.caption.style.copyWith(color: NameColors.colorFor(c.sender, name))),
                if (c.keyChanged)
                  Text(
                    l.commentKeyChanged,
                    key: Key('comment-warn-${c.n}'),
                    style: Tokens.bubbleMeta.style.copyWith(color: Palette.tileOrange),
                  ),
                // Time at the end of the words, like our chat bubbles.
                Wrap(
                  alignment: WrapAlignment.end,
                  crossAxisAlignment: WrapCrossAlignment.end,
                  spacing: Tokens.space[1],
                  children: [
                    Text(c.text, style: Tokens.body.style.copyWith(color: c.mine ? p.onAccent : p.label)),
                    Text(time, style: Tokens.bubbleMeta.style.copyWith(color: (c.mine ? p.onAccent : p.label).withValues(alpha: 0.6))),
                  ],
                ),
              ],
            ),
          ),
        ),
      ],
    );
    return GestureDetector(
      key: Key('comment-${c.n}'),
      behavior: HitTestBehavior.opaque,
      onLongPress: c.canDelete ? () => askDelete(c) : null,
      child: Padding(
        padding: EdgeInsets.symmetric(vertical: Tokens.space[0]),
        child: row,
      ),
    );
  }

  Widget undoBar(Palette p, L l) => Container(
    key: const Key('comment-undo-bar'),
    margin: EdgeInsets.fromLTRB(Tokens.space[2], 0, Tokens.space[2], Tokens.space[1]),
    padding: EdgeInsets.symmetric(horizontal: Tokens.space[3], vertical: Tokens.space[1]),
    decoration: BoxDecoration(color: p.incoming, borderRadius: BorderRadius.circular(Tokens.radius[2] + 2)),
    child: Row(
      children: [
        Expanded(
          child: Text(l.commentDeleted, style: Tokens.body.style.copyWith(color: p.label)),
        ),
        CupertinoButton(
          key: const Key('comment-undo'),
          padding: EdgeInsets.zero,
          minimumSize: const Size(Tokens.closeButton, Tokens.closeButton),
          onPressed: () {
            pendingTimer?.cancel();
            Undo.release(this);
            setState(() => pending = null);
          },
          child: Text(l.undo, style: Tokens.body.style.copyWith(color: p.accent)),
        ),
      ],
    ),
  );

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    final p = paletteOf(context);
    final pad = MediaQuery.paddingOf(context);
    final shown = [...?list?.where((c) => c.n != pending?.n)];
    return CupertinoPageScaffold(
      key: const Key('post-comments-page'),
      backgroundColor: p.chatBackground,
      navigationBar: GlassTopBar.nav(
        leading: const GlassBack(),
        middle: LiquidGlass(
          radius: Tokens.capsule,
          child: Container(
            height: Tokens.closeButton,
            constraints: const BoxConstraints(minWidth: Tokens.titlePillMin),
            padding: EdgeInsets.symmetric(horizontal: Tokens.space[3]),
            alignment: Alignment.center,
            child: Text(list == null || shown.isEmpty ? l.comments : l.commentsCount(shown.length), style: Tokens.navTitle.style.copyWith(color: p.label)),
          ),
        ),
      ),
      child: Column(
        children: [
          Expanded(
            child: ListView(
              key: const Key('comments-list'),
              reverse: true,
              padding: EdgeInsets.fromLTRB(Tokens.space[2], Tokens.space[2], Tokens.space[2], pad.top + GlassTopBar.height + Tokens.space[2]),
              children: [
                for (final c in shown.reversed) bubble(p, c),
                if (list == null && !failed) Padding(padding: EdgeInsets.all(Tokens.space[3]), child: const CupertinoActivityIndicator()),
                if (failed)
                  Padding(
                    padding: EdgeInsets.all(Tokens.space[3]),
                    child: Text(
                      l.commentFailed,
                      textAlign: TextAlign.center,
                      style: Tokens.caption.style.copyWith(color: p.secondaryLabel),
                    ),
                  ),
                if (list != null && shown.isEmpty)
                  Padding(
                    key: const Key('comments-empty'),
                    padding: EdgeInsets.all(Tokens.space[3]),
                    child: Text(
                      l.commentsEmpty,
                      textAlign: TextAlign.center,
                      style: Tokens.caption.style.copyWith(color: p.secondaryLabel),
                    ),
                  ),
                postCard(p),
              ],
            ),
          ),
          if (pending != null) undoBar(p, l),
          // Composer: Telegram size, round send button.
          Padding(
            padding: EdgeInsets.fromLTRB(Tokens.space[2], Tokens.space[1], Tokens.space[2], pad.bottom + Tokens.space[1]),
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.end,
              children: [
                Expanded(
                  child: LiquidGlass(
                    radius: 20,
                    child: CupertinoTextField(
                      key: const Key('comment-input'),
                      controller: input,
                      placeholder: l.commentHint,
                      minLines: 1,
                      maxLines: 5,
                      maxLength: 2000,
                      padding: EdgeInsets.symmetric(horizontal: Tokens.space[3], vertical: Tokens.space[2] - 2),
                      style: Tokens.body.style.copyWith(color: p.label),
                      placeholderStyle: Tokens.body.style.copyWith(color: p.secondaryLabel),
                      decoration: const BoxDecoration(),
                      onSubmitted: (_) => send(),
                    ),
                  ),
                ),
                SizedBox(width: Tokens.space[1]),
                KeepKeyboard(
                  child: GestureDetector(
                    key: const Key('comment-send'),
                    onTap: input.text.trim().isEmpty || sending ? null : send,
                    child: Container(
                      width: 40,
                      height: 40,
                      decoration: BoxDecoration(color: input.text.trim().isEmpty ? p.incoming : p.accent, shape: BoxShape.circle),
                      child: Icon(Ic.arrowUp, size: 20, color: input.text.trim().isEmpty ? p.secondaryLabel : p.onAccent),
                    ),
                  ),
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}
