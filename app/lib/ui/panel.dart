// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// A settings page as a centred card on a big window (the PC app, a wide
// browser), instead of a page stretched across the whole window (Eric
// 12-04: 앱 잠금 > 비밀번호 정하기 was a long empty strip on the PC). Pages
// opened from inside stay in the card; the back button on its first page
// closes it. On phones it is the usual page. Only the look changes: the
// passwords go through exactly the same code either way.
import 'package:flutter/cupertino.dart';
import 'package:flutter/foundation.dart' show defaultTargetPlatform, kIsWeb, TargetPlatform;

import 'ios_route.dart';

class Panel {
  const Panel._();

  /// Windows at least this wide get the card.
  static const minWidth = 640.0;
  static const width = 520.0;
  static const maxHeight = 720.0;

  /// A computer (the PC app, or a browser) with a big enough window.
  static bool fits(BuildContext context) => desktop && MediaQuery.sizeOf(context).width >= minWidth;

  static bool get desktop =>
      kIsWeb || const {TargetPlatform.windows, TargetPlatform.macOS, TargetPlatform.linux}.contains(defaultTargetPlatform);

  static Future<void> open(BuildContext context, Widget page) async {
    if (PanelScope.of(context) != null || !fits(context)) {
      await Navigator.of(context).push(IosPageRoute<void>(builder: (_) => page));
      return;
    }
    await showCupertinoModalPopup<void>(
      context: context,
      useRootNavigator: true,
      builder: (c) => _PanelCard(page: page),
    );
  }
}

/// Inside a panel: lets the first page's back button close the card.
class PanelScope extends InheritedWidget {
  const PanelScope({super.key, required this.close, required super.child});
  final VoidCallback close;

  static PanelScope? of(BuildContext context) => context.dependOnInheritedWidgetOfExactType<PanelScope>();

  @override
  bool updateShouldNotify(PanelScope old) => false;
}

class _PanelCard extends StatelessWidget {
  const _PanelCard({required this.page});
  final Widget page;

  @override
  Widget build(BuildContext context) {
    final size = MediaQuery.sizeOf(context);
    final h = (size.height - 96).clamp(360.0, Panel.maxHeight);
    return Center(
      child: Container(
        key: const Key('panel-card'),
        width: Panel.width,
        height: h,
        decoration: BoxDecoration(
          borderRadius: BorderRadius.circular(26),
          boxShadow: const [BoxShadow(color: Color(0x33000000), blurRadius: 40, offset: Offset(0, 16))],
        ),
        child: ClipRRect(
          borderRadius: BorderRadius.circular(26),
          child: MediaQuery(
            data: MediaQuery.of(context).copyWith(size: Size(Panel.width, h), padding: EdgeInsets.zero, viewPadding: EdgeInsets.zero),
            child: PanelScope(
              close: () => Navigator.of(context).pop(),
              child: Navigator(onGenerateRoute: (_) => IosPageRoute<void>(builder: (_) => page)),
            ),
          ),
        ),
      ),
    );
  }
}
