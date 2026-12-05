// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// 설정 검색 (Eric 2026-12-05): a search field on top of Settings finds a
// setting by its name or by everyday words ('글자' → 텍스트 크기), shows
// where it lives, and a tap opens that page, scrolls to the row and
// flashes it (settings_kit.dart SettingsJump). The list below is the whole
// index; it is matched on this phone only, nothing is sent anywhere.
//
// Emergency passwords: the result only points at the 개인정보와 보안 row
// that opens the lock page, with no value, so a search never shows
// whether any of them is set.
import 'package:flutter/cupertino.dart';
import 'package:flutter/foundation.dart' show kIsWeb;

import '../core/ai_local.dart';
import '../core/archive_rules.dart' show archiveKeepUnmutedKey;
import '../core/chat_badge.dart';
import '../core/app_state.dart';
import '../core/draft_sync.dart' show draftSyncKey;
import '../core/features.dart';
import '../core/login_safety.dart';
import '../core/translate.dart' show TrPrefs;
import '../design/icons.dart';
import '../design/tokens.dart';
import '../l10n/app_localizations.dart';
import 'archive_settings.dart' show ArchiveSettingsPage;
import 'chat_backup_page.dart';
import 'common.dart';
import 'folders_page.dart';
import 'ios.dart';
import 'ios_route.dart';
import 'settings_kit.dart';
import 'settings_more.dart';
import 'settings_notify.dart';
import 'settings_pages.dart';
import 'tab_trail.dart' show TabTrail;

/// One place a setting lives.
class SettingSpot {
  const SettingSpot({required this.title, required this.path, required this.page, this.target, this.words = '', required this.icon, required this.color, this.value});
  final String title;

  /// Pages from Settings down to the one holding it (shown under the title).
  final List<String> path;
  final Widget Function() page;

  /// Widget key of the row on [page] to scroll to and flash (null: the page itself).
  final String? target;

  /// Everyday words people may type instead of the name (Korean and English).
  final String words;
  final IconData icon;
  final Color color;

  /// What it is set to now (켜짐 / 꺼짐 …), only where that's harmless.
  final String? value;
}

/// Every setting the search knows, in Settings order.
List<SettingSpot> settingSpots(BuildContext context) {
  final l = L.of(context);
  final s = AppScope.of(context);
  final p = paletteOf(context);
  final out = <SettingSpot>[];
  String onOff(String key, bool fallback) => s.on(key, fallback: fallback) ? l.stateOn : l.stateOff;

  // One page: its rows all share the page, the path and (unless given) its icon.
  void page(String name, List<String> above, Widget Function() open, IconData icon, Color color, String words, List<_Row> rows) {
    out.add(SettingSpot(title: name, path: above, page: open, icon: icon, color: color, words: words));
    for (final r in rows) {
      out.add(
        SettingSpot(
          title: r.title,
          path: [...above.skip(1), name].isEmpty ? [name] : [...above.skip(1), name],
          page: r.open ?? open,
          target: r.target,
          words: r.words,
          icon: r.icon ?? icon,
          color: r.color ?? color,
          value: r.pref == null ? null : onOff(r.pref!, r.fallback),
        ),
      );
    }
  }

  final top = [l.tabSettings];
  final look = l.settingsAppearance;

  page(look, top, () => const AppearancePage(), Ic.brush, Palette.tileCyan, '화면 꾸미기 디자인 테마 말풍선 look theme appearance', [
    _Row(l.textSize, 'text-size-row', '글자 글씨 폰트 크기 크게 작게 키우 키워 줄이 작아 커 안보여 잘안보여 font text size bigger smaller', icon: Ic.textSize, color: Palette.tileBlue),
    _Row(l.easyMode, 'pref-easy_mode', '큰글씨 큰 글자 부모님 어르신 엄마 아빠 할머니 할아버지 노안 시니어 쉬운 쉽게 크게 확대 돋보기 잘안보여 안보여 easy big large text senior parents elderly zoom', pref: Easy.pref, icon: Ic.eyeglasses, color: Palette.tileOrange),
    _Row(l.bubbleCorners, 'corner-row', '말풍선 둥글기 둥글게 모서리 각지게 bubble corner round', icon: Ic.copySimple, color: Palette.tileTeal),
    _Row(l.nightMode, 'night-switch', '다크 모드 어두운 화면 검은 밤 눈부셔 눈부심 눈아파 눈이 어둡게 dark night', icon: Ic.moon, color: Palette.tileIndigo),
    _Row(l.autoNight, 'auto-night', '다크 자동 시간 일몰 dark auto schedule', icon: Ic.contrast, color: Palette.tilePurple),
    _Row(l.colorTheme, null, '색깔 색상 강조색 테마 color colour accent theme'),
    _Row(l.pickBackground, 'pick-bg', '배경 벽지 배경화면 사진 대화방 wallpaper background', icon: Ic.image, color: Palette.tileTeal),
    _Row(l.allBackgrounds, 'all-bg', '배경 벽지 배경화면 wallpaper background', icon: Ic.grid, color: Palette.tileIndigo),
    _Row(l.personLook, 'name-color-row', '이름 색 프로필 꾸미기 name color', icon: Ic.textAa, color: Palette.tilePink),
    _Row(l.avatarShape, 'shape-${Avatar.prefKey(false, false)}', '프로필 사진 동그라미 원 네모 사각 avatar shape', icon: Ic.person, color: Palette.tileBlue),
    _Row(l.glassEffect, 'glass-level', '유리 투명 흐림 블러 glass blur transparent'),
    _Row(l.tiltMove, 'pref-tilt', '움직임 기울기 자이로 tilt motion', pref: 'tilt', icon: Ic.move, color: Palette.tileOrange),
    _Row(l.tabTrail, 'pref-${TabTrail.pref}', '탭 애니메이션 점 효과 tab trail', pref: TabTrail.pref, fallback: true, icon: Ic.more, color: Palette.tileTeal),
  ]);

  page(
    l.stickersEmoji,
    [...top, look],
    () => const StickersEmojiPage(),
    Ic.smiley,
    Palette.tilePink,
    '스티커 이모지 이모티콘 sticker emoji',
    [
      _Row(l.quickReaction, 'choice-quick_reaction', '반응 하트 좋아요 reaction like', icon: Ic.heart, color: Palette.tileRed),
      _Row(l.doubleTapReact, 'pref-double_tap_react', '더블탭 두번 반응 좋아요 double tap', pref: 'double_tap_react', fallback: true, icon: Ic.pointing, color: Palette.tileBlue),
      if (Features.emojiStickers) ...[
        _Row(l.suggestStickers, 'pref-suggest_stickers', '스티커 추천 sticker suggest', pref: 'suggest_stickers', fallback: true, icon: Ic.sparkle, color: Palette.tileTeal),
        _Row(l.suggestEmoji, 'pref-suggest_emoji', '이모지 추천 emoji suggest', pref: 'suggest_emoji', fallback: true, icon: Ic.textAbc, color: Palette.tileYellow),
      ],
      _Row(l.bigEmoji, 'pref-big_emoji', '이모지 크게 큰 big emoji', pref: 'big_emoji', fallback: true, icon: Ic.smiley, color: Palette.tileOrange),
      _Row(l.packDynamic, 'pref-pack_dynamic', '스티커 순서 정렬 order', pref: 'pack_dynamic', fallback: true, icon: Ic.sort, color: Palette.tilePurple),
    ],
  );

  page(l.powerSaving, top, () => const PowerSavingPage(), Ic.batteryLow, Palette.tileOrange, '절전 배터리 빨리 닳 전원 저전력 battery power saving drain', [
    _Row(l.powerSaving, 'power-slider', '배터리 절전 모드 battery'),
    _Row(l.uiEffects, 'pref-ui_effects', '애니메이션 효과 움직임 animation effects', pref: 'ui_effects', fallback: true, icon: Ic.sparkle, color: Palette.tilePurple),
    _Row(l.psGlass, 'pref-ps_glass', '유리 투명 흐림 glass blur', pref: 'ps_glass', fallback: true, icon: Ic.stack, color: Palette.tileCyan),
    _Row(l.psPreload, 'pref-ps_preload', '미리 받기 미리 불러오기 preload', pref: 'ps_preload', fallback: true, icon: Ic.download, color: Palette.tileBlue),
  ]);

  page(l.settingsLanguage, top, () => const LanguagePage(), Ic.globe, Palette.tileGrey, '언어 번역 한국어 영어 language translate korean english', [
    _Row(l.trShowButton, 'pref-${TrPrefs.button}', '번역 버튼 translate', pref: TrPrefs.button, icon: Ic.globe, color: Palette.tileBlue),
    _Row(l.trChat, 'pref-${TrPrefs.chat}', '번역 대화 자동 translate', pref: TrPrefs.chat, fallback: true, icon: Ic.chatText, color: Palette.tileIndigo),
    _Row(l.trSkip, 'tr-skip-row', '번역 안 함 제외 translate skip', icon: Ic.block, color: Palette.tileOrange),
    _Row(l.trAppLang, 'pick-system', '앱 언어 한국어 영어 language korean english'),
  ]);

  final notify = l.settingsNotifications;
  page(notify, top, () => const NotificationsPage(), Ic.bell, Palette.tileRed, '알림 소리 진동 푸시 notification alert push', [
    _Row(l.notifyDirect, 'notice-direct', '1:1 개인 대화 알림 direct', icon: Ic.person, color: Palette.tileBlue),
    _Row(l.notifyGroup, 'notice-group', '그룹 단톡 알림 group', icon: Ic.group, color: p.tileGreen),
    _Row(l.notifyChannel, 'notice-channel', '채널 알림 channel', icon: Ic.speaker, color: Palette.tileOrange),
    _Row(l.inAppNotices, 'in-app-row', '앱 안 배너 in-app banner'),
    _Row(l.inAppSound, 'in-app-sound', '소리 벨소리 시끄러 조용 sound loud quiet', pref: 'in_app_sound', fallback: true),
    _Row(l.inAppVibrate, 'in-app-vibrate', '진동 떨림 부르르 vibrate', pref: 'in_app_vibrate', fallback: true),
    _Row(l.inAppPreview, 'in-app-preview', '내용 미리보기 preview', pref: 'in_app_preview', fallback: true),
    _Row(l.reactionNotices, 'notify-reactions', '반응 좋아요 reaction', pref: 'notify_reactions', fallback: true),
    _Row(l.iconBadgeChannels, 'badge-channels', '빨간 숫자 배지 뱃지 badge', pref: badgeChannelsPref, fallback: true),
    _Row(l.iconBadgeMuted, 'badge-muted', '빨간 숫자 배지 뱃지 badge', pref: badgeMutedPref),
    _Row(l.iconBadgeMessages, 'badge-messages', '빨간 숫자 배지 뱃지 badge', pref: badgeMessagesPref, fallback: true),
    _Row(l.focusSchedule, 'focus-row', '방해 금지 집중 수면 잘 때 밤 조용 do not disturb focus sleep', icon: Ic.moon, color: Palette.tileIndigo),
    _Row(l.lockName, 'lock-name', '잠금 화면 이름 lock screen', pref: 'lock_name', fallback: true),
    _Row(l.noticeTextHidden, 'notice-text-switch', '알림 내용 숨기기 가리기 hide'),
    _Row(l.callWaitingTitle, 'call-waiting-tile', '통화 대기 전화 call waiting', icon: Ic.phoneOn, color: p.tileGreen),
    _Row(
      l.sound,
      'sound-row',
      '벨소리 알림음 소리 sound ringtone',
      open: () => NoticeKindPage(kind: 'direct', title: l.notifyDirect),
    ),
    _Row(
      l.mentionsOnly,
      'mentions-only',
      '멘션 골뱅이 부를 때 mention',
      pref: 'mentions_only_group',
      open: () => NoticeKindPage(kind: 'group', title: l.notifyGroup),
    ),
    _Row(l.resetNotices, 'reset-notices', '알림 초기화 처음대로 reset'),
  ]);

  final chats = l.settingsChatsPage;
  page(chats, top, () => const ChatSettingsPage(), Ic.chat, p.tileGreen, '대화 채팅 메시지 chats messages', [
    _Row(l.formattingRow, 'formatting-switch', '굵게 서식 글꼴 formatting bold', pref: 'formatting', fallback: true, icon: Ic.textAa, color: Palette.tileBlue),
    _Row(l.enterSends, 'pref-enter_send', '엔터 줄바꿈 키보드 enter', pref: 'enter_send', icon: Ic.enter, color: p.tileGreen),
    _Row(l.swipeReply, 'pref-swipe_reply', '답장 밀기 스와이프 reply swipe', pref: 'swipe_reply', fallback: true, icon: Ic.reply, color: Palette.tileOrange),
    _Row(l.draftSync, 'draft-sync-switch', '임시 저장 이어쓰기 draft', pref: draftSyncKey, fallback: true, icon: Ic.laptop, color: Palette.tileIndigo),
    if (Features.chatImport) _Row(l.importRow, 'import-row', '카카오톡 왓츠앱 텔레그램 가져오기 import', icon: Ic.saveDown, color: Palette.tileTeal),
    _Row(l.listTop, 'pref-list_top', '검색 폴더 위쪽 search folders', pref: 'list_top', icon: Ic.search, color: Palette.tileTeal),
    if (Features.quietFold) _Row(l.quietFold, 'quiet-fold-row-settings', '조용한 목록 나중에 볼 대화 접기 저녁 모드 방해 금지 quiet fold later', icon: Ic.moon, color: Palette.tilePurple),
    _Row(l.archiveSettings, 'archive-settings-row', '보관함 archive', icon: Ic.archive, color: Palette.tileGrey),
    _Row(l.swipeSettings, 'swipe-actions-row', '밀기 스와이프 swipe', icon: Ic.draw, color: Palette.tileBlue),
    _Row(l.listMedia, 'list-media-switch', '사진 미리보기 목록 media', pref: 'list_media', icon: Ic.image, color: Palette.tileOrange),
    _Row(l.streaks, 'streak-switch', '불꽃 연속 streak', icon: Ic.flame, color: Palette.tileOrange),
    _Row(l.scamWarning, 'pref-scam_warning', '사기 피싱 경고 scam phishing', pref: 'scam_warning', fallback: true, icon: Ic.shieldWarning, color: Palette.tileRed),
    _Row(l.planPick, 'plan-pick-switch', '일정 약속 캘린더 plan calendar', pref: 'plan_pick', icon: Ic.calendar, color: Palette.tileOrange),
    _Row(l.quickReplies, 'quick-replies-row', '빠른 답장 자주 쓰는 문구 quick reply', icon: Ic.chatText, color: Palette.tileYellow),
    _Row(l.awayReply, 'away-row', '자동 응답 부재중 휴가 away auto reply', icon: Ic.sleep, color: Palette.tileIndigo),
    _Row(l.hiddenChats, 'hidden-chats-row', '숨긴 대화 숨김 목록 hidden', icon: Ic.eyeSlash, color: Palette.tileGrey),
    _Row(l.tidyChats, 'tidy-row', '정리 안 쓰는 대화 tidy clean', icon: Ic.sparkle, color: Palette.tileOrange),
    if (Features.ownWay) ...[
      _Row(l.bestFriendSwitch, 'best-friend-switch', '하트 친한 친구 best friend', icon: Ic.heart, color: Palette.tileRed),
      _Row(l.memoriesSwitch, 'memories-switch', '추억 1년 전 memories', icon: Ic.clock, color: Palette.tileYellow),
    ],
    if (LocalAi.onPhone) _Row(l.aiEditorSwitch, 'ai-editor-switch', '인공지능 ai 글 다듬기 editor', icon: Ic.magicWand, color: Palette.tileIndigo),
  ]);

  page(
    l.archiveSettings,
    [...top, chats],
    () => const ArchiveSettingsPage(),
    Ic.archive,
    Palette.tileGrey,
    '보관함 archive',
    [
      _Row(l.archiveKeepUnmuted, 'archive-keep-unmuted', '보관함 계속 보관 archive', pref: archiveKeepUnmutedKey),
      if (Features.loginSafety) _Row(l.strangerArchive, 'archive-strangers', '모르는 사람 보관 stranger', pref: LoginSafety.strangerArchiveKey),
    ],
  );

  page(l.chatFolders, top, () => const FoldersPage(), Ic.folder, Palette.tileOrange, '폴더 분류 탭 folders tabs', [
    _Row(l.folderTags, 'folder-tags', '폴더 태그 이름표 tags', pref: 'folder_tags', fallback: true),
  ]);

  page(l.dataStorage, top, () => const DataPage(), Ic.chartPie, Palette.tileTeal, '데이터 저장 공간 용량 data storage', [
    _Row(l.storageTitle, 'storage-row', '용량 캐시 지우기 정리 꽉 부족 공간 storage cache full space', icon: Ic.chartPie, color: Palette.tileTeal),
    _Row(l.dataUsageTitle, 'data-usage-row', '데이터 사용량 모바일 와이파이 data usage', icon: Ic.sort, color: Palette.tileIndigo),
    _Row(l.dlList, 'dl-list', '다운로드 받은 파일 downloads', icon: Ic.download, color: Palette.tileBlue),
    _Row(l.autoDlCell, 'auto-dl-cell', '자동 다운로드 모바일 데이터 auto download cellular'),
    _Row(l.autoDlWifi, 'auto-dl-wifi', '자동 다운로드 와이파이 auto download wifi'),
    _Row(l.autoplayGif, 'pref-autoplay_gif', '움짤 gif 자동 재생 autoplay', pref: 'autoplay_gif', fallback: true, icon: Ic.filmStrip, color: Palette.tileOrange),
    _Row(l.autoplayVideo, 'pref-autoplay_video', '동영상 자동 재생 video autoplay', pref: 'autoplay_video', fallback: true, icon: Ic.video, color: Palette.tilePink),
    _Row(l.linkPreviews, 'link-preview-switch', '링크 미리보기 link preview', icon: Ic.link, color: Palette.tileBlue),
    if (Features.photoSend) _Row(l.photoHdSetting, 'pref-photo_hd', '화질 고화질 사진 hd quality', pref: 'photo_hd', icon: Ic.image, color: Palette.tileIndigo),
    _Row(l.lowDataCalls, 'pref-low_data_calls', '통화 데이터 절약 call data', pref: 'low_data_calls', icon: Ic.phoneOn, color: p.tileGreen),
  ]);

  page(l.settingsPrivacy, top, () => const PrivacyPage(), Ic.shieldCheck, Palette.tileBlue, '개인정보 보안 프라이버시 privacy security', [
    _Row(l.blockedUsers, 'blocked-row', '차단 막기 막아 싫은 block', icon: Ic.hand, color: Palette.tileRed),
    // No value on these two: search never says if a lock or emergency password is set.
    _Row(l.appLock, 'app-lock', '잠금 잠그 잠가 비밀번호 암호 지문 얼굴 lock passcode pin', icon: Ic.lock, color: Palette.tilePurple),
    _Row(l.hideDeleteRow, 'hide-delete-row', '비상 비밀번호 숨김 삭제 emergency password', icon: Ic.eyeSlash, color: Palette.tileBlue),
    _Row(l.verifyThisDevice, 'verify-row', '인증 기기 확인 verify', icon: Ic.shieldCheck, color: p.tileGreen),
    _Row(l.changePassword, 'password-row', '비밀번호 변경 암호 바꾸기 password', icon: Ic.textAbc, color: Palette.tileOrange),
    _Row(l.deleteAccount, 'delete-account', '탈퇴 계정 삭제 회원 delete account', icon: Ic.trash, color: Palette.tileRed),
    _Row(l.autoLock, 'choice-lock_after', '자동 잠금 시간 auto lock', icon: Ic.timer, color: Palette.tilePurple),
    if (!kIsWeb) _Row(l.remoteWipe, 'remote-wipe-row', '원격 삭제 분실 도난 remote wipe', icon: Ic.broadcast, color: Palette.tileRed),
    _Row(l.defaultTimer, 'default-timer-row', '자동 삭제 사라지는 메시지 없어지 타이머 timer disappearing'),
    _Row(l.undoSend, 'pref-undo_send', '보내기 취소 되돌리기 undo send', pref: 'undo_send'),
    _Row(l.sendRead, 'pref-send_read', '읽음 표시 숫자 1 읽은 거 티 수신 확인 read receipts', pref: 'send_read', fallback: true),
    _Row(l.sendTyping, 'pref-send_typing', '입력 중 표시 typing', pref: 'send_typing', fallback: true),
    _Row(l.whoLastSeen, 'fixed-last-seen', '접속 시간 온라인 마지막 last seen online'),
    _Row(l.whoPhoto, 'choice-who_photo', '프로필 사진 공개 profile photo'),
    _Row(l.whoBio, 'choice-who_bio', '소개 상태 메시지 공개 bio'),
    _Row(l.whoBirthday, 'choice-who_birthday', '생일 공개 birthday'),
    _Row(l.whoForwards, 'fixed-forwards', '전달 forward'),
    _Row(l.birthdayAlert, 'pref-birthday_alert', '생일 알림 birthday', pref: 'birthday_alert'),
    _Row(l.whoCalls, 'choice-who_calls', '전화 통화 받기 calls'),
    _Row(l.whoMessages, 'choice-who_messages', '메시지 받기 messages'),
    _Row(l.whoInvites, 'choice-who_invites', '초대 그룹 invite'),
    _Row(l.noIdSearch, 'pref-no_id_search', '아이디 검색 숨기기 찾기 id search', pref: 'no_id_search'),
    _Row(l.idKey, 'id-key-row', '아이디 열쇠 id key'),
    _Row(l.messageRequests, 'pref-message_requests', '모르는 사람 낯선 요청 스팸 광고 message requests spam stranger', pref: 'message_requests', fallback: true),
    _Row(l.veilList, 'pref-veil_list', '가리기 화면 엿보기 몰래 훔쳐 옆사람 veil peek', pref: 'veil_list'),
    _Row(l.veilAll, 'pref-veil_all', '가리기 화면 엿보기 몰래 veil', pref: 'veil_all'),
    _Row(l.panic, 'pref-panic', '흔들기 패닉 급할 때 panic', pref: 'panic'),
    _Row(l.autoDeleteRow, 'choice-auto_delete_months', '계정 자동 삭제 미접속 inactive', icon: Ic.trash, color: Palette.tileGrey),
    _Row(l.linkOpenTitle, 'link-open-row', '링크 브라우저 열기 browser'),
    _Row(l.showErrors, 'pref-show_errors', '오류 에러 로그 error log', pref: 'show_errors'),
  ]);

  page(l.chatBackup, top, () => const ChatBackupPage(), Ic.cloudUpload, p.tileGreen, '백업 복원 저장 backup restore', const []);
  page(l.accountManage, top, () => const AccountPage(), Ic.contactsOn, Palette.tileGrey, '계정 아이디 account id', [_Row(l.myId, 'account-id', '내 아이디 복사 my id')]);
  page(l.devices, top, () => const DevicesPage(), Ic.laptop, p.tileBlack, '기기 연결 pc 컴퓨터 로그인 devices computer', const []);
  page(l.faq, top, () => const FaqPage(), Ic.help, Palette.tileTeal, '도움말 질문 help faq', const []);
  page(l.featureTour, top, () => const FeatureTourPage(), Ic.lightbulb, Palette.tileYellow, '기능 소개 둘러보기 tour', const []);
  page(l.aboutApp, top, () => const AboutPage(), Ic.info, Palette.tileGrey, '버전 정보 라이선스 about version', const []);
  return out;
}

/// One row inside a page, for [settingSpots].
class _Row {
  const _Row(this.title, this.target, this.words, {this.pref, this.fallback = false, this.icon, this.color, this.open});
  final String title;
  final String? target;
  final String words;

  /// The on/off it shows (a [PrefSwitch] key) — never for locks or passwords.
  final String? pref;
  final bool fallback;
  final IconData? icon;
  final Color? color;

  /// A deeper page than the one it's listed under.
  final Widget Function()? open;
}

String _plain(String v) => v.toLowerCase().replaceAll(RegExp(r'\s+'), '');

/// Spots matching [query], best first: name starts with it, name has it,
/// an everyday word has it, then the page it's on has it. Every word typed
/// must match ('알림 소리' → sound rows on the 알림 pages).
List<SettingSpot> searchSpots(List<SettingSpot> all, String query) {
  final parts = query.trim().split(RegExp(r'\s+')).map(_plain).where((w) => w.isNotEmpty).toList();
  if (parts.isEmpty) return const [];
  int? rank(SettingSpot t) {
    final title = _plain(t.title);
    final words = t.words.toLowerCase().split(RegExp(r'\s+')).where((w) => w.isNotEmpty).toList();
    final path = _plain(t.path.join());
    var worst = 0;
    for (final q in parts) {
      final int r;
      if (title.startsWith(q)) {
        r = 0;
      } else if (title.contains(q)) {
        r = 1;
      } else if (words.any((w) => w.contains(q) || (w.length > 1 && q.contains(w)))) {
        r = 2;
      } else if (path.contains(q)) {
        r = 3;
      } else {
        return null;
      }
      if (r > worst) worst = r;
    }
    return worst;
  }

  final hits = <(int, int, SettingSpot)>[];
  for (var i = 0; i < all.length; i++) {
    final r = rank(all[i]);
    if (r != null) hits.add((r, i, all[i]));
  }
  // 문장으로 묻기 (Eric 2026-12-05, works on every phone, no AI, nothing
  // sent): when the words don't all match, read it as a question —
  // "글자 키우려면 어떻게 해?" → 글자, 키우 — and show what most of them hit.
  if (hits.isEmpty) return askSpots(all, query);
  hits.sort((a, b) => a.$1 != b.$1 ? a.$1 - b.$1 : a.$2 - b.$2);
  return _unique([for (final h in hits) h.$3]);
}

/// The same name on two pages (e.g. GIF 자동 재생) stays; exact twins go.
List<SettingSpot> _unique(List<SettingSpot> list) {
  final seen = <String>{};
  return [
    for (final t in list)
      if (seen.add('${t.title}|${t.path.join('/')}|${t.target}')) t,
  ];
}

/// Words that only make a question a question.
const _askFiller = {
  '어떻게', '어떡해', '어디', '어디서', '어디에', '뭐', '무엇', '왜', '설정', '방법', '하는', '법', '좀', '너무', '해줘', '해주세요', '알려줘',
  '하고', '싶어', '싶어요', '돼', '되나요', '있나요', '없나요', '바꾸기', '바꾸려면', '바꾸고', '바꿔', '켜기', '끄기', '켜고', '끄고', '내', '나', '제',
  'how', 'do', 'i', 'to', 'the', 'a', 'my', 'can', 'where', 'what', 'is', 'change', 'turn', 'on', 'off', 'make', 'setting', 'settings',
};

/// Endings stripped from a question word, longest first.
const _askEndings = [
  '하려면', '으려면', '려면', '하고싶어요', '하고싶어', '고싶어요', '고싶어', '싶어요', '싶어', '할래요', '할래', '하나요', '나요', '해요', '어요', '아요',
  '해줘', '줘', '에서', '으로', '로', '은', '는', '이', '가', '을', '를', '에', '도', '요',
];

String _stem(String w) {
  var s = w.replaceAll(RegExp(r'[?!.,~…]'), '');
  for (final e in _askEndings) {
    if (s.length > e.length + 1 && s.endsWith(e)) return s.substring(0, s.length - e.length);
  }
  return s;
}

/// Spots for a question: each meaningful word scores where it hits; the
/// best scorers first (up to 8). Nothing → empty.
List<SettingSpot> askSpots(List<SettingSpot> all, String query) {
  final stems = <String>{
    for (final w in query.toLowerCase().split(RegExp(r'\s+')))
      if (!_askFiller.contains(w.replaceAll(RegExp(r'[?!.,~…]'), '')))
        if (_stem(w) case final s when s.isNotEmpty && !_askFiller.contains(s)) s,
  };
  if (stems.isEmpty) return const [];
  bool hit(String s, String title, List<String> words) =>
      title.contains(s) || words.any((w) => w == s || (s.length > 1 && (w.contains(s) || (w.length > 1 && s.contains(w)))));
  final scored = <(int, int, SettingSpot)>[];
  for (var i = 0; i < all.length; i++) {
    final t = all[i];
    final title = _plain(t.title);
    final words = t.words.toLowerCase().split(RegExp(r'\s+')).where((w) => w.isNotEmpty).toList();
    var n = 0;
    for (final s in stems) {
      if (hit(s, title, words)) n += title.contains(s) ? 3 : 2;
    }
    if (n > 0) scored.add((n, i, t));
  }
  if (scored.isEmpty) return const [];
  scored.sort((a, b) => a.$1 != b.$1 ? b.$1 - a.$1 : a.$2 - b.$2);
  final best = scored.first.$1;
  // Keep the strong answers; a word that hit only loosely doesn't flood the list.
  return _unique([for (final s in scored) if (s.$1 * 2 >= best) s.$3]).take(8).toList();
}

/// What the phone's AI is told: answer from this numbered list only.
String settingsAiRules(L l, String list) =>
    'You help people find settings in the Burumy messenger app. '
    'Answer in the language of the question (Korean: polite 해요체), in at most two short sentences, '
    'saying which setting to change and what it does. Use ONLY settings from this list:\n$list\n'
    'On the last line write PICK: and the number of the best setting, or PICK: none.';

/// Splits the AI's reply into the words to show and the picked number.
(String, int?) readSettingsAnswer(String out, int count) {
  final m = RegExp(r'PICK:\s*(\d+|none)', caseSensitive: false).firstMatch(out);
  final text = out.replaceAll(RegExp(r'PICK:.*', caseSensitive: false), '').trim();
  final n = m == null ? null : int.tryParse(m.group(1)!);
  return (text, n != null && n >= 0 && n < count ? n : null);
}

/// The search box at the top of Settings: looks like a field, opens the
/// search page (which has the real field, already focused).
class SettingsSearchBox extends StatelessWidget {
  const SettingsSearchBox({super.key});

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    return Padding(
      padding: EdgeInsets.fromLTRB(Tokens.space[3], 0, Tokens.space[3], Tokens.space[3]),
      child: GestureDetector(
        key: const Key('settings-search'),
        behavior: HitTestBehavior.opaque,
        onTap: () => Navigator.of(context).push(
          PageRouteBuilder<void>(
            transitionDuration: const Duration(milliseconds: 180),
            reverseTransitionDuration: const Duration(milliseconds: 160),
            pageBuilder: (_, _, _) => const SettingsSearchPage(),
            transitionsBuilder: (_, a, _, child) => FadeTransition(opacity: a, child: child),
          ),
        ),
        child: AbsorbPointer(
          child: CupertinoSearchTextField(
            prefixIcon: const Icon(Ic.search),
            suffixIcon: const Icon(Ic.clear),
            borderRadius: const BorderRadius.all(Radius.circular(18)),
            placeholder: l.settingsSearchHint,
          ),
        ),
      ),
    );
  }
}

class SettingsSearchPage extends StatefulWidget {
  const SettingsSearchPage({super.key});

  @override
  State<SettingsSearchPage> createState() => _SettingsSearchPageState();
}

class _SettingsSearchPageState extends State<SettingsSearchPage> {
  String query = '';

  /// The phone has its own AI (iPhone 15 Pro and later on iOS 26+,
  /// Gemini Nano Android phones). Everywhere else the card never shows.
  bool aiHere = false;

  /// The question the answer below is for, the answer, and where it points.
  String? askedFor, answer;
  SettingSpot? answerSpot;
  bool asking = false;

  @override
  void initState() {
    super.initState();
    LocalAi.available().then((v) {
      if (mounted && v) setState(() => aiHere = true);
    });
  }

  /// Asks the phone's own AI. It only gets the setting names (never chats,
  /// passwords or anything about me) and must pick one of them.
  Future<void> ask(List<SettingSpot> found) async {
    final q = query.trim();
    if (q.isEmpty || asking) return;
    final l = L.of(context);
    final all = settingSpots(context);
    final pool = (found.isNotEmpty ? found : all).take(40).toList();
    final list = [for (final (i, t) in pool.indexed) '$i. ${t.title} (${t.path.join(' > ')})'].join('\n');
    setState(() {
      asking = true;
      askedFor = q;
      answer = null;
      answerSpot = null;
    });
    try {
      final out = await LocalAi.run(rules: settingsAiRules(l, list), text: q);
      final (text, pick) = readSettingsAnswer(out, pool.length);
      if (!mounted) return;
      setState(() {
        answer = text.isEmpty ? l.settingsAiFail : text;
        answerSpot = pick == null ? null : pool[pick];
      });
    } on AiError {
      if (mounted) setState(() => answer = l.settingsAiFail);
    } finally {
      if (mounted) setState(() => asking = false);
    }
  }

  /// The AI card on top of the results: a button first, then its answer
  /// with a button to that setting.
  Widget aiCard(BuildContext context, List<SettingSpot> found) {
    final l = L.of(context);
    final p = paletteOf(context);
    final fresh = askedFor == query.trim();
    return IosSection(
      key: const Key('settings-ai'),
      margin: EdgeInsets.fromLTRB(IosSection.sideMargin, Tokens.space[2], IosSection.sideMargin, 0),
      footer: sectionFooter(context, l.settingsAiPrivacy),
      children: [
        if (!fresh || (answer == null && !asking))
          IosTile(
            key: const Key('settings-ai-ask'),
            leading: iconTile(Palette.tileIndigo, Ic.chatText),
            title: Text(l.settingsAiAsk, style: TextStyle(color: p.accent)),
            onTap: () => ask(found),
          )
        else if (asking)
          IosTile(
            leading: iconTile(Palette.tileIndigo, Ic.chatText),
            title: Text(l.settingsAiThinking),
            trailing: const CupertinoActivityIndicator(),
          )
        else ...[
          Padding(
            padding: EdgeInsets.fromLTRB(20, Tokens.space[2], 17, Tokens.space[2]),
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                iconTile(Palette.tileIndigo, Ic.chatText),
                SizedBox(width: IosTile.gap),
                Expanded(child: Text(answer!, key: const Key('settings-ai-answer'), style: Tokens.body.style.copyWith(color: p.label))),
              ],
            ),
          ),
          if (answerSpot != null)
            IosTile(
              key: const Key('settings-ai-go'),
              leading: iconTile(answerSpot!.color, answerSpot!.icon),
              title: Text(answerSpot!.title, style: TextStyle(color: p.accent)),
              subtitle: Text(answerSpot!.path.join(' › '), maxLines: 1, overflow: TextOverflow.ellipsis, style: Tokens.caption.style),
              trailing: const IosChevron(),
              onTap: () => open(answerSpot!),
            ),
        ],
      ],
    );
  }

  Future<void> open(SettingSpot t) async {
    FocusManager.instance.primaryFocus?.unfocus();
    SettingsJump.to(t.target);
    await Navigator.of(context).push(IosPageRoute<void>(builder: (_) => t.page()));
    SettingsJump.to(null);
  }

  /// The title with the typed words in the accent colour (mockup 2).
  Widget titleOf(BuildContext context, String title) {
    final p = paletteOf(context);
    final q = query.trim().toLowerCase();
    final at = q.isEmpty ? -1 : title.toLowerCase().indexOf(q);
    if (at < 0) return Text(title);
    return Text.rich(
      TextSpan(
        children: [
          TextSpan(text: title.substring(0, at)),
          TextSpan(
            text: title.substring(at, at + q.length),
            style: TextStyle(color: p.accent),
          ),
          TextSpan(text: title.substring(at + q.length)),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    final p = paletteOf(context);
    final found = searchSpots(settingSpots(context), query);
    return CupertinoPageScaffold(
      backgroundColor: p.background,
      child: SafeArea(
        bottom: false,
        child: Column(
          children: [
            Padding(
              padding: EdgeInsets.fromLTRB(Tokens.space[3], Tokens.space[1], Tokens.space[3], Tokens.space[1]),
              child: Row(
                children: [
                  Expanded(
                    child: CupertinoSearchTextField(
                      key: const Key('settings-search-field'),
                      autofocus: true,
                      prefixIcon: const Icon(Ic.search),
                      suffixIcon: const Icon(Ic.clear),
                      borderRadius: const BorderRadius.all(Radius.circular(18)),
                      placeholder: l.settingsSearchHint,
                      onChanged: (v) => setState(() => query = v),
                    ),
                  ),
                  GestureDetector(
                    key: const Key('settings-search-cancel'),
                    behavior: HitTestBehavior.opaque,
                    onTap: () => Navigator.of(context).pop(),
                    child: Padding(
                      padding: EdgeInsets.only(left: Tokens.space[2], top: Tokens.space[1], bottom: Tokens.space[1]),
                      child: Text(l.cancel, style: Tokens.body.style.copyWith(color: p.accent)),
                    ),
                  ),
                ],
              ),
            ),
            Expanded(
              child: query.trim().isEmpty
                  ? const SizedBox.shrink()
                  : ListView(
                      keyboardDismissBehavior: ScrollViewKeyboardDismissBehavior.onDrag,
                      padding: EdgeInsets.only(bottom: MediaQuery.paddingOf(context).bottom + Tokens.space[5]),
                      children: [
                        // AI 대답 (Eric 2026-12-05): only on phones with their own AI.
                        if (aiHere) aiCard(context, found),
                        if (found.isEmpty)
                          Padding(
                            padding: EdgeInsets.fromLTRB(Tokens.space[5], Tokens.space[5], Tokens.space[5], 0),
                            child: Column(
                              children: [
                                Text(
                                  l.settingsSearchNone,
                                  key: const Key('settings-search-none'),
                                  style: Tokens.cardTitle.style.copyWith(color: p.label),
                                ),
                                SizedBox(height: Tokens.space[1]),
                                Text(
                                  l.settingsSearchNoneTip,
                                  textAlign: TextAlign.center,
                                  style: Tokens.body.style.copyWith(color: p.secondaryLabel),
                                ),
                              ],
                            ),
                          )
                        else
                          IosSection(
                            margin: EdgeInsets.fromLTRB(IosSection.sideMargin, Tokens.space[2], IosSection.sideMargin, 0),
                            header: sectionHeader(context, l.settingsSearchCount(found.length)),
                            children: [
                              for (final (i, t) in found.indexed)
                                IosTile(
                                  key: Key('settings-hit-$i'),
                                  leading: iconTile(t.color, t.icon),
                                  title: titleOf(context, t.title),
                                  subtitle: Text(t.path.join(' › '), maxLines: 1, overflow: TextOverflow.ellipsis, style: Tokens.caption.style),
                                  additionalInfo: t.value == null ? null : Text(t.value!),
                                  trailing: const IosChevron(),
                                  onTap: () => open(t),
                                ),
                            ],
                          ),
                      ],
                    ),
            ),
          ],
        ),
      ),
    );
  }
}
