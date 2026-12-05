// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// QR 새 기기 로그인 (2026-12-04): reading the new engine's link QR on the
// approving phone (kind + freshness) and the device names in the list.
import 'package:burumy/l10n/app_localizations_ko.dart' show LKo;
import 'package:burumy/core/qr_read.dart';
import 'package:burumy/ui/link_pc.dart';
import 'package:burumy/ui/settings_pages.dart' show deviceTitle;
import 'package:flutter_test/flutter_test.dart';

void main() {
  final t = DateTime.utc(2026, 12, 4, 13);
  final s = t.millisecondsSinceEpoch ~/ 1000;
  final card = 'A' * 128;

  test('kind and freshness come from the QR', () {
    expect(PcLinkCode.linkInfo('burumy-link:v2:$card.200.p.$s', t), (phone: true, fresh: true));
    expect(PcLinkCode.linkInfo('burumy-link:v2:$card.200.c.$s', t), (phone: false, fresh: true));
    // 3 minutes + 2 for clocks, then stale; far future too.
    expect(PcLinkCode.linkInfo('burumy-link:v2:$card.200.p.${s - 300}', t)!.fresh, true);
    expect(PcLinkCode.linkInfo('burumy-link:v2:$card.200.p.${s - 301}', t)!.fresh, false);
    expect(PcLinkCode.linkInfo('burumy-link:v2:$card.200.p.${s + 121}', t)!.fresh, false);
    // Not ours / old formats.
    for (final bad in ['', 'hello', 'burumy-link:v1:$card.200', 'burumy-link:v2:$card.200.x.$s', 'burumy-link:v2:$card.200.p.$s.9']) {
      expect(PcLinkCode.linkInfo(bad, t), isNull, reason: bad);
    }
  });

  test('the camera hands link QRs to the device-link questions', () {
    expect(QrTarget.of('burumy-link:v2:$card.200.p.$s', t).kind, 'pc');
  });

  test('device names read as words', () {
    final l = LKo();
    expect(deviceTitle(l, 'd1a2b3c4d'), '휴대폰 · 3c4d');
    expect(deviceTitle(l, 'pc1a2b3c'), 'PC · 2b3c');
    expect(deviceTitle(l, 'Burumy iPhone'), 'Burumy iPhone');
  });
}
