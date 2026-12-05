// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// Settings > App Lock: normal password, hide/delete passwords and the
// people & chats they act on.
import 'package:flutter/cupertino.dart';

import '../core/app_state.dart';
import '../core/accounts.dart';
import '../core/backend.dart';
import '../design/tokens.dart';
import '../l10n/app_localizations.dart';
import 'accounts_ui.dart';
import 'common.dart';
import 'ios.dart';
import 'glass.dart';
import 'ios_route.dart';
import 'panel.dart' show PanelScope;
import 'settings_kit.dart' show HeaderCard, PrefChoice, group;
import '../design/icons.dart';

/// Shared look for one or two password fields.
Widget passwordField(BuildContext context, TextEditingController c, String hint, {Key? key, bool autofocus = false, ValueChanged<String>? onSubmitted}) {
  final p = paletteOf(context);
  return Padding(
    padding: EdgeInsets.symmetric(horizontal: Tokens.space[1]),
    child: CupertinoTextField(
      key: key,
      controller: c,
      obscureText: true,
      // The keyboard never learns or suggests it (검수 D4).
      autocorrect: false,
      enableSuggestions: false,
      enableIMEPersonalizedLearning: false,
      keyboardType: TextInputType.visiblePassword,
      autofocus: autofocus,
      onSubmitted: onSubmitted,
      placeholder: hint,
      decoration: null,
      style: Tokens.body.style.copyWith(color: p.label),
      padding: EdgeInsets.symmetric(horizontal: Tokens.space[1], vertical: Tokens.space[2]),
    ),
  );
}

class AppLockPage extends StatefulWidget {
  const AppLockPage({super.key});
  @override
  State<AppLockPage> createState() => _AppLockPageState();
}

class _AppLockPageState extends State<AppLockPage> {
  bool? isSet;

  /// The normal password, once typed on this visit (kept only in memory).
  String? normal;
  bool hideSession = false;
  bool hideOn = false;
  int wipeN = 10;
  final gate = TextEditingController();
  String? error;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (isSet == null) refresh();
  }

  Future<void> refresh() async {
    final b = AppScope.of(context).backend;
    final s = await b.lockIsSet();
    final on = await b.hideActive();
    final w = await b.wipeAfter();
    if (mounted) {
      setState(() {
        isSet = s;
        hideSession = b.sessionRole == 'hide';
        hideOn = on;
        wipeN = w;
      });
    }
  }

  Future<void> enter() async {
    final b = AppScope.of(context).backend;
    try {
      // Only checks the normal password (what is set is never shown).
      await b.extrasSet(gate.text);
      // The keyboard goes away: on phones a focused field left behind ate the
      // next tap (검수: 숨김 비밀번호 row did nothing on the first touch).
      FocusManager.instance.primaryFocus?.unfocus();
      setState(() {
        normal = gate.text;
        error = null;
      });
      gate.clear();
    } catch (_) {
      setState(() => error = L.of(context).lockWrong);
    }
  }

  Future<void> push(Widget page) async {
    await Navigator.of(context).push(IosPageRoute(builder: (_) => page));
    await refresh();
  }

  /// Any extra password: always "set a new one" (or turn it off). Right
  /// after saving, what it acts on is chosen afresh (it starts empty).
  Future<void> setExtra(String role, String title, String info) async {
    final st = AppScope.of(context);
    final b = st.backend;
    final n = normal!;
    final l = L.of(context);
    String? fresh;
    await Navigator.of(context).push(
      IosPageRoute(
        builder: (_) => PasswordPage(
          title: title,
          info: role == 'hide' && !hideSession ? '$info\n\n${l.hideResetNote}' : info,
          onSave: (pw) async {
            await b.setExtraPassword(n, role, pw);
            fresh = pw;
            // Outside a hide session the old hide note is gone: the
            // accounts it hid go too (검수 2026-12-04 W2).
            if (role == 'hide' && !hideSession) await st.accounts?.dropUnlisted();
            if (role == 'account') await st.accounts?.clearAccountLogins();
          },
          // Offered whether or not one is set: removing nothing is fine.
          onRemove: () async {
            await b.setExtraPassword(n, role, null);
            if (role == 'account') await st.accounts?.clearAccountLogins();
            if (role == 'hide' && !hideSession) await st.accounts?.dropUnlisted();
          },
        ),
      ),
    );
    final pw = fresh;
    if (pw == null || !mounted) return refresh();
    final lists = await b.quietLists();
    if (!mounted) return;
    switch (role) {
      case 'delete':
        // The old choice goes with the old password.
        await b.setQuietLists(lists[0], const []);
        if (!mounted) return;
        await push(QuietPickPage(title: l.deleteList, chosen: const [], onSave: (v) => b.setQuietLists(lists[0], v)));
      case 'account':
        final a = st.accounts;
        if (a != null && a.several) {
          await push(AccountPickPage(title: l.accountEraseList, info: l.accountEraseListInfo, chosen: const {}, onSave: (u) => a.setEraseList(u, b, pw)));
        }
      case 'hide':
        if (hideSession) {
          // Set inside a hide session: what is hidden stays (also the
          // hidden accounts, written under the new password).
          st.sessionSecret = pw;
          await st.accounts?.setHidden(st.accounts!.hiddenUsers, b, pw);
          await refresh();
        } else {
          await pickHide(pw, keep: false);
        }
    }
  }

  /// People, chats and accounts to hide. keep = start from what is hidden
  /// now (inside a hide session); otherwise start empty.
  Future<void> pickHide(String pw, {required bool keep}) async {
    final st = AppScope.of(context);
    final b = st.backend;
    final l = L.of(context);
    final lists = await b.quietLists();
    final a = st.accounts;
    if (!mounted) return;
    await push(
      QuietPickPage(
        title: l.hideTargets,
        chosen: keep ? lists[0] : const [],
        accounts: a != null && a.several ? a.list : null,
        chosenAccounts: keep && a != null ? a.hiddenUsers : const {},
        accountsInfo: l.hideAccountsInfo,
        onSave: (v) => b.setQuietLists(v, lists[1]),
        onSaveAccounts: a == null ? null : (u) => a.setHidden(u, b, pw),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    final p = paletteOf(context);
    final b = AppScope.of(context).backend;
    final accounts = AppScope.of(context).accounts;
    final List<Widget> body;
    if (isSet == null) {
      body = const [];
    } else if (isSet == false) {
      body = [
        IosSection(
          footer: PanelScope.of(context) != null ? sectionFooter(context, l.appLockSteps) : null,
          children: [
            IosTile(
              key: const Key('lock-set-first'),
              leading: iconTile(Palette.tileIndigo, Ic.lock),
              title: Text(l.setPassword),
              trailing: const IosChevron(),
              onTap: () => push(
                PasswordPage(
                  title: l.setPassword,
                  onSave: (pw) async {
                    await b.setNormalPassword(pw);
                    normal = pw;
                  },
                ),
              ),
            ),
          ],
        ),
      ];
    } else if (normal == null) {
      body = [
        IosSection(
          footer: sectionFooter(context, error ?? l.enterToManage, error: error != null),
          children: [passwordField(context, gate, l.currentPassword, key: const Key('lock-gate'), autofocus: true, onSubmitted: (_) => enter())],
        ),
        Padding(
          padding: EdgeInsets.symmetric(horizontal: Tokens.space[3]),
          child: CupertinoButton.filled(key: const Key('lock-gate-ok'), onPressed: enter, child: Text(l.open)),
        ),
      ];
    } else {
      final n = normal!;
      // Every extra password looks the same here, set or not (Eric 12-04:
      // someone can make me open this page): no on/off, no counts, and a
      // tap always opens "set a new one". A new one starts with nothing
      // chosen, so a forced reset erases instead of showing anything.
      Widget extraRow(String role, Color c, IconData icon, String title, String info) => IosTile(
        key: Key('lock-$role'),
        leading: iconTile(c, icon),
        title: Text(title),
        trailing: const IosChevron(),
        onTap: () => setExtra(role, title, info),
      );
      body = [
        IosSection(
          children: [
            IosTile(
              leading: iconTile(Palette.tileIndigo, Ic.lock),
              title: Text(l.changePassword),
              trailing: const IosChevron(),
              onTap: () => push(
                PasswordPage(
                  title: l.changePassword,
                  onSave: (pw) async {
                    await b.setNormalPassword(pw, old: n);
                    normal = pw;
                  },
                ),
              ),
            ),
          ],
        ),
        IosSection(
          footer: sectionFooter(context, l.extrasNeutralInfo),
          children: [
            extraRow('hide', Palette.tileBlue, Ic.eyeSlash, l.hidePassword, l.hidePasswordInfo),
            extraRow('delete', Palette.tileRed, Ic.trash, l.deletePassword, l.deletePasswordInfo),
            // Always here (Eric 12-04): showing it only when set would tell.
            extraRow('account', Palette.tileIndigo, Ic.people, l.accountPassword, l.accountPasswordInfo),
          ],
        ),
        IosSection(
          footer: sectionFooter(context, l.wipeAfterInfo),
          children: [
            IosTile(
              leading: iconTile(Palette.tilePink, Ic.shieldWarning),
              title: Text(l.wipeAfter),
              trailing: IosSegmented<int>(
                key: const Key('wipe-after'),
                // Short choices so '틀리면 모두 지우기' shows in full (검수 2026-11-28).
                itemWidth: 64,
                groupValue: wipeN,
                children: {5: Text(l.wipeTimes(5)), 10: Text(l.wipeTimes(10))},
                onValueChanged: (v) async {
                  if (v == null) return;
                  setState(() => wipeN = v);
                  await b.setWipeAfter(n, v);
                },
              ),
            ),
          ],
        ),
      ];
    }
    return CupertinoPageScaffold(
      backgroundColor: p.background,
      navigationBar: GlassTopBar.nav(leading: const GlassBack(), middle: Text(l.appLock), backgroundColor: p.background, border: null),
      child: SafeArea(
        child: ListView(
          children: [
            // What the lock does (Eric 12-04: the page looked empty on the PC
            // card; phones keep the short page).
            if (PanelScope.of(context) != null)
              HeaderCard(
                color: Palette.tilePurple,
                icon: Ic.security,
                title: l.appLock,
                body: isSet == true ? l.appLockIntroOn : l.appLockIntro,
              ),
            ...body,
            if (isSet == true)
              group(context, footer: l.autoLockInfo, [
                PrefChoice(
                  'lock_after',
                  title: l.autoLock,
                  color: Palette.tilePurple,
                  icon: Ic.timer,
                  fallback: '60',
                  options: [('5', l.autoLockNow), ('60', l.autoLock1m), ('300', l.autoLock5m), ('3600', l.autoLock1h)],
                ),
              ]),
            // Only in a session opened with the hide password (it is kept in
            // memory for that session): what is hidden, and the way back.
            if (hideSession && normal != null && AppScope.of(context).sessionSecret != null)
              IosSection(
                header: sectionHeader(context, l.hideSessionHeader),
                footer: sectionFooter(context, l.hideAccountsInfo),
                children: [
                  IosTile(
                    key: const Key('lock-hide-targets'),
                    leading: iconTile(Palette.tileTeal, Ic.personRemove),
                    title: Text(l.hideTargetsRow),
                    trailing: const IosChevron(),
                    onTap: () => pickHide(AppScope.of(context).sessionSecret!, keep: true),
                  ),
                  if (hideOn || (accounts?.hiddenShown.isNotEmpty ?? false))
                    IosTile(
                      key: const Key('release-hidden'),
                      leading: iconTile(Palette.tileBlue, Ic.eye),
                      title: Text(l.releaseHidden),
                      onTap: () async {
                        final st = AppScope.of(context);
                        await b.releaseHidden();
                        // Hiding was on for every account on this phone.
                        for (final o in st.accounts?.side.values ?? const <Backend>[]) {
                          try {
                            await o.releaseHidden();
                          } catch (_) {}
                        }
                        await st.accounts?.setHidden({}, b, st.sessionSecret!);
                        await st.refresh();
                        await refresh();
                      },
                    ),
                ],
              ),
          ],
        ),
      ),
    );
  }
}

/// New password twice (rule: 8+ characters, letters and digits).
class PasswordPage extends StatefulWidget {
  const PasswordPage({super.key, required this.title, required this.onSave, this.info, this.onRemove});
  final String title;
  final String? info;
  final Future<void> Function(String) onSave;
  final Future<void> Function()? onRemove;
  @override
  State<PasswordPage> createState() => _PasswordPageState();
}

class _PasswordPageState extends State<PasswordPage> {
  final a = TextEditingController();
  final b = TextEditingController();
  String? error;

  Future<void> save() async {
    final l = L.of(context);
    if (!passwordRuleOk(a.text)) return setState(() => error = l.passwordRule);
    if (a.text != b.text) return setState(() => error = l.passwordMismatch);
    try {
      await widget.onSave(a.text);
      if (mounted) Navigator.pop(context);
    } on SameAsLoginPassword {
      setState(() => error = l.lockNotLoginPw);
    } catch (_) {
      setState(() => error = l.passwordUsed);
    }
  }

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    final p = paletteOf(context);
    return CupertinoPageScaffold(
      backgroundColor: p.background,
      navigationBar: GlassTopBar.nav(
        leading: const GlassBack(),
        middle: Text(widget.title),
        backgroundColor: p.background,
        border: null,
        trailing: CupertinoButton(key: const Key('password-save'), padding: EdgeInsets.zero, onPressed: save, child: Text(l.save)),
      ),
      child: SafeArea(
        child: ListView(
          children: [
            if (PanelScope.of(context) != null)
              HeaderCard(color: Palette.tileIndigo, icon: Ic.lock, title: widget.title, body: l.passwordTips),
            IosSection(
              footer: sectionFooter(context, error ?? widget.info ?? l.passwordRule, error: error != null),
              children: [
                passwordField(context, a, l.newPassword, key: const Key('password-new'), autofocus: true),
                passwordField(context, b, l.confirmPassword, key: const Key('password-again')),
              ],
            ),
            if (widget.onRemove != null)
              IosSection(
                children: [
                  IosTile(
                    title: Text(l.removePassword, style: const TextStyle(color: Palette.tileRed)),
                    onTap: () async {
                      await widget.onRemove!();
                      if (context.mounted) Navigator.pop(context);
                    },
                  ),
                ],
              ),
          ],
        ),
      ),
    );
  }
}

/// Same rule as the engine (lock.rs password_ok), checked early for a
/// friendly message.
bool passwordRuleOk(String s) => s.length >= 8 && RegExp(r'\p{L}', unicode: true).hasMatch(s) && RegExp(r'\d').hasMatch(s);

/// Tick people (1:1 partners) and group/channel chats.
class QuietPickPage extends StatefulWidget {
  const QuietPickPage({
    super.key,
    required this.title,
    required this.chosen,
    required this.onSave,
    this.accounts,
    this.chosenAccounts = const {},
    this.accountsInfo,
    this.onSaveAccounts,
  });
  final String title;
  final List<String> chosen;
  final Future<void> Function(List<String>) onSave;

  /// Whole accounts on this phone too (hide password, Eric 12-04).
  final List<AccountEntry>? accounts;
  final Set<String> chosenAccounts;
  final String? accountsInfo;
  final Future<void> Function(Set<String>)? onSaveAccounts;
  @override
  State<QuietPickPage> createState() => _QuietPickPageState();
}

class _QuietPickPageState extends State<QuietPickPage> {
  late final picked = {...widget.chosen};
  late final pickedAccounts = {...widget.chosenAccounts};
  List<Person> people = const [];

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    AppScope.of(context).backend.contacts().then((c) {
      if (mounted) setState(() => people = c);
    });
  }

  Widget row(BuildContext context, String id, String name, String sub) {
    final p = paletteOf(context);
    final on = picked.contains(id);
    return IosTile(
      leading: Avatar(name: name, size: 30),
      title: Text(name),
      subtitle: Text(sub, style: Tokens.caption.style),
      trailing: Icon(on ? Ic.picked : Ic.circle, color: on ? p.accent : p.secondaryLabel),
      onTap: () => setState(() => on ? picked.remove(id) : picked.add(id)),
    );
  }

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    final p = paletteOf(context);
    final groups = AppScope.of(context).chats.where((c) => !c.isDirect).toList();
    return CupertinoPageScaffold(
      backgroundColor: p.background,
      navigationBar: GlassTopBar.nav(
        leading: const GlassBack(),
        middle: Text(widget.title),
        backgroundColor: p.background,
        border: null,
        trailing: CupertinoButton(
          key: const Key('quiet-save'),
          padding: EdgeInsets.zero,
          onPressed: () async {
            await widget.onSave(picked.toList());
            await widget.onSaveAccounts?.call(pickedAccounts);
            if (context.mounted) Navigator.pop(context);
          },
          child: Text(l.save),
        ),
      ),
      child: SafeArea(
        child: ListView(
          children: [
            if (people.isNotEmpty)
              IosSection(
                header: sectionHeader(context, l.contactsSection),
                children: [for (final x in people) row(context, x.userId, x.name, displayId(x.userId))],
              ),
            if (groups.isNotEmpty)
              IosSection(
                header: sectionHeader(context, '${l.group} · ${l.channel}'),
                children: [for (final g in groups) row(context, g.roomId, g.name, l.group)],
              ),
            if (widget.accounts != null)
              IosSection(
                header: sectionHeader(context, l.accountsSection),
                footer: widget.accountsInfo == null ? null : sectionFooter(context, widget.accountsInfo!),
                children: [
                  for (final e in widget.accounts!)
                    IosTile(
                      key: Key('hide-account-${e.slot}'),
                      leading: Avatar(name: displayId(e.userId).replaceFirst('@', ''), userId: e.userId, size: 30, round: true),
                      title: Text(displayId(e.userId)),
                      trailing: Icon(
                        pickedAccounts.contains(e.userId) ? Ic.picked : Ic.circle,
                        color: pickedAccounts.contains(e.userId) ? paletteOf(context).accent : paletteOf(context).secondaryLabel,
                      ),
                      onTap: () => setState(() {
                        if (!pickedAccounts.remove(e.userId)) {
                          // One account always stays shown.
                          if (pickedAccounts.length + 1 >= widget.accounts!.length) return;
                          pickedAccounts.add(e.userId);
                        }
                      }),
                    ),
                ],
              ),
          ],
        ),
      ),
    );
  }
}
