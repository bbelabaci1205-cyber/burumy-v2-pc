// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// 큰 글씨 모드 (Eric 2026-12-05, for parents): the whole app is laid out on
// a slightly narrower screen and then drawn [Easy.zoom] times bigger, like
// iPhone 'Display Zoom'. So buttons, icons, photos, gaps AND the places a
// finger can press all grow together, with no screen needing its own
// big-size version. Text grows on top of this with its own slider.
import 'package:flutter/widgets.dart';

class EasyZoom extends StatelessWidget {
  const EasyZoom({super.key, required this.zoom, required this.child});
  final double zoom;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    if (zoom == 1.0) return child;
    return LayoutBuilder(
      builder: (context, box) {
        if (!box.hasBoundedWidth || !box.hasBoundedHeight) return child;
        final mq = MediaQuery.of(context);
        final size = Size(box.maxWidth / zoom, box.maxHeight / zoom);
        return MediaQuery(
          data: mq.copyWith(
            size: size,
            padding: mq.padding / zoom,
            viewPadding: mq.viewPadding / zoom,
            viewInsets: mq.viewInsets / zoom,
            systemGestureInsets: mq.systemGestureInsets / zoom,
            devicePixelRatio: mq.devicePixelRatio * zoom,
          ),
          // FittedBox scales painting and finger hits the same way.
          child: FittedBox(
            fit: BoxFit.fill,
            alignment: Alignment.topLeft,
            child: SizedBox.fromSize(size: size, child: child),
          ),
        );
      },
    );
  }
}
