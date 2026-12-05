// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// New chat: new group, new channel, a contact, or anyone by ID.
import 'package:flutter/cupertino.dart';

import '../core/app_state.dart';
import '../core/backend.dart';
import '../design/tokens.dart';
import '../l10n/app_localizations.dart';
import 'trust_ui.dart';
import 'chat_page.dart';
import 'common.dart';
import 'invite_links.dart';
import 'ios.dart';
import 'glass.dart';
import 'ios_route.dart';
import 'room_rules_pages.dart';
import 'wide.dart';
import '../design/icons.dart';

/// Closes the new-chat screens and opens the chat in their place.
void openCreated(BuildContext context, String roomId, String title) {
  if (Wide.on) {
    Navigator.of(context, rootNavigator: true).popUntil((r) => r.isFirst);
    Wide.show(
      IosPageRoute(
        builder: (_) => ChatPage(roomId: roomId, title: title),
      ),
      roomId: roomId,
    );
    return;
  }
  Navigator.of(context, rootNavigator: true).pushAndRemoveUntil(
    IosPageRoute(
      builder: (_) => ChatPage(roomId: roomId, title: title),
    ),
    (r) => r.isFirst,
  );
}

class NewChatPage extends StatefulWidget {
  const NewChatPage({super.key});
  @override
  State<NewChatPage> createState() => _NewChatPageState();
}

class _NewChatPageState extends State<NewChatPage> {
  final id = TextEditingController();

  /// 아이디 키 the other person gave me (only for their first chat).
  final key = TextEditingController();
  List<Person> contacts = const [];
  bool busy = false;

  /// Why the last try didn't start a chat (shown under the ID).
  String? failed;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    AppScope.of(context).backend.contacts().then((c) {
      if (mounted) setState(() => contacts = c);
    });
  }

  Future<void> direct(String userId, String title) async {
    if (userId.isEmpty || busy) return;
    setState(() {
      busy = true;
      failed = null;
    });
    final s = AppScope.of(context);
    try {
      final k = key.text.trim();
      final room = await s.makeChat(() => s.backend.createDirectChat(userId, idKey: k));
      await s.refresh();
      if (mounted) openCreated(context, room, title);
    } catch (e) {
      if (mounted) setState(() => busy = false);
      if (mounted && !await explainDmBlocked(context, e) && mounted) {
        // 실전 시험 2026-12-02: a typo'd ID said "try again later".
        final none = e.toString().contains('user not found');
        setState(() => failed = none ? L.of(context).dmNoSuchUser : L.of(context).somethingWrong);
      }
    }
  }

  Future<void> group({required bool channel}) async {
    await Navigator.of(context).push(
      IosPageRoute(
        builder: (_) => channel ? const NameChatPage(channel: true, members: []) : MembersPage(contacts: contacts),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    final p = paletteOf(context);
    return CupertinoPageScaffold(
      backgroundColor: p.background,
      navigationBar: GlassTopBar.nav(
        middle: Text(l.newChat),
        backgroundColor: p.background,
        border: null,
        leading: CupertinoButton(padding: EdgeInsets.zero, onPressed: () => Navigator.pop(context), child: Text(l.cancel)),
        trailing: CupertinoButton(padding: EdgeInsets.zero, onPressed: () => direct(id.text.trim(), id.text.trim()), child: Text(l.start)),
      ),
      child: SafeArea(
        child: ListView(
          children: [
            IosSection(
              children: [
                IosTile(
                  key: const Key('new-group'),
                  leading: iconTile(Palette.tileBlue, Ic.people),
                  title: Text(l.newGroup),
                  trailing: const IosChevron(),
                  onTap: () => group(channel: false),
                ),
                IosTile(
                  key: const Key('new-channel'),
                  leading: iconTile(Palette.tileOrange, Ic.speaker),
                  title: Text(l.newChannel),
                  trailing: const IosChevron(),
                  onTap: () => group(channel: true),
                ),
                IosTile(
                  key: const Key('new-by-link'),
                  leading: iconTile(Palette.tileIndigo, Ic.link),
                  title: Text(l.joinByLink),
                  trailing: const IosChevron(),
                  onTap: () => Navigator.of(context).push(IosPageRoute(builder: (_) => const JoinByLinkPage())),
                ),
              ],
            ),
            IosSection(
              header: sectionHeader(context, l.orById),
              children: [
                Padding(
                  padding: EdgeInsets.symmetric(horizontal: Tokens.space[1]),
                  child: CupertinoTextField(
                    key: const Key('new-chat-id'),
                    controller: id,
                    placeholder: l.newChatHint,
                    autocorrect: false,
                    decoration: null,
                    padding: EdgeInsets.symmetric(horizontal: Tokens.space[1], vertical: Tokens.space[2]),
                    onSubmitted: (v) => direct(v.trim(), v.trim()),
                  ),
                ),
                Padding(
                  padding: EdgeInsets.symmetric(horizontal: Tokens.space[1]),
                  child: CupertinoTextField(
                    key: const Key('new-chat-key'),
                    controller: key,
                    placeholder: l.idKeyEnterHint,
                    autocorrect: false,
                    decoration: null,
                    padding: EdgeInsets.symmetric(horizontal: Tokens.space[1], vertical: Tokens.space[2]),
                    onSubmitted: (_) => direct(id.text.trim(), id.text.trim()),
                  ),
                ),
              ],
              footer: sectionFooter(context, failed ?? l.idKeyEnterInfo),
            ),
            if (contacts.isNotEmpty)
              IosSection(
                header: sectionHeader(context, l.contactsSection),
                children: [
                  for (final c in contacts)
                    IosTile(
                      leading: Avatar(name: c.name, size: 30),
                      title: Text(c.name),
                      subtitle: Text(displayId(c.userId), style: Tokens.caption.style),
                      onTap: () => direct(c.userId, c.name),
                    ),
                ],
              ),
          ],
        ),
      ),
    );
  }
}

/// Step 1 of a new group: tick the people to add (none is fine). A search
/// field on top finds a contact by name or ID (or anyone by exact ID), and
/// the people picked so far sit above it as capsules (Telegram iOS); a tap
/// on a capsule takes that person out again (실전 시험 2026-12-02).
class MembersPage extends StatefulWidget {
  const MembersPage({super.key, required this.contacts, this.picked = const {}});
  final List<Person> contacts;

  /// Ticked when the page opens ("이 멤버로 새 그룹" starts with everyone).
  final Set<String> picked;
  @override
  State<MembersPage> createState() => _MembersPageState();
}

class _MembersPageState extends State<MembersPage> {
  late final picked = {...widget.picked};

  /// Who each picked ID is, in the order they were picked (for the capsules).
  late final who = <String, Person>{
    for (final id in widget.picked)
      id: widget.contacts.firstWhere(
        (c) => c.userId == id,
        orElse: () => Person(userId: id, name: displayId(id)),
      ),
  };
  final query = TextEditingController();
  List<Person> others = const [];
  int asked = 0;

  void toggle(Person c) => setState(() {
    if (picked.remove(c.userId)) {
      who.remove(c.userId);
    } else {
      picked.add(c.userId);
      who[c.userId] = c;
    }
  });

  bool matches(Person c, String q) => c.name.toLowerCase().contains(q) || displayId(c.userId).toLowerCase().contains(q);

  /// Not a contact yet: the server finds people by their exact ID.
  Future<void> search(String v) async {
    setState(() {});
    final q = v.trim().replaceFirst(RegExp('^@'), '');
    final n = ++asked;
    if (q.length < 2) return setState(() => others = const []);
    try {
      final r = await AppScope.of(context).backend.searchPeople(q);
      if (!mounted || n != asked) return;
      setState(
        () => others = [
          for (final p in r)
            if (!widget.contacts.any((c) => c.userId == p.userId)) p,
        ],
      );
    } catch (_) {
      if (mounted && n == asked) setState(() => others = const []);
    }
  }

  Widget row(Palette p, Person c) => IosTile(
    key: Key('pick-${c.userId}'),
    leading: Avatar(name: c.name, size: 30, userId: c.userId),
    title: Text(c.name),
    subtitle: Text(displayId(c.userId), style: Tokens.caption.style),
    trailing: Icon(
      picked.contains(c.userId) ? Ic.picked : Ic.circle,
      color: picked.contains(c.userId) ? p.accent : p.secondaryLabel,
    ),
    onTap: () => toggle(c),
  );

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    final p = paletteOf(context);
    final q = query.text.trim().replaceFirst(RegExp('^@'), '').toLowerCase();
    final shown = [
      for (final c in widget.contacts)
        if (q.isEmpty || matches(c, q)) c,
    ];
    return CupertinoPageScaffold(
      backgroundColor: p.background,
      navigationBar: GlassTopBar.nav(
        leading: const GlassBack(),
        middle: Text(picked.isEmpty ? l.addMembers : '${l.addMembers} ${picked.length}'),
        backgroundColor: p.background,
        border: null,
        trailing: CupertinoButton(
          key: const Key('members-next'),
          padding: EdgeInsets.zero,
          onPressed: picked.isEmpty && widget.picked.isNotEmpty
              ? null
              : () => Navigator.of(context).push(IosPageRoute(builder: (_) => NameChatPage(channel: false, members: picked.toList()))),
          child: Text(l.next),
        ),
      ),
      child: SafeArea(
        child: ListView(
          keyboardDismissBehavior: ScrollViewKeyboardDismissBehavior.onDrag,
          children: [
            if (who.isNotEmpty)
              Padding(
                key: const Key('members-picked'),
                padding: EdgeInsets.fromLTRB(IosSection.sideMargin, Tokens.space[2], IosSection.sideMargin, 0),
                child: Wrap(
                  spacing: Tokens.space[1],
                  runSpacing: Tokens.space[1],
                  children: [
                    for (final c in who.values)
                      GestureDetector(
                        key: Key('picked-${c.userId}'),
                        behavior: HitTestBehavior.opaque,
                        onTap: () => toggle(c),
                        child: Container(
                          height: 32,
                          padding: EdgeInsets.only(left: 2, right: Tokens.space[2]),
                          decoration: BoxDecoration(color: p.accent.withValues(alpha: 0.14), borderRadius: BorderRadius.circular(Tokens.capsule)),
                          child: Row(
                            mainAxisSize: MainAxisSize.min,
                            children: [
                              Avatar(name: c.name, size: 28, userId: c.userId),
                              SizedBox(width: Tokens.space[1] - 2),
                              Text(c.name, style: Tokens.preview.style.copyWith(color: p.accent)),
                              SizedBox(width: Tokens.space[0]),
                              Icon(Ic.close, size: 13, color: p.accent),
                            ],
                          ),
                        ),
                      ),
                  ],
                ),
              ),
            Padding(
              padding: EdgeInsets.fromLTRB(IosSection.sideMargin, Tokens.space[2], IosSection.sideMargin, 0),
              child: CupertinoSearchTextField(prefixIcon: const Icon(Ic.search), suffixIcon: const Icon(Ic.clear), 
                key: const Key('members-search'),
                controller: query,
                borderRadius: const BorderRadius.all(Radius.circular(18)),
                placeholder: l.searchNameOrId,
                autocorrect: false,
                onChanged: search,
              ),
            ),
            if (widget.contacts.isEmpty && q.isEmpty)
              Padding(
                padding: EdgeInsets.all(Tokens.space[5]),
                child: Text(
                  l.contactsEmpty,
                  textAlign: TextAlign.center,
                  style: Tokens.preview.style.copyWith(color: p.secondaryLabel),
                ),
              ),
            if (shown.isNotEmpty) IosSection(header: sectionHeader(context, l.contactsSection), children: [for (final c in shown) row(p, c)]),
            if (q.isNotEmpty && others.isNotEmpty) IosSection(header: sectionHeader(context, l.searchResults), children: [for (final c in others) row(p, c)]),
            if (q.isNotEmpty && shown.isEmpty && others.isEmpty)
              Padding(
                padding: EdgeInsets.all(Tokens.space[5]),
                child: Text(
                  l.noOneFound,
                  textAlign: TextAlign.center,
                  style: Tokens.preview.style.copyWith(color: p.secondaryLabel),
                ),
              ),
          ],
        ),
      ),
    );
  }
}

/// Last step: the name, then create.
class NameChatPage extends StatefulWidget {
  const NameChatPage({super.key, required this.channel, required this.members});
  final bool channel;
  final List<String> members;
  @override
  State<NameChatPage> createState() => _NameChatPageState();
}

class _NameChatPageState extends State<NameChatPage> {
  final name = TextEditingController();
  bool busy = false;
  String? error;

  Future<void> create() async {
    final n = name.text.trim();
    if (n.isEmpty || busy) return;
    setState(() {
      busy = true;
      error = null;
    });
    final s = AppScope.of(context);
    // Channel titles can't take a name held for its real owner (the server
    // checks again; private groups among friends are free).
    if (widget.channel) {
      var why = '';
      try {
        why = await s.backend.nameCheck(n, room: true);
      } catch (_) {}
      if (!mounted) return;
      if (why.isNotEmpty) {
        return setState(() {
          busy = false;
          error = nameRefusal(L.of(context), why);
        });
      }
    }
    try {
      final room = await s.makeChat(() => s.backend.createGroup(n, widget.members, channel: widget.channel), kind: widget.channel ? 'channel' : 'group');
      await s.refresh();
      if (mounted) openCreated(context, room, n);
    } catch (e) {
      if (mounted) setState(() => busy = false);
      if (mounted) await explainInviteLimit(context, e);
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
        middle: Text(widget.channel ? l.newChannel : l.newGroup),
        backgroundColor: p.background,
        border: null,
        trailing: busy
            ? const CupertinoActivityIndicator()
            : CupertinoButton(key: const Key('create-chat'), padding: EdgeInsets.zero, onPressed: create, child: Text(l.create)),
      ),
      child: SafeArea(
        child: ListView(
          children: [
            IosSection(
              footer: error != null
                  ? Text(
                      error!,
                      key: const Key('chat-name-error'),
                      style: Tokens.caption.style.copyWith(color: Palette.tileRed),
                    )
                  : sectionFooter(context, widget.channel ? l.channelInfo : l.groupInfo),
              children: [
                Padding(
                  padding: EdgeInsets.symmetric(horizontal: Tokens.space[1]),
                  child: CupertinoTextField(
                    key: const Key('chat-name'),
                    controller: name,
                    autofocus: true,
                    placeholder: widget.channel ? l.channelName : l.groupName,
                    decoration: null,
                    padding: EdgeInsets.symmetric(horizontal: Tokens.space[1], vertical: Tokens.space[2]),
                    onSubmitted: (_) => create(),
                  ),
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}
