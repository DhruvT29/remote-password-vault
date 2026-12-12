import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';

import 'clipboard.dart';
import 'entry_editor.dart';
import 'ui.dart';
import 'vault_api.dart' as rpv;

// Category list filters that aren't a category id.
const _everything = '*all', _favourites = '*favourites', _uncategorised = '*none';
const _card = Color(0xFF08101A);

/// The Passwords tab (F2): dashboard numbers, categories, search, favourites and recently used, cards with copy.
class PasswordsPage extends StatefulWidget {
  const PasswordsPage({super.key});

  @override
  State<PasswordsPage> createState() => PasswordsPageState();
}

class PasswordsPageState extends State<PasswordsPage> {
  List<rpv.EntryCard> _entries = [], _found = [];
  List<rpv.CategoryCard> _categories = [];
  List<String> _recent = [];
  String _filter = _everything, _query = '';
  String? _justCopied;
  int _searchRun = 0;
  bool _loaded = false;

  @override
  void initState() {
    super.initState();
    _load().then((_) => _restoreDraft());
  }

  /// FEATURES 25: an editor left open at the last auto-lock comes back with what was typed.
  Future<void> _restoreDraft() async {
    try {
      final draft = await rpv.takeDraft();
      if (draft == null || !mounted) return;
      final fields = jsonDecode(draft) as Map<String, dynamic>;
      toast(context, 'Restored your unsaved changes');
      await _edit(fields['id'] as String?, draft: fields);
    } catch (_) {
      // A draft that can't be read is dropped; it was removed as it was read.
    }
  }

  /// Opens the editor: a new entry without `id`. Home's ADD PASSWORD button calls this.
  Future<void> add() => _edit(null);

  Future<void> _edit(String? id, {Map<String, dynamic>? draft}) async {
    final message = await showEntryEditor(context, id: id, categories: _categories, draft: draft);
    if (message == null || !mounted) return;
    toast(context, message);
    _load();
  }

  Future<void> _open(rpv.EntryCard e) async {
    try {
      final host = await copyAndOpen(e.id, e.url);
      if (mounted) toast(context, 'Password copied · opened $host');
    } catch (err) {
      if (mounted) toast(context, errorText(err), color: danger, icon: Icons.error_outline);
    }
    _load();
  }

  Future<void> _load() async {
    try {
      final (entries, categories, recent) = await (rpv.entries(query: ''), rpv.categories(), rpv.recent()).wait;
      if (!mounted) return;
      setState(() {
        _entries = entries;
        _categories = categories;
        _recent = recent;
        _loaded = true;
      });
      if (_query.isNotEmpty) _search(_query);
    } catch (_) {
      // Locked meanwhile: Home is already taking us back to the login.
    }
  }

  // Search runs in Rust (TECH-PLAN 6), so it also finds words in notes that never reach this screen.
  Future<void> _search(String query) async {
    _query = query.trim();
    final run = ++_searchRun;
    final found = _query.isEmpty ? <rpv.EntryCard>[] : await rpv.entries(query: _query);
    if (mounted && run == _searchRun) setState(() => _found = found);
  }

  Future<void> _copyPassword(rpv.EntryCard e) async {
    try {
      await copyPassword(e.id);
    } catch (err) {
      if (mounted) toast(context, errorText(err), color: danger, icon: Icons.error_outline);
      return;
    }
    if (!mounted) return;
    toast(context, 'Password copied · clears in 3 minutes');
    setState(() => _justCopied = e.id);
    // Let the COPIED flash show before the card moves up to Recently used.
    await Future.delayed(const Duration(seconds: 2));
    if (mounted && _justCopied == e.id) setState(() => _justCopied = null);
    _load();
  }

  Future<void> _copyUsername(rpv.EntryCard e) async {
    await copyText(e.username);
    if (mounted) toast(context, 'Username copied');
  }

  Future<void> _toggleFavourite(rpv.EntryCard e) async {
    try {
      await rpv.setFavourite(id: e.id, favourite: !e.favourite);
    } catch (err) {
      if (mounted) toast(context, errorText(err), color: danger, icon: Icons.error_outline);
    }
    _load();
  }

  Set<String> get _categoryIds => {for (final c in _categories) c.id};

  bool _inFilter(rpv.EntryCard e) => switch (_filter) {
        _everything => true,
        _favourites => e.favourite,
        _uncategorised => !_categoryIds.contains(e.category),
        final id => e.category == id,
      };

  /// What the list shows: favourites and recently used at the top of everything (FEATURES 21);
  /// filtered or searched, one list with favourites first.
  List<(String?, List<rpv.EntryCard>)> get _sections {
    final shown = (_query.isEmpty ? _entries : _found).where(_inFilter).toList();
    if (_filter != _everything || _query.isNotEmpty) {
      return [(null, [...shown.where((e) => e.favourite), ...shown.where((e) => !e.favourite)])];
    }
    final byId = {for (final e in shown) e.id: e};
    final favourites = shown.where((e) => e.favourite).toList();
    final recent = [
      for (final id in _recent)
        if (byId[id] case final e? when !e.favourite) e,
    ];
    final top = {for (final e in [...favourites, ...recent]) e.id};
    return [
      ('FAVOURITES', favourites),
      ('RECENTLY USED', recent),
      (top.isEmpty ? null : 'OTHER PASSWORDS', shown.where((e) => !top.contains(e.id)).toList()),
    ];
  }

  String get _title => switch (_filter) {
        _everything => 'All passwords',
        _favourites => 'Favourites',
        _uncategorised => 'Uncategorised',
        final id => _categories.firstWhere((c) => c.id == id).name,
      };

  rpv.CategoryCard? _categoryOf(rpv.EntryCard e) => _categories.where((c) => c.id == e.category).firstOrNull;

  @override
  Widget build(BuildContext context) {
    if (!_loaded) return const SizedBox();
    return LayoutBuilder(builder: (context, box) {
      final wide = box.maxWidth >= 900;
      return SingleChildScrollView(
        padding: EdgeInsets.all(wide ? 24 : 16),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            _stats(wide),
            SizedBox(height: wide ? 32 : 20),
            if (wide)
              Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  SizedBox(width: 220, child: _categoryList()),
                  const SizedBox(width: 32),
                  Expanded(child: _list(wide)),
                ],
              )
            else ...[
              _categoryChips(),
              const SizedBox(height: 20),
              _list(wide),
            ],
          ],
        ),
      );
    });
  }

  // ---- dashboard numbers (FEATURES 6) ----

  Widget _stats(bool wide) {
    final total = _entries.length;
    final strong = total == 0 ? 0 : (100 * _entries.where((e) => !e.weak).length / total).round();
    final tiles = [
      _StatTile(wide ? 'TOTAL PASSWORDS' : 'TOTAL', '$total', Icons.assignment_outlined),
      _StatTile(wide ? 'CATEGORIES' : 'GROUPS', '${_categories.length}', Icons.folder_outlined),
      _StatTile(wide ? 'STRONG PASSWORDS' : 'STRONG', '$strong', Icons.shield_outlined, percent: true),
    ];
    return Row(
      children: [
        for (final (i, t) in tiles.indexed) ...[
          if (i > 0) SizedBox(width: wide ? 16 : 8),
          Expanded(child: _StatCard(t, wide: wide)),
        ],
      ],
    );
  }

  // ---- categories ----

  List<(String, String, Color, int, IconData)> get _filters {
    final none = _entries.where((e) => !_categoryIds.contains(e.category)).length;
    return [
      (_everything, 'ALL ENTRIES', accent, _entries.length, Icons.assignment_outlined),
      (_favourites, 'FAVOURITES', accent, _entries.where((e) => e.favourite).length, Icons.star_outline),
      for (final c in _categories) (c.id, c.name.toUpperCase(), colourOf(c.colour), c.count, Icons.folder_outlined),
      if (none > 0) (_uncategorised, 'UNCATEGORISED', muted, none, Icons.folder_off_outlined),
    ];
  }

  Widget _categoryList() => Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(padding: const EdgeInsets.only(bottom: 12), child: Text('CATEGORIES', style: label)),
          for (final (id, name, colour, count, icon) in _filters)
            Padding(
              padding: const EdgeInsets.only(bottom: 4),
              child: _FilterRow(
                name: name,
                count: count,
                colour: colour,
                icon: icon,
                selected: _filter == id,
                onTap: () => setState(() => _filter = id),
              ),
            ),
        ],
      );

  Widget _categoryChips() => SizedBox(
        height: 36,
        child: ListView(
          scrollDirection: Axis.horizontal,
          children: [
            for (final (id, name, colour, count, icon) in _filters)
              Padding(
                padding: const EdgeInsets.only(right: 8),
                child: _FilterRow(
                  name: name,
                  count: count,
                  colour: colour,
                  icon: icon,
                  selected: _filter == id,
                  onTap: () => setState(() => _filter = id),
                  compact: true,
                ),
              ),
          ],
        ),
      );

  // ---- the list ----

  Widget _list(bool wide) {
    final sections = _sections.where((s) => s.$2.isNotEmpty).toList();
    final search = SizedBox(
      width: wide ? 300 : double.infinity,
      height: 40,
      child: TextField(
        onChanged: _search,
        autofillHints: null,
        style: const TextStyle(fontSize: 13),
        decoration: InputDecoration(
          hintText: 'Search vault…',
          hintStyle: const TextStyle(color: faint, fontSize: 13),
          prefixIcon: const Icon(Icons.search, size: 18, color: faint),
          contentPadding: EdgeInsets.zero,
          enabledBorder: OutlineInputBorder(borderRadius: BorderRadius.circular(8), borderSide: const BorderSide(color: line)),
          focusedBorder: OutlineInputBorder(
            borderRadius: BorderRadius.circular(8),
            borderSide: BorderSide(color: accent.withValues(alpha: 0.5)),
          ),
        ),
      ),
    );
    final heading = Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text('ENCRYPTED RECORDS', style: label.copyWith(color: accent.withValues(alpha: 0.7))),
        const SizedBox(height: 6),
        Text(_title, style: mono.copyWith(fontSize: 22, fontWeight: FontWeight.bold)),
      ],
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (wide)
          Row(crossAxisAlignment: CrossAxisAlignment.end, children: [Expanded(child: heading), search])
        else ...[
          heading,
          const SizedBox(height: 12),
          search,
        ],
        const SizedBox(height: 20),
        if (sections.isEmpty)
          Padding(
            padding: const EdgeInsets.symmetric(vertical: 60),
            child: Center(
              child: Text(
                _entries.isEmpty ? 'NO PASSWORDS YET' : 'NOTHING MATCHES',
                style: label.copyWith(fontSize: 11),
              ),
            ),
          ),
        for (final (title, cards) in sections) ...[
          if (title != null) Padding(padding: const EdgeInsets.only(bottom: 12), child: Text(title, style: label)),
          LayoutBuilder(builder: (context, box) {
            final columns = box.maxWidth >= 700 ? 2 : 1;
            final width = (box.maxWidth - 16 * (columns - 1)) / columns;
            return Wrap(
              spacing: 16,
              runSpacing: 16,
              children: [
                for (final e in cards)
                  SizedBox(
                    width: width,
                    child: _EntryCardView(
                      entry: e,
                      category: _categoryOf(e),
                      copied: _justCopied == e.id,
                      onCopyPassword: () => _copyPassword(e),
                      onCopyUsername: () => _copyUsername(e),
                      onFavourite: () => _toggleFavourite(e),
                      onEdit: () => _edit(e.id),
                      onOpen: () => _open(e),
                    ),
                  ),
              ],
            );
          }),
          const SizedBox(height: 28),
        ],
      ],
    );
  }
}

class _StatTile {
  const _StatTile(this.label, this.value, this.icon, {this.percent = false});
  final String label, value;
  final IconData icon;
  final bool percent;
}

class _StatCard extends StatelessWidget {
  const _StatCard(this.tile, {required this.wide});
  final _StatTile tile;
  final bool wide;

  @override
  Widget build(BuildContext context) => Container(
        padding: EdgeInsets.all(wide ? 20 : 12),
        decoration: BoxDecoration(color: _card, borderRadius: BorderRadius.circular(12), border: Border.all(color: line)),
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(tile.label, style: label),
                  SizedBox(height: wide ? 14 : 8),
                  Text.rich(
                    TextSpan(children: [
                      TextSpan(text: tile.value),
                      if (tile.percent) TextSpan(text: '%', style: TextStyle(fontSize: wide ? 13 : 11)),
                    ]),
                    style: mono.copyWith(
                      fontSize: wide ? 28 : 20,
                      fontWeight: FontWeight.bold,
                      color: tile.percent ? accent : Colors.white,
                    ),
                  ),
                ],
              ),
            ),
            if (wide) Icon(tile.icon, size: 20, color: accent),
          ],
        ),
      );
}

class _FilterRow extends StatelessWidget {
  const _FilterRow({
    required this.name,
    required this.count,
    required this.colour,
    required this.icon,
    required this.selected,
    required this.onTap,
    this.compact = false,
  });
  final String name;
  final int count;
  final Color colour;
  final IconData icon;
  final bool selected, compact;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) => Material(
        color: selected ? accent.withValues(alpha: 0.08) : Colors.transparent,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(4),
          side: BorderSide(color: selected ? accent.withValues(alpha: 0.6) : (compact ? line : Colors.transparent)),
        ),
        child: InkWell(
          onTap: onTap,
          borderRadius: BorderRadius.circular(4),
          child: Padding(
            padding: EdgeInsets.symmetric(horizontal: 12, vertical: compact ? 0 : 11),
            child: Row(
              mainAxisSize: compact ? MainAxisSize.min : MainAxisSize.max,
              children: [
                Icon(icon, size: 15, color: selected ? accent : colour),
                const SizedBox(width: 10),
                if (compact)
                  Text(name, style: _rowText(selected))
                else
                  Expanded(child: Text(name, style: _rowText(selected), overflow: TextOverflow.ellipsis)),
                const SizedBox(width: 10),
                Text('$count', style: _rowText(selected).copyWith(color: selected ? accent : faint)),
              ],
            ),
          ),
        ),
      );

  TextStyle _rowText(bool selected) =>
      mono.copyWith(fontSize: 10, letterSpacing: 1.6, color: selected ? accent : muted, fontWeight: FontWeight.w500);
}

/// One password card, as in Neon Vault.
class _EntryCardView extends StatelessWidget {
  const _EntryCardView({
    required this.entry,
    required this.category,
    required this.copied,
    required this.onCopyPassword,
    required this.onCopyUsername,
    required this.onFavourite,
    required this.onEdit,
    required this.onOpen,
  });
  final rpv.EntryCard entry;
  final rpv.CategoryCard? category;
  final bool copied;
  final VoidCallback onCopyPassword, onCopyUsername, onFavourite, onEdit, onOpen;

  @override
  Widget build(BuildContext context) {
    final colour = category == null ? muted : colourOf(category!.colour);
    final initial = entry.name.trim().isEmpty ? '?' : entry.name.trim().characters.first.toUpperCase();
    return Container(
      padding: const EdgeInsets.all(20),
      decoration: BoxDecoration(color: _card, borderRadius: BorderRadius.circular(12), border: Border.all(color: line)),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Container(
                width: 40,
                height: 40,
                alignment: Alignment.center,
                decoration: BoxDecoration(
                  color: colour.withValues(alpha: 0.1),
                  borderRadius: BorderRadius.circular(4),
                  border: Border.all(color: colour.withValues(alpha: 0.5)),
                ),
                child: Text(initial, style: mono.copyWith(color: colour, fontWeight: FontWeight.bold, fontSize: 13)),
              ),
              const SizedBox(width: 12),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(entry.name,
                        style: mono.copyWith(fontSize: 15, fontWeight: FontWeight.bold), overflow: TextOverflow.ellipsis),
                    const SizedBox(height: 6),
                    Pill(category?.name ?? 'Uncategorised', colour),
                  ],
                ),
              ),
              IconButton(
                onPressed: onFavourite,
                tooltip: entry.favourite ? 'Remove from favourites' : 'Add to favourites',
                icon: Icon(entry.favourite ? Icons.star : Icons.star_outline, size: 20),
                color: entry.favourite ? accent : faint,
              ),
              const SizedBox(width: 4),
              _CardButton(Icons.edit_outlined, 'EDIT', onEdit),
            ],
          ),
          const SizedBox(height: 18),
          Text('USERNAME / EMAIL', style: label),
          const SizedBox(height: 6),
          Row(
            children: [
              Expanded(
                child: Text(
                  entry.username.isEmpty ? '—' : entry.username,
                  style: mono.copyWith(fontSize: 12, color: const Color(0xFFCBD5E1)),
                  overflow: TextOverflow.ellipsis,
                ),
              ),
              if (entry.username.isNotEmpty)
                IconButton(
                  onPressed: onCopyUsername,
                  tooltip: 'Copy username',
                  icon: const Icon(Icons.copy_outlined, size: 15),
                  color: faint,
                  visualDensity: VisualDensity.compact,
                ),
            ],
          ),
          const Divider(color: line, height: 24),
          Row(
            children: [
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Row(children: [
                      Text('PASSWORD', style: label),
                      // FEATURES 20: weak passwords are flagged.
                      if (entry.weak) ...[const SizedBox(width: 8), const Pill('Weak', danger)],
                    ]),
                    const SizedBox(height: 6),
                    Text('•' * 12, style: mono.copyWith(fontSize: 13, letterSpacing: 1, color: const Color(0xFFCBD5E1))),
                  ],
                ),
              ),
              // FEATURES 22: only when a website is saved.
              if (entry.url.isNotEmpty) ...[_CardButton(Icons.open_in_new, 'OPEN', onOpen), const SizedBox(width: 8)],
              _CopyButton(copied: copied, onPressed: onCopyPassword),
            ],
          ),
        ],
      ),
    );
  }
}

/// Outlined COPY; bright green COPIED for a moment after (Neon Vault's pressed state).
class _CopyButton extends StatelessWidget {
  const _CopyButton({required this.copied, required this.onPressed});
  final bool copied;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) => TextButton.icon(
        onPressed: onPressed,
        icon: Icon(copied ? Icons.check : Icons.copy_outlined, size: 15),
        label: Text(copied ? 'COPIED' : 'COPY', style: const TextStyle(fontSize: 12, letterSpacing: 1.4)),
        style: TextButton.styleFrom(
          foregroundColor: copied ? background : accent,
          backgroundColor: copied ? accent : accent.withValues(alpha: 0.06),
          padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 12),
          shape: RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(6),
            side: BorderSide(color: accent.withValues(alpha: copied ? 1 : 0.3)),
          ),
        ),
      );
}

/// Neon Vault's small outlined card buttons (EDIT, OPEN).
class _CardButton extends StatelessWidget {
  const _CardButton(this.icon, this.text, this.onPressed);
  final IconData icon;
  final String text;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) => OutlinedButton.icon(
        onPressed: onPressed,
        icon: Icon(icon, size: 14),
        label: Text(text, style: const TextStyle(fontSize: 12, letterSpacing: 1.2)),
        style: OutlinedButton.styleFrom(
          foregroundColor: muted,
          side: const BorderSide(color: line),
          padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 12),
          shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(6)),
        ),
      );
}
