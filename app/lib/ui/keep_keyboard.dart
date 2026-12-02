// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
import 'package:flutter/widgets.dart';

import '../core/phone.dart';

/// Wraps a send button so tapping it keeps the keyboard up (Telegram does):
/// the field keeps focus in Flutter, and on phone web the touch is marked so
/// the browser does not close the keyboard either (Eric 2026-11-28).
class KeepKeyboard extends StatelessWidget {
  const KeepKeyboard({super.key, required this.child});
  final Widget child;

  @override
  Widget build(BuildContext context) => Listener(
    onPointerDown: (_) => Phone.webHoldKeyboard(),
    child: TextFieldTapRegion(child: child),
  );
}
