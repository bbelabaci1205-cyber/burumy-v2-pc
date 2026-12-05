// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// 부루미 이모지 (Eric 2026-12-04, thread '이모지 2D·입체로 바꾸기'): every
// phone shows the same big emoji.
//  - Small, inside any text: the app's own emoji font 'BurumyEmoji', made
//    from Microsoft's Fluent Emoji Flat (MIT) by tools/emoji/build_font.sh,
//    on Android, web and PC; the iPhone keeps Apple's own emoji in text
//    (Eric 2026-12-05, like Telegram). See Tokens.emojiFallback.
//  - Big places (a lone emoji message, reactions, emoji status): Fluent
//    Emoji 3D pictures (MIT), the [emoji3dNames] most used ones, shipped in
//    assets/emoji3d/ (256 px WebP). Any other emoji stays the flat one.
// Nothing is fetched from the internet; the text itself stays plain Unicode,
// so copying, searching and other apps see normal emoji.
import 'package:flutter/widgets.dart';

import '../design/tokens.dart';

/// Emoji with a 3D picture: code points in hex joined by '_', without the
/// picture-style mark U+FE0F (tools/emoji/pick_3d.py writes this list).
const emoji3dNames = <String>{
  '1f308', '1f30a', '1f319', '1f31f', '1f327', '1f32d', '1f337', '1f338', '1f339', '1f33b', '1f340', '1f349',
  '1f34c', '1f34e', '1f351', '1f353', '1f354', '1f355', '1f357', '1f359', '1f35a', '1f35c', '1f35f', '1f363',
  '1f366', '1f369', '1f36a', '1f36b', '1f370', '1f371', '1f375', '1f376', '1f377', '1f37a', '1f37b', '1f37d',
  '1f381', '1f382', '1f383', '1f384', '1f388', '1f389', '1f38a', '1f3a4', '1f3a7', '1f3a8', '1f3ac', '1f3ae',
  '1f3b5', '1f3b6', '1f3c0', '1f3c3', '1f3c6', '1f3d6', '1f3e0', '1f3e2', '1f3e5', '1f3eb', '1f414', '1f419',
  '1f41d', '1f422', '1f425', '1f427', '1f428', '1f42c', '1f42d', '1f42f', '1f430', '1f431', '1f433', '1f435',
  '1f436', '1f437', '1f438', '1f43b', '1f43c', '1f440', '1f441', '1f442', '1f443', '1f444', '1f445', '1f446',
  '1f447', '1f448', '1f449', '1f44a', '1f44b', '1f44c', '1f44d', '1f44e', '1f44f', '1f450', '1f476', '1f479',
  '1f47a', '1f47b', '1f47d', '1f47e', '1f47f', '1f480', '1f483', '1f485', '1f490', '1f493', '1f494', '1f495',
  '1f496', '1f497', '1f498', '1f499', '1f49a', '1f49b', '1f49c', '1f49d', '1f49e', '1f4a1', '1f4a2', '1f4a4',
  '1f4a5', '1f4a6', '1f4a8', '1f4a9', '1f4aa', '1f4ab', '1f4ac', '1f4ad', '1f4af', '1f4b0', '1f4b3', '1f4b8',
  '1f4bb', '1f4bc', '1f4c5', '1f4cc', '1f4da', '1f4e2', '1f4f1', '1f4f7', '1f511', '1f512', '1f525', '1f57a',
  '1f590', '1f595', '1f596', '1f5a4', '1f600', '1f601', '1f602', '1f603', '1f604', '1f605', '1f606', '1f607',
  '1f608', '1f609', '1f60a', '1f60b', '1f60c', '1f60d', '1f60e', '1f60f', '1f610', '1f611', '1f612', '1f613',
  '1f614', '1f615', '1f616', '1f617', '1f618', '1f619', '1f61a', '1f61b', '1f61c', '1f61d', '1f61e', '1f61f',
  '1f620', '1f621', '1f622', '1f623', '1f624', '1f625', '1f626', '1f627', '1f628', '1f629', '1f62a', '1f62b',
  '1f62c', '1f62d', '1f62e', '1f62e_200d_1f4a8', '1f62f', '1f630', '1f631', '1f632', '1f633', '1f634', '1f635',
  '1f635_200d_1f4ab', '1f636', '1f637', '1f638', '1f639', '1f63a', '1f63b', '1f63c', '1f63d', '1f63e', '1f63f',
  '1f640', '1f641', '1f642', '1f643', '1f644', '1f645', '1f646', '1f647', '1f648', '1f64b', '1f64c', '1f64f',
  '1f680', '1f687', '1f68c', '1f697', '1f6b6', '1f6d2', '1f90c', '1f90d', '1f90e', '1f90f', '1f910', '1f911',
  '1f912', '1f913', '1f914', '1f915', '1f916', '1f917', '1f918', '1f919', '1f91a', '1f91b', '1f91c', '1f91d',
  '1f91e', '1f91f', '1f920', '1f921', '1f922', '1f923', '1f924', '1f925', '1f926', '1f927', '1f928', '1f929',
  '1f92a', '1f92b', '1f92c', '1f92d', '1f92e', '1f92f', '1f932', '1f933', '1f937', '1f942', '1f947', '1f970',
  '1f971', '1f972', '1f973', '1f974', '1f975', '1f976', '1f978', '1f979', '1f97a', '1f981', '1f984', '1f98a',
  '1f98b', '1f9b4', '1f9b5', '1f9b6', '1f9b7', '1f9bb', '1f9be', '1f9cb', '1f9d0', '1f9d8', '1f9e0', '1f9e1',
  '1f9e7', '1fa75', '1fa76', '1fa77', '1fac0', '1fac1', '1fae1', '1fae2', '1fae3', '1fae5', '1fae8', '1faf0',
  '1faf5', '1faf6', '231b', '23f0', '2600', '2601', '2614', '2615', '261d', '2620', '2639', '263a', '26a0', '26a1',
  '26bd', '26be', '26c4', '26fa', '2705', '2708', '270a', '270b', '270c', '270d', '270f', '2728', '2744', '274c',
  '2753', '2757', '2763', '2764', '2764_200d_1f525', '2764_200d_1fa79', '2b50',
};

/// The picture's key for [text] when it is exactly one emoji we have in 3D.
String? emoji3dName(String text) {
  final t = text.trim();
  if (t.isEmpty || t.characters.length != 1) return null;
  final k = t.runes.where((r) => r != 0xFE0F).map((r) => r.toRadixString(16)).join('_');
  return emoji3dNames.contains(k) ? k : null;
}

/// The asset path of [text]'s 3D picture, or null.
String? emoji3dAsset(String text) {
  final k = emoji3dName(text);
  return k == null ? null : 'assets/emoji3d/$k.webp';
}

/// One emoji, big: the 3D picture when we have it, else the flat font.
/// [size] is the emoji's height in points (the picture fills it; the flat
/// emoji is drawn at the same visual size).
class BigEmojiArt extends StatelessWidget {
  const BigEmojiArt(this.emoji, {super.key, required this.size, this.flat = false});
  final String emoji;
  final double size;

  /// Always the flat one (dense grids, where 3D and flat would mix).
  final bool flat;

  @override
  Widget build(BuildContext context) {
    final asset = flat ? null : emoji3dAsset(emoji);
    if (asset == null) {
      return SizedBox.square(
        dimension: size,
        child: Center(
          child: Text(
            emoji,
            textScaler: TextScaler.noScaling,
            style: TextStyle(fontSize: size * Tokens.emojiFontScale, height: 1, fontFamilyFallback: Tokens.emojiFallback),
          ),
        ),
      );
    }
    final px = (size * MediaQuery.devicePixelRatioOf(context)).ceil().clamp(16, 256);
    return Image.asset(
      asset,
      key: Key('emoji3d-${emoji3dName(emoji)}'),
      width: size,
      height: size,
      cacheWidth: px,
      filterQuality: FilterQuality.medium,
      semanticLabel: emoji,
      errorBuilder: (_, _, _) => Text(emoji, style: TextStyle(fontSize: size * Tokens.emojiFontScale, height: 1, fontFamilyFallback: Tokens.emojiFallback)),
    );
  }
}
