// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// App lock: one password field. Normal, hide and delete passwords all
// look and feel the same here (same screen, same wait).
import 'package:flutter/cupertino.dart';

import '../core/app_state.dart';
import '../design/tokens.dart';
import '../l10n/app_localizations.dart';
import 'auth_glass.dart';
import 'common.dart';
import '../design/icons.dart';

class LockPage extends StatefulWidget {
  const LockPage({super.key});
  @override
  State<LockPage> createState() => _LockPageState();
}

class _LockPageState extends State<LockPage> {
  final pw = TextEditingController();
  bool busy = false;
  bool wrong = false;

  /// Wrong tries left before everything is erased. Shown only before the
  /// very last try (Eric 2026-12-03, 검수 E6): a count on every wrong try
  /// would tell someone forcing the phone how close the wipe is.
  int? left;

  Future<void> open() async {
    if (busy || pw.text.isEmpty) return;
    setState(() {
      busy = true;
      wrong = false;
    });
    final st = AppScope.of(context);
    final ok = await st.unlock(pw.text);
    if (!mounted) return;
    if (!ok) {
      final n = await st.backend.wipeAfter() - await st.backend.lockFails();
      if (!mounted) return;
      pw.clear();
      setState(() {
        busy = false;
        wrong = true;
        left = n == 1 ? n : null;
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    final ink = AuthGlass.onWhite(paletteOf(context).accent);
    const white = Color(0xFFFFFFFF);
    // Same glass as sign-up (Eric 2026-12-02 "디자인이랑 색상은 통일").
    return GlassBackdrop(
      child: SafeArea(
        child: Padding(
          padding: EdgeInsets.symmetric(horizontal: Tokens.space[4]),
          child: Column(
            children: [
              const Spacer(flex: 2),
              const Icon(Ic.lock, color: white, size: AuthGlass.lockIcon),
              SizedBox(height: Tokens.space[3]),
              Text(l.lockLocked, textAlign: TextAlign.center, style: onGlass(Tokens.cardTitle, weight: Tokens.semi)),
              SizedBox(height: Tokens.space[1]),
              Text(l.lockTitle, textAlign: TextAlign.center, style: onGlass(Tokens.preview, alpha: 0.9)),
              SizedBox(height: Tokens.space[4]),
              // Glass capsule with the white round arrow inside.
              Glass(
                radius: Tokens.capsule,
                child: SizedBox(
                  height: AuthGlass.button,
                  child: Row(
                    children: [
                      SizedBox(width: Tokens.space[4]),
                      Expanded(
                        child: CupertinoTextField(
                          key: const Key('lock-password'),
                          controller: pw,
                          obscureText: true,
                          autofocus: true,
                          autocorrect: false,
                          enableSuggestions: false,
                          enabled: !busy,
                          cursorColor: white,
                          padding: EdgeInsets.symmetric(vertical: Tokens.space[2]),
                          style: onGlass(Tokens.body),
                          placeholder: l.signUpPassword,
                          placeholderStyle: Tokens.body.style.copyWith(color: white.withValues(alpha: 0.6)),
                          decoration: null,
                          onSubmitted: (_) => open(),
                        ),
                      ),
                      Padding(
                        padding: EdgeInsets.all(Tokens.space[1]),
                        child: CupertinoButton(
                          key: const Key('lock-open'),
                          padding: EdgeInsets.zero,
                          minimumSize: Size.zero,
                          onPressed: busy ? null : open,
                          child: Semantics(
                            button: true,
                            label: l.open,
                            child: Container(
                              width: AuthGlass.button - Tokens.space[1] * 2,
                              height: AuthGlass.button - Tokens.space[1] * 2,
                              decoration: const BoxDecoration(color: white, shape: BoxShape.circle),
                              child: busy
                                  ? CupertinoActivityIndicator(color: ink)
                                  : Icon(Ic.arrowRight, color: ink, size: Tokens.closeIcon),
                            ),
                          ),
                        ),
                      ),
                    ],
                  ),
                ),
              ),
              SizedBox(height: Tokens.space[2]),
              SizedBox(
                height: Tokens.space[5],
                child: wrong
                    ? Text(
                        left == null ? l.lockWrong : l.lockLastTry,
                        key: const Key('lock-wrong'),
                        textAlign: TextAlign.center,
                        style: onGlass(Tokens.caption, weight: Tokens.semi),
                      )
                    : null,
              ),
              const Spacer(flex: 3),
            ],
          ),
        ),
      ),
    );
  }
}
