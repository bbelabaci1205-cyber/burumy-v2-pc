// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// Small shared pieces: palette lookup, avatar, time label.
import 'dart:math' as math;
import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter/cupertino.dart';
import 'package:intl/intl.dart';

import 'formatting.dart';
import '../core/media_tags.dart';
import '../core/app_state.dart';
import '../core/backend.dart';
import '../design/tokens.dart';
import '../l10n/app_localizations.dart';
import '../design/icons.dart';

Palette paletteOf(BuildContext c) => Palette.of(AppScope.of(c).family, CupertinoTheme.brightnessOf(c));

/// No-photo avatar: iOS colours only, no black/grey, top a little lighter,
/// no border (rulebook ch. 4-5).
class Avatar extends StatelessWidget {
  const Avatar({
    super.key,
    required this.name,
    this.size = 54,
    this.squircle = false,
    this.channel = false,
    this.round = false,
    this.userId,
    this.roomId,
    this.owner,
    this.photo,
    this.inRoom,
  });

  /// A person in this group: their photo for this group, if they set one
  /// (방마다 다른 프로필 사진).
  final String? inRoom;

  /// A photo handed in directly (a public link's room before joining).
  final Uint8List? photo;

  /// A channel: its owner's small photo at the bottom right (v1 rule).
  final String? owner;
  final String name;

  /// A chat: "저장한 메시지" shows the bookmark (Telegram and v1).
  final String? roomId;
  final double size;

  /// A group or channel (not a person).
  final bool squircle;

  /// With [squircle]: a channel rather than a group.
  final bool channel;

  /// Always a circle (inside story rings), whatever the shape setting.
  final bool round;

  /// Settings > 모양 > 프로필 모양 (Eric 2026-11-26): people, groups and
  /// channels each a circle or KakaoTalk's rounded square. Only the look
  /// changes; the photo is never cut or stretched.
  static String prefKey(bool room, bool channel) => !room ? 'avatar_people' : (channel ? 'avatar_channels' : 'avatar_groups');
  static String shapeOf(AppState s, bool room, bool channel) => s.pref(prefKey(room, channel), room ? 'rounded' : 'circle');

  ShapeBorder _shape(BuildContext context) {
    final rounded = !round && shapeOf(AppScope.of(context), squircle, channel) == 'rounded';
    return rounded ? RoundedSuperellipseBorder(borderRadius: BorderRadius.circular(size * Tokens.roomKakaoCorner)) : const CircleBorder();
  }

  /// A person: shows the photo I chose for them, if any (나에게만 보이는 사진).
  final String? userId;

  /// Top of a letter avatar's gradient (see [Tokens.avatarTopLift]): our
  /// colour a little lighter to the eye (OKLCH) and turned a little toward
  /// yellow, so it never turns pastel or neon.
  static Color topOf(Color base) {
    double lin(double c) => c <= 0.04045 ? c / 12.92 : math.pow((c + 0.055) / 1.055, 2.4).toDouble();
    double gam(double c) => (c <= 0.0031308 ? 12.92 * c : 1.055 * math.pow(c, 1 / 2.4) - 0.055).clamp(0.0, 1.0).toDouble();
    double cbrt(double x) => math.pow(x, 1 / 3).toDouble();
    final r = lin(base.r), g = lin(base.g), b = lin(base.b);
    final l = cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
    final m = cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
    final s = cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
    final L = 0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s;
    final A = 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s;
    final B = 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s;
    final chroma = math.sqrt(A * A + B * B);
    var hue = math.atan2(B, A) * 180 / math.pi;
    final d = ((110 - hue + 540) % 360) - 180; // OKLCH yellow is at ~110 deg
    hue += d.sign * math.min(d.abs(), Tokens.avatarTopHue);
    final top = math.min(L + Tokens.avatarTopLift, 0.95);
    List<double> rgb(double c) {
      final a = c * math.cos(hue * math.pi / 180), bb = c * math.sin(hue * math.pi / 180);
      final l3 = math.pow(top + 0.3963377774 * a + 0.2158037573 * bb, 3).toDouble();
      final m3 = math.pow(top - 0.1055613458 * a - 0.0638541728 * bb, 3).toDouble();
      final s3 = math.pow(top - 0.0894841775 * a - 1.2914855480 * bb, 3).toDouble();
      return [
        4.0767416621 * l3 - 3.3077115913 * m3 + 0.2309699292 * s3,
        -1.2684380046 * l3 + 2.6097574011 * m3 - 0.3413193965 * s3,
        -0.0041960863 * l3 - 0.7034186147 * m3 + 1.7076147010 * s3,
      ];
    }

    // Keep the chroma, lowering it only as far as the screen needs.
    var out = rgb(chroma);
    for (var k = 1; k <= 100 && out.any((x) => x < -1e-4 || x > 1 + 1e-4); k++) {
      out = rgb(chroma * (1 - k / 100));
    }
    return Color.from(alpha: base.a, red: gam(out[0]), green: gam(out[1]), blue: gam(out[2]));
  }

  /// Same colour for the same name everywhere (avatar, group sender name).
  static Color colorFor(String name) => tint[name] ?? _colors[name.codeUnits.fold<int>(0, (a, b) => a + b) % _colors.length];

  /// Look-only demo: fixed colours for its example names (Eric 2026-11-25:
  /// groups and channels in calm blues so the list is not too colourful).
  static final tint = <String, Color>{};

  static const _colors = [Palette.tileRed, Palette.tileOrange, Palette.tileBlue, Palette.tileIndigo, Palette.tilePurple, Palette.tilePink, Palette.tileTeal];

  @override
  Widget build(BuildContext context) {
    final o = owner;
    if (o != null && o.isNotEmpty) {
      final b = (size * 0.4).roundToDouble();
      return SizedBox(
        width: size,
        height: size,
        child: Stack(
          clipBehavior: Clip.none,
          children: [
            Avatar(name: name, size: size, squircle: squircle, channel: channel, roomId: roomId),
            Positioned(
              right: -b * 0.12,
              bottom: -b * 0.12,
              child: Avatar(key: const Key('owner-badge'), name: displayId(o), size: b, userId: o),
            ),
          ],
        ),
      );
    }
    final s = AppScope.of(context);
    if (roomId != null && roomId == s.savedRoomId) {
      final base = paletteOf(context).accent;
      return Container(
        key: const Key('saved-avatar'),
        width: size,
        height: size,
        decoration: BoxDecoration(
          shape: BoxShape.circle,
          gradient: LinearGradient(
            begin: Alignment.topCenter,
            end: Alignment.bottomCenter,
            colors: [Avatar.topOf(base), base],
          ),
        ),
        child: Icon(Ic.savedMark, size: size * 0.46, color: const Color(0xFFFFFFFF)),
      );
    }
    // A photo I chose for them first, else the one they share with me.
    // A group/channel: the photo its admins set (그룹·채널 사진).
    final rid = roomId;
    final inR = inRoom;
    final mine =
        photo ??
        (userId != null
            ? myPhotoFor(s, userId) ?? (inR != null ? s.memberPhoto(inR, userId!) : null) ?? s.cardPhoto(userId!)
            : (squircle && rid != null ? s.roomPhoto(rid) : null));
    if (mine != null) {
      return ClipPath(
        clipper: ShapeBorderClipper(shape: _shape(context)),
        child: Image.memory(mine, width: size, height: size, fit: BoxFit.cover, gaplessPlayback: true),
      );
    }
    final base = colorFor(name);
    final top = Avatar.topOf(base);
    // IDs start with @: the letter is the first one after it.
    final clean = name.trim().replaceFirst(RegExp('^@'), '');
    final letter = clean.isEmpty ? '?' : clean.characters.first.toUpperCase();
    final fill = LinearGradient(begin: Alignment.topCenter, end: Alignment.bottomCenter, colors: [top, base]);
    return Container(
      width: size,
      height: size,
      alignment: Alignment.center,
      decoration: ShapeDecoration(shape: _shape(context), gradient: fill),
      child: Text(
        letter,
        style: TextStyle(fontFamily: Tokens.font, fontSize: size * 0.42, fontWeight: FontWeight.w500, color: const Color(0xFFFFFFFF)),
      ),
    );
  }
}

/// Chat list time: today = hour, yesterday = word, older = date.
String shortTime(BuildContext c, DateTime t, {DateTime? now}) {
  // Telegram-style: today = time, the last 6 days = weekday only,
  // older = numbers only (11.23; another year 25.11.23).
  final lang = Localizations.localeOf(c).languageCode;
  final n = now ?? DateTime.now();
  final day = DateTime(t.year, t.month, t.day);
  final today = DateTime(n.year, n.month, n.day);
  final ago = today.difference(day).inDays;
  if (ago <= 0) return DateFormat.jm(lang).format(t);
  if (ago < 7) return DateFormat.E(lang).format(t);
  final en = lang == 'en';
  if (t.year == n.year) return en ? '${t.month}/${t.day}' : '${t.month}.${t.day}';
  final yy = (t.year % 100).toString().padLeft(2, '0');
  return en ? '${t.month}/${t.day}/$yy' : '$yy.${t.month}.${t.day}';
}

/// Preview text for a message of any kind.
/// [live]: a 움직이는 사진 says "라이브 포토" instead of "사진".
String previewText(BuildContext c, {required String kind, String? body, String? caption, bool live = false}) =>
    previewTextL(L.of(c), kind: kind, body: body, caption: caption, live: live);

/// Same, without a screen (used for phone notifications).
String previewTextL(L l, {required String kind, String? body, String? caption, bool live = false}) {
  if (live && kind == 'image') {
    final cap = caption == null ? '' : plainText(caption).trim();
    return cap.isEmpty ? l.livePhoto : '${l.livePhoto} · $cap';
  }
  final cap = caption == null ? '' : plainText(caption).trim();
  if (cap.isNotEmpty && const ['image', 'video', 'file'].contains(kind)) {
    final what = kind == 'file' ? (body ?? l.file) : (kind == 'image' ? l.photo : (MediaTags.of(body).gif ? 'GIF' : l.video));
    return '$what · $cap';
  }
  // A video sent with its sound off (bm_…g__ name mark, media_tags.dart) shows as GIF.
  if (kind == 'video' && MediaTags.of(body).gif) return cap.isEmpty ? 'GIF' : 'GIF · $cap';
  // A made sticker travels as a PNG named burumy-sticker-… (sticker_maker.dart).
  if (kind == 'image' && (body ?? '').startsWith('burumy-sticker-')) return l.sticker;
  return switch (kind) {
    'image' => l.photo,
    'video' => l.video,
    'audio' => l.voice,
    'file' => body ?? l.file,
    'locked' => l.messageLocked,
    'sticker' => l.sticker,
    'timer' => l.timer,
    'poll' => '${l.poll}: ${body ?? ''}',
    'checklist' => '${l.checklist}: ${body ?? ''}',
    'meetup' => '${l.meetup}: ${body ?? ''}',
    // 사진 제안 card (tip 373): the engine's short text is just 🖼️.
    'card' when body == '🖼️' => l.photoSuggestPreview,
    'card' || 'pin' => plainText(body ?? ''),
    'verify' => l.verifyRequestLine,
    'contact' => '${l.contactCard}: ${body ?? ''}',
    'location' => l.location,
    'call' => l.callPreview,
    'room_photo' => l.roomPhotoPreview,
    'bubble' => l.attachBubble,
    _ => plainText(body ?? ''),
  };
}

/// IDs are shown without the server part ("@mina", not "@mina:server"):
/// screens never show internal server names (rulebook ch. 6).
String displayId(String userId) {
  final i = userId.indexOf(':');
  return i > 0 ? userId.substring(0, i) : userId;
}

/// iOS Settings-style coloured icon tile (white glyph, near-flat).
/// iOS 27: 28 pt, a little lighter at the top, with a thin light rim
/// (measured from iPhone Settings, 2026-11-24).
Widget iconTile(Color c, IconData i) => Container(
  width: 28,
  height: 28,
  decoration: ShapeDecoration(
    shape: RoundedSuperellipseBorder(
      borderRadius: BorderRadius.circular(7.5),
      side: BorderSide(color: Color.lerp(c, const Color(0xFFFFFFFF), 0.35)!, width: 0.6),
    ),
    gradient: LinearGradient(begin: Alignment.topCenter, end: Alignment.bottomCenter, colors: [Color.lerp(c, const Color(0xFFFFFFFF), 0.08)!, c]),
  ),
  // Filled glyph like iOS 27 Settings (Eric 2026-12-05).
  child: Icon(Ic.solid(i), size: Tokens.tileGlyph, color: const Color(0xFFFFFFFF)),
);

/// iOS grouped-list section title: small, grey, regular weight.
Widget sectionHeader(BuildContext context, String text) => Text(text, style: Tokens.caption.style.copyWith(color: paletteOf(context).secondaryLabel));

/// iOS grouped-list note under a section: small, grey (red for errors).
Widget sectionFooter(BuildContext context, String text, {bool error = false}) =>
    Text(text, style: Tokens.caption.style.copyWith(color: error ? const Color(0xFFFF3B30) : paletteOf(context).secondaryLabel));

/// Name I gave a person in my contacts (kept only on this phone).
/// My own name for a person from 이름 + 성: Korean puts 성 first with no
/// space (김 + 민수 = 김민수), other languages "first last".
String joinName(String first, String last, String lang) {
  final f = first.trim(), g = last.trim();
  if (f.isEmpty || g.isEmpty) return f.isEmpty ? g : f;
  return lang == 'ko' ? '$g$f' : '$f $g';
}

final _photoCache = <String, Uint8List>{};

/// The photo I set for a person; stays in this phone's locked store.
Uint8List? myPhotoFor(AppState s, String? userId) {
  if (userId == null) return null;
  final raw = s.pref('cphoto:$userId', '');
  if (raw.isEmpty) return null;
  return _photoCache['$userId:${raw.hashCode}:${raw.length}'] ??= base64Decode(raw);
}

/// Largest photo kept for a person (the picker makes ~20 KB; a browser
/// may ignore the size hint, so anything bigger is refused).
const myPhotoMaxBytes = 300 * 1024;

/// Saves (or with null removes) the photo; false when it is too big.
Future<bool> setMyPhotoFor(AppState s, String userId, List<int>? bytes) async {
  if (bytes != null && bytes.length > myPhotoMaxBytes) return false;
  _photoCache.removeWhere((k, _) => k.startsWith('$userId:'));
  await s.setPref('cphoto:$userId', bytes == null || bytes.isEmpty ? '' : base64Encode(bytes));
  return true;
}

String aliasOf(AppState s, String? userId) => userId == null ? '' : s.pref('alias:$userId', '').trim();

/// Chat name as I see it: my own name for the person in 1:1 chats.
String nameOf(AppState s, ChatPreview c) {
  final a = c.isDirect ? aliasOf(s, c.peer) : '';
  return a.isNotEmpty ? a : c.name;
}

/// Same, by room, for pages opened with a title.
String titleOf(AppState s, String roomId, String fallback) {
  final c = s.chats.where((x) => x.roomId == roomId).firstOrNull;
  if (c != null && !c.isDirect && c.name.isNotEmpty) return c.name; // renamed groups follow
  final a = c != null && c.isDirect ? aliasOf(s, c.peer) : '';
  return a.isNotEmpty ? a : fallback;
}

/// Messages I cleared on my side ("메시지 비우기") end at this moment.
DateTime? clearedAt(AppState s, String roomId) {
  final v = int.tryParse(s.pref('cleared:$roomId', ''));
  return v == null ? null : DateTime.fromMillisecondsSinceEpoch(v);
}
