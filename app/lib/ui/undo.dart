// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// 되돌리기 (Eric 2026-12-04 "실수해도 괜찮게"): every regrettable action
// can be taken back for 5 seconds, with one black capsule above the tab bar.
//
// Two kinds:
//  * [Undo.later]  nothing happens (no server send) until the 5 seconds
//    pass: delete, leave, remove, close... The capsule counts down.
//  * [Undo.done]   already done on this phone only and fully reversible
//    (clear messages, remove a contact or folder...): 5 seconds to put it back.
//
// Only where something is deleted or left (Eric 12-04 "지우거나 뭐 이런 것만");
// archive, mute, pin, hide and block stay as they were.
//
// Leaving the app (it goes to the background or is closed) runs every
// waiting action at once, so what the person meant to do is never lost.
//
// Not used on purpose: the 비상 비밀번호 (hide / delete / account delete)
// and anything else that must look final when someone is forced to use it.
import 'dart:async';

import 'package:flutter/cupertino.dart';

import '../brand/brand.dart';
import '../core/app_state.dart';
import '../design/tokens.dart';
import '../l10n/app_localizations.dart';
import 'common.dart';
import 'glass.dart';

class Undo {
  Undo._();

  /// How long every 되돌리기 lasts.
  static const seconds = 5;

  /// Waiting actions to run now when the app goes away (key -> run).
  static final _hooks = <Object, Future<void> Function()>{};

  /// Something waits for its 5 seconds: run [run] if the app goes away first.
  static void hold(Object key, Future<void> Function() run) => _hooks[key] = run;

  /// It ran or was taken back.
  static void release(Object key) => _hooks.remove(key);

  /// Take [key]'s waiting action out to run it yourself (e.g. on going back).
  static Future<void> Function()? take(Object key) => _hooks.remove(key);

  /// The app goes to the background: do everything that was waiting.
  static Future<void> flushAll() async {
    final all = _hooks.values.toList();
    _hooks.clear();
    for (final run in all) {
      try {
        await run();
      } catch (_) {}
    }
  }

  static _Toast? _shown;

  /// Wait 5 seconds, then [run]. The capsule says [text] with the seconds
  /// left; 되돌리기 calls [onUndo] and [run] never happens.
  static void later(BuildContext context, String Function(int left) text, Future<void> Function() run, {VoidCallback? onUndo}) {
    final left = ValueNotifier<int>(seconds);
    late final _Toast t;
    var over = false;
    Future<void> go() async {
      if (over) return;
      over = true;
      release(t);
      t.close();
      await run();
    }

    t = _Toast(
      text: left,
      words: text,
      onUndo: () {
        if (over) return;
        over = true;
        release(t);
        t.close();
        onUndo?.call();
      },
      // A newer capsule takes this place: what waited here happens now.
      onReplaced: () => unawaited(go()),
    );
    hold(t, go);
    _show(context, t);
    t.timer = Timer.periodic(const Duration(seconds: 1), (x) {
      if (left.value > 1) {
        left.value--;
        return;
      }
      x.cancel();
      unawaited(go());
    });
  }

  /// [text] was just done; 되돌리기 within 5 seconds calls [undo].
  static void done(BuildContext context, String text, Future<void> Function() undo) {
    final left = ValueNotifier<int>(seconds);
    late final _Toast t;
    var over = false;
    t = _Toast(
      text: left,
      words: (_) => text,
      onUndo: () {
        if (over) return;
        over = true;
        t.close();
        unawaited(undo().catchError((_) {}));
      },
      onReplaced: () => over = true,
    );
    _show(context, t);
    t.timer = Timer.periodic(const Duration(seconds: 1), (x) {
      if (left.value > 1) {
        left.value--;
        return;
      }
      x.cancel();
      over = true;
      t.close();
    });
  }

  static void _show(BuildContext context, _Toast t) {
    final before = _shown;
    _shown = t;
    if (before != null && !before.closed) {
      before.close();
      before.onReplaced();
    }
    final family = paletteOf(context).family;
    t.entry = OverlayEntry(builder: (c) => _capsule(c, t, family));
    // [context] may be the top overlay itself (see runChatAction).
    final o = context is StatefulElement && context.state is OverlayState ? context.state as OverlayState : Overlay.of(context, rootOverlay: true);
    o.insert(t.entry!);
  }

  static Widget _capsule(BuildContext c, _Toast t, BrandFamily family) => Positioned(
    left: Tokens.space[3],
    right: Tokens.space[3],
    bottom: FloatingTabBar.room(c) + Tokens.space[1],
    child: ValueListenableBuilder<int>(
      valueListenable: t.text,
      builder: (_, n, _) => Container(
        key: const Key('undo-countdown'),
        padding: EdgeInsets.fromLTRB(Tokens.space[3], Tokens.space[1], Tokens.space[1], Tokens.space[1]),
        decoration: BoxDecoration(color: const Color(0xE6000000), borderRadius: BorderRadius.circular(Tokens.capsule)),
        child: Row(
          children: [
            Expanded(
              child: Text(
                t.words(n),
                style: Tokens.preview.style.copyWith(color: const Color(0xFFFFFFFF), decoration: TextDecoration.none),
              ),
            ),
            CupertinoButton(
              key: const Key('undo-countdown-undo'),
              padding: EdgeInsets.symmetric(horizontal: Tokens.space[2]),
              minimumSize: const Size(0, 36),
              onPressed: t.onUndo,
              // Light accent on the black capsule; blue theme never shows green.
              child: Text(L.of(c).undo, style: Tokens.body.style.copyWith(color: Brand.accent(family, Brightness.dark))),
            ),
          ],
        ),
      ),
    ),
  );
}

class _Toast {
  _Toast({required this.text, required this.words, required this.onUndo, required this.onReplaced});
  final ValueNotifier<int> text;
  final String Function(int left) words;
  final VoidCallback onUndo;
  final VoidCallback onReplaced;
  OverlayEntry? entry;
  Timer? timer;
  bool closed = false;

  void close() {
    if (closed) return;
    closed = true;
    timer?.cancel();
    // Not `mounted`: an entry that is being rebuilt reads as unmounted for
    // a moment, and then the capsule would stay on the screen for good.
    final e = entry;
    entry = null;
    try {
      e?.remove();
    } catch (_) {
      // Its overlay is already gone (the app was rebuilt).
    }
    if (Undo._shown == this) Undo._shown = null;
  }
}

/// "메시지 비우기" (this phone only): done at once, 5 seconds to bring the
/// messages back. [changed] after either step (reload the page).
Future<void> clearChatWithUndo(BuildContext context, String roomId, {Future<void> Function()? changed}) async {
  final app = AppScope.read(context);
  final l = L.of(context);
  final key = 'cleared:$roomId';
  final before = app.pref(key, '');
  await app.setPref(key, '${DateTime.now().millisecondsSinceEpoch}');
  await changed?.call();
  await app.refresh();
  if (!context.mounted) return;
  Undo.done(context, l.clearChatDone, () async {
    await app.setPref(key, before);
    await changed?.call();
    await app.refresh();
  });
}
