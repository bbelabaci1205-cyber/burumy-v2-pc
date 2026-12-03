// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
import 'package:burumy/ui/common.dart';
import 'package:flutter/cupertino.dart';
import 'package:flutter_test/flutter_test.dart';

String hex(Color c) => c.toARGB32().toRadixString(16).substring(2).toUpperCase();

void main() {
  test('letter avatar top: a little lighter, never neon (Eric 2026-12-03)', () {
    expect(hex(Avatar.topOf(const Color(0xFF00C3D0))), '29D1D5');
    expect(hex(Avatar.topOf(const Color(0xFFFF383C))), 'FF6146');
  });
}
