// Web preview only. The vault core (Rust, SQLite) can't run in a browser, so web builds use this
// stand-in with the same calls as src/rust/api/vault.dart and passwords.dart (other modules: preview_*.dart). It keeps one pretend vault in memory
// until the tab reloads, and nothing is encrypted or saved: never use the web build for real data.
import 'dart:math';

import 'package:flutter_rust_bridge/flutter_rust_bridge.dart' show AnyhowException;
import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart' show PlatformInt64Util;

import 'src/rust/api/passwords.dart' show CategoryCard, EntryCard, EntryDetails, EntryInput, Version;

export 'src/rust/api/passwords.dart' show CategoryCard, EntryCard, EntryDetails, EntryInput, Version;

String? _password, _device, _draft;
DateTime? _deadline;
final _recent = <String>[];

// Add ?lock=75 to the address to shorten auto-lock and preview the warning.
final _autoLock = Duration(seconds: int.tryParse(Uri.base.queryParameters['lock'] ?? '') ?? 15 * 60);

int _now() => DateTime.now().millisecondsSinceEpoch ~/ 1000;

class _Entry {
  _Entry(this.name, this.username, this.url, this.category, this.favourite, this.password, [this.notes = ''])
      : created = _now() - 86400 * 40,
        modified = _now() - 86400 * 3;
  String name, username, url, notes, password;
  String? category;
  bool favourite;
  int created, modified;
  bool trashed = false;
  int trashedAt = 0;
  final history = <(Version, String)>[];
}

class _Category {
  _Category(this.id, this.name, this.colour);
  final String id;
  String name, colour;
}

// Pretend data, so each page has something to show.
final _categories = [
  _Category('c1', 'Developer', '#3d8bff'),
  _Category('c2', 'Finance', '#00ff66'),
  _Category('c3', 'Automation', '#ffe500'),
  _Category('c4', 'Personal', '#00e5ff'),
  _Category('c5', 'Social', '#ff2bd6'),
  _Category('c6', 'Work', '#a855f7'),
];
final _entries = <String, _Entry>{
  'e1': _Entry('GitHub', 'dev@example.com', 'https://github.com', 'c1', true, 'x7#Lq9!vR2@mZ4w', 'Primary code repository')
    ..history.add((
      Version(name: 'GitHub', username: 'dev@example.com', url: 'https://github.com', notes: '', category: 'c1',
          modified: PlatformInt64Util.from(_now() - 86400 * 30)),
      'old-Github-pass-2025',
    )),
  'e2': _Entry('Preview Console', 'preview@example.com', '', 'c3', false, 'Tr0ub4dor&3-horse'),
  'e3': _Entry('Stripe Dashboard', 'finance@example.com', 'https://dashboard.stripe.com', 'c2', false, 'n8^Vd!2qPz@4LmKe'),
  'e4': _Entry('Notion HQ', 'ops@example.com', 'notion.so', 'c6', false, 'Kp4!zR8#wQ2@vN6s'),
  'e5': _Entry('Netflix', 'movies@example.com', 'https://netflix.com', 'c4', false, 'password1'),
  'e6': _Entry('City Bank', 'me@example.com', '', 'c2', true, 'Qz9!mW2#rT6@yB4u', 'Card PIN is not stored here'),
  'e7': _Entry('Old forum', 'oldname', '', null, false, 'letmein'),
  'e8': _Entry('Spotify', 'music@example.com', 'https://spotify.com', 'c4', false, 'Sp0t!fy-2024-pw')
    ..trashed = true
    ..trashedAt = _now() - 86400 * 2,
  'e9': _Entry('Old router', 'admin', 'http://192.168.0.1', null, false, 'admin1234')
    ..trashed = true
    ..trashedAt = _now() - 86400 * 9,
};
var _nextId = 10;

// Rough stand-in for zxcvbn: length and variety.
int passwordStrength({required String password}) {
  final kinds = [RegExp('[a-z]'), RegExp('[A-Z]'), RegExp('[0-9]'), RegExp('[^a-zA-Z0-9]')]
      .where((r) => r.hasMatch(password))
      .length;
  if (password.length < 8 || ['password', 'letmein'].any(password.toLowerCase().startsWith)) return 0;
  return min(4, (password.length >= 12 ? 2 : 1) + (kinds >= 3 ? 2 : kinds - 1));
}

bool vaultExists({required String dir}) => _password != null;

int minPasswordChars() => 12;

Future<void> createVault({required String dir, required String deviceName, required String password}) async {
  if (password.runes.length < minPasswordChars()) {
    throw AnyhowException('the master password needs at least ${minPasswordChars()} characters');
  }
  _password = password;
  _device = deviceName.trim();
  _deadline = DateTime.now().add(_autoLock);
}

Future<void> unlock({required String dir, required String password}) async {
  if (password != _password) throw AnyhowException('wrong password');
  _deadline = DateTime.now().add(_autoLock);
}

void lock() => _deadline = null;

void setScreenCaptureAllowed({required bool allowed}) {}

int secondsLeft() {
  final ms = _deadline?.difference(DateTime.now()).inMilliseconds ?? 0;
  if (ms <= 0) _deadline = null;
  return ms <= 0 ? 0 : (ms / 1000).ceil();
}

String deviceName() => previewOpen(() => _device!);

// For preview_devices.dart: a rename there shows in Home's header, like the real core.
void previewSetDeviceName(String name) => _device = name;

EntryCard _card(String id, _Entry e) => EntryCard(
      id: id,
      name: e.name,
      username: e.username,
      url: e.url,
      category: e.category,
      favourite: e.favourite,
      weak: passwordStrength(password: e.password) < 3,
    );

Future<List<EntryCard>> entries({required String query}) async => previewOpen(() {
      final q = query.trim().toLowerCase();
      return [
        for (final MapEntry(key: id, value: e) in _entries.entries)
          if (!e.trashed && [e.name, e.username, e.url, e.notes].any((f) => f.toLowerCase().contains(q))) _card(id, e),
      ]..sort((a, b) => a.name.toLowerCase().compareTo(b.name.toLowerCase()));
    });

Future<List<CategoryCard>> categories() async => previewOpen(() => [
      for (final c in _categories)
        CategoryCard(
          id: c.id,
          name: c.name,
          colour: c.colour,
          count: _entries.values.where((e) => !e.trashed && e.category == c.id).length,
        ),
    ]);

String _checkCategory(String name, String colour, {String? skip}) {
  if (name.trim().isEmpty) throw AnyhowException('a category needs a name');
  if (_categories.any((c) => c.id != skip && c.name.toLowerCase() == name.trim().toLowerCase())) {
    throw AnyhowException("a category called '${name.trim()}' already exists");
  }
  if (!RegExp(r'^#[0-9a-fA-F]{6}$').hasMatch(colour.trim())) throw AnyhowException('a colour looks like #00ff66');
  return colour.trim().toLowerCase();
}

Future<String> addCategory({required String name, required String colour}) async => previewOpen(() {
      final c = _Category('c${DateTime.now().microsecondsSinceEpoch}', name.trim(), _checkCategory(name, colour));
      _categories.add(c);
      return c.id;
    });

Future<void> updateCategory({required String id, required String name, required String colour}) async =>
    previewOpen(() {
      final c = _categories.firstWhere((c) => c.id == id, orElse: () => throw AnyhowException('that category is gone'));
      c.colour = _checkCategory(name, colour, skip: id);
      c.name = name.trim();
    });

Future<void> deleteCategory({required String id}) async => previewOpen(() {
      if (!_categories.any((c) => c.id == id)) throw AnyhowException('that category is gone');
      _categories.removeWhere((c) => c.id == id);
    });

Future<void> reorderCategories({required List<String> ids}) async => previewOpen(() {
      final byId = {for (final c in _categories) c.id: c};
      final order = {...ids.where(byId.containsKey)};
      final sorted = [...order.map((id) => byId[id]!), ..._categories.where((c) => !order.contains(c.id))];
      _categories
        ..clear()
        ..addAll(sorted);
    });

Future<List<String>> recent() async => previewOpen(() => List.of(_recent));

Future<void> setFavourite({required String id, required bool favourite}) async =>
    previewOpen(() => _entries[id]!.favourite = favourite);

Future<String?> copyPassword({required String id}) async => previewOpen(() {
      _recent
        ..remove(id)
        ..insert(0, id);
      if (_recent.length > 5) _recent.removeLast();
      return _entries[id]!.password;
    });

void clearClipboard() {}

Future<EntryDetails> entryDetails({required String id}) async => previewOpen(() {
      final e = _entries[id]!;
      return EntryDetails(
        id: id,
        name: e.name,
        username: e.username,
        url: e.url,
        notes: e.notes,
        category: e.category,
        favourite: e.favourite,
        strength: passwordStrength(password: e.password),
        created: PlatformInt64Util.from(e.created),
        modified: PlatformInt64Util.from(e.modified),
        versions: [for (final (v, _) in e.history) v],
      );
    });

Future<String> revealPassword({required String id}) async => previewOpen(() => _entries[id]!.password);

Future<String> versionPassword({required String id, required int index}) async =>
    previewOpen(() => _entries[id]!.history[index].$2);

Future<String> addEntry({required EntryInput input}) async => previewOpen(() {
      if ((input.password ?? '').isEmpty) throw AnyhowException("the password can't be empty");
      _checkName(input.name);
      final id = 'e${_nextId++}';
      _entries[id] = _Entry(input.name.trim(), input.username.trim(), input.url.trim(), input.category, false,
          input.password!, input.notes)
        ..created = _now()
        ..modified = _now();
      return id;
    });

Future<void> updateEntry({required String id, required EntryInput input}) async => previewOpen(() {
      if (input.password == '') throw AnyhowException("the password can't be empty");
      _checkName(input.name);
      final e = _entries[id]!;
      e.history.insert(0, (
        Version(name: e.name, username: e.username, url: e.url, notes: e.notes, category: e.category,
            modified: PlatformInt64Util.from(e.modified)),
        e.password,
      ));
      if (e.history.length > 5) e.history.removeLast();
      e
        ..name = input.name.trim()
        ..username = input.username.trim()
        ..url = input.url.trim()
        ..notes = input.notes
        ..category = input.category
        ..password = input.password ?? e.password
        ..modified = _now();
    });

Future<void> trashEntry({required String id}) async => previewOpen(() {
      _entries[id]!
        ..trashed = true
        ..trashedAt = _now();
    });

// The trash stand-in (preview_trash.dart) works on the same pretend entries.
List<({String id, String name, String detail, int at})> previewTrashedEntries() => [
      for (final MapEntry(key: id, value: e) in _entries.entries)
        if (e.trashed) (id: id, name: e.name, detail: e.username.isEmpty ? e.url : e.username, at: e.trashedAt),
    ];

bool previewHasTrashedEntry(String id) => _entries[id]?.trashed ?? false;

void previewRestoreEntry(String id) => _entries[id]!.trashed = false;

void previewPurgeEntry(String id) => _entries.remove(id);

// The backup stand-in (preview_backup.dart) restores into the same pretend entries.
bool previewHasEntry(String name) => _entries.values.any((e) => e.name == name);

void previewAddEntry(String name, String username, String password) =>
    _entries['e${_nextId++}'] = _Entry(name, username, '', null, false, password);

// The settings stand-in (preview_settings.dart) works on the same pretend vault.
void previewChangePassword(String current, String next) {
  if (next.runes.length < minPasswordChars()) {
    throw AnyhowException('the master password needs at least ${minPasswordChars()} characters');
  }
  if (current != _password) throw AnyhowException('wrong password');
  _password = next;
}

/// Adds the sample "old vault.py" entries that aren't there yet, uncategorised; returns (imported, skipped).
(int, int) previewImportSample() {
  final old = {
    'Old webmail': ('me@oldmail.example', 'mail-pw-2019'),
    'Old shop': ('me', 'shop-pw-2020'),
    'Old VPN': ('vpn-user', 'vpn-pw-2021'),
  };
  var imported = 0;
  for (final MapEntry(key: name, value: (user, pw)) in old.entries) {
    if (_entries.values.any((e) => (e.name, e.username, e.password) == (name, user, pw))) continue;
    _entries['e${_nextId++}'] = _Entry(name, user, '', null, false, pw);
    imported++;
  }
  return (imported, old.length - imported);
}

String generatePassword({required int length, required bool symbols}) {
  const letters = 'abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789';
  final chars = symbols ? '$letters!@#\$%^&*()-_=+[]{};:,.<>/?~' : letters;
  final r = Random.secure();
  return String.fromCharCodes([for (var i = 0; i < length; i++) chars.codeUnitAt(r.nextInt(chars.length))]);
}

Future<void> saveDraft({required String data}) async => previewOpen(() => _draft = data);

Future<String?> takeDraft() async => previewOpen(() {
      final d = _draft;
      _draft = null;
      return d;
    });

void _checkName(String name) {
  if (name.trim().isEmpty) throw AnyhowException('an entry needs a name');
}

/// For preview_sync.dart (the conflict picker): an entry's fields, and a way to overwrite them with the version kept.
({String name, String username, String url, String notes, String password, int modified}) previewEntryFields(String id) {
  final e = _entries[id]!;
  return (name: e.name, username: e.username, url: e.url, notes: e.notes, password: e.password, modified: e.modified);
}

void previewSetEntryFields(String id, {required String username, required String notes, required String password, required int modified}) {
  _entries[id]!
    ..username = username
    ..notes = notes
    ..password = password
    ..modified = modified;
}

/// Runs `f` if the pretend vault is unlocked, like Rust's `with`. Other preview_*.dart files use it too.
T previewOpen<T>(T Function() f) => secondsLeft() > 0 ? f() : throw AnyhowException('the vault is locked');
