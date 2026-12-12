// Web preview only. The vault core (Rust, SQLite) can't run in a browser, so web builds use this
// stand-in with the same calls as src/rust/api/vault.dart. It keeps one pretend vault in memory
// until the tab reloads, and nothing is encrypted or saved: never use the web build for real data.
import 'package:flutter_rust_bridge/flutter_rust_bridge.dart' show AnyhowException;

import 'src/rust/api/vault.dart' show CategoryCard, EntryCard;

export 'src/rust/api/vault.dart' show CategoryCard, EntryCard;

String? _password, _device;
DateTime? _deadline;
final _recent = <String>[];

// Add ?lock=75 to the address to shorten auto-lock and preview the warning.
final _autoLock = Duration(seconds: int.tryParse(Uri.base.queryParameters['lock'] ?? '') ?? 15 * 60);

// Pretend data, so each page has something to show.
final _categories = [
  ('c1', 'Developer', '#3b82f6'),
  ('c2', 'Finance', '#00ff66'),
  ('c3', 'Automation', '#facc15'),
  ('c4', 'Personal', '#22d3ee'),
  ('c5', 'Social', '#ec4899'),
  ('c6', 'Work', '#a855f7'),
];
final _entries = <String, (EntryCard, String password)>{
  for (final (id, name, user, url, cat, fav, pw) in [
    ('e1', 'GitHub', 'dev@example.com', 'https://github.com', 'c1', true, 'x7#Lq9!vR2@mZ4w'),
    ('e2', 'Preview Console', 'preview@example.com', '', 'c3', false, 'Tr0ub4dor&3-horse'),
    ('e3', 'Stripe Dashboard', 'finance@example.com', 'https://dashboard.stripe.com', 'c2', false, 'n8^Vd!2qPz@4LmKe'),
    ('e4', 'Notion HQ', 'ops@example.com', 'https://notion.so', 'c6', false, 'Kp4!zR8#wQ2@vN6s'),
    ('e5', 'Netflix', 'movies@example.com', 'https://netflix.com', 'c4', false, 'password1'),
    ('e6', 'City Bank', 'me@example.com', '', 'c2', true, 'Qz9!mW2#rT6@yB4u'),
    ('e7', 'Old forum', 'oldname', '', null, false, 'letmein'),
  ])
    id: (
      EntryCard(id: id, name: name, username: user, url: url, category: cat, favourite: fav, weak: pw.length < 10),
      pw,
    ),
};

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

int secondsLeft() {
  final ms = _deadline?.difference(DateTime.now()).inMilliseconds ?? 0;
  if (ms <= 0) _deadline = null;
  return ms <= 0 ? 0 : (ms / 1000).ceil();
}

String deviceName() => _open(() => _device!);

Future<List<EntryCard>> entries({required String query}) async => _open(() {
      final q = query.trim().toLowerCase();
      return [
        for (final (e, _) in _entries.values)
          if ([e.name, e.username, e.url].any((f) => f.toLowerCase().contains(q))) e,
      ]..sort((a, b) => a.name.toLowerCase().compareTo(b.name.toLowerCase()));
    });

Future<List<CategoryCard>> categories() async => _open(() => [
      for (final (id, name, colour) in _categories)
        CategoryCard(id: id, name: name, colour: colour, count: _entries.values.where((e) => e.$1.category == id).length),
    ]);

Future<List<String>> recent() async => _open(() => List.of(_recent));

Future<void> setFavourite({required String id, required bool favourite}) async => _open(() {
      final (e, pw) = _entries[id]!;
      _entries[id] = (
        EntryCard(id: e.id, name: e.name, username: e.username, url: e.url, category: e.category, favourite: favourite, weak: e.weak),
        pw,
      );
    });

Future<String?> copyPassword({required String id}) async => _open(() {
      _recent
        ..remove(id)
        ..insert(0, id);
      if (_recent.length > 5) _recent.removeLast();
      return _entries[id]!.$2;
    });

void clearClipboard() {}

T _open<T>(T Function() f) => secondsLeft() > 0 ? f() : throw AnyhowException('the vault is locked');
