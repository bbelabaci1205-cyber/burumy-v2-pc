// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// 최근 앱 화면 가리기 (검수 M1): when the phone shows the app switcher, the
// snapshot it takes must not show chats. While the app is not in front,
// a plain cover sits on top (the same way Signal and Telegram do it).
import 'package:flutter/cupertino.dart';
import 'package:flutter/foundation.dart';

import 'common.dart';

class SwitcherCover extends StatefulWidget {
  const SwitcherCover({super.key, required this.child});
  final Widget child;

  @override
  State<SwitcherCover> createState() => _SwitcherCoverState();
}

class _SwitcherCoverState extends State<SwitcherCover> with WidgetsBindingObserver {
  bool covered = false;

  /// Phones only: on the web and computers losing focus is everyday use.
  static bool get _phone => !kIsWeb && (defaultTargetPlatform == TargetPlatform.iOS || defaultTargetPlatform == TargetPlatform.android);

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState st) {
    if (!_phone) return;
    final c = st != AppLifecycleState.resumed;
    if (c != covered) setState(() => covered = c);
  }

  @override
  Widget build(BuildContext context) {
    return Stack(
      textDirection: TextDirection.ltr,
      children: [
        widget.child,
        if (covered) Positioned.fill(child: ColoredBox(color: paletteOf(context).background)),
      ],
    );
  }
}
