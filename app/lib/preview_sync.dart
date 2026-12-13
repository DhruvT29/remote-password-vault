// Web preview only: in-memory stand-in for src/rust/api/sync.dart (see preview_vault.dart). Nothing is sent anywhere.
import 'package:flutter_rust_bridge/flutter_rust_bridge.dart' show AnyhowException;
import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart' show PlatformInt64, PlatformInt64Util;

import 'preview_vault.dart' show previewEntryFields, previewOpen, previewSetEntryFields;
import 'src/rust/api/sync.dart' show ConflictCard, ConflictSide, SyncResult;

export 'src/rust/api/sync.dart' show ConflictCard, ConflictSide, SyncResult;

String? _repo; // the token is dropped as soon as it's checked: like the real call, it never comes back
int? _lastSync, _phoneSynced;
bool _syncedOnce = false;
// The pretend phone changed GitHub's username, notes and password, so the first sync finds a conflict on it.
const _conflictId = 'e1';
({String username, String notes, String password, int modified})? _theirs;

int _now() => DateTime.now().millisecondsSinceEpoch ~/ 1000;

/// For preview_devices.dart: when this device, or the pretend phone, last synced, or null.
PlatformInt64? lastSynced(bool thisDevice) {
  final s = thisDevice ? _lastSync : (_phoneSynced ?? _now() - 86400 * 2);
  return s == null ? null : PlatformInt64Util.from(s);
}

Future<void> setGithubSync({required String repo, required String token}) async => previewOpen(() {
      final r = repo.trim().replaceFirst('https://github.com/', '').replaceFirst(RegExp(r'\.git$'), '').replaceAll(RegExp(r'^/+|/+$'), '');
      if (r.split('/').length != 2 || token.trim().isEmpty) {
        throw AnyhowException('give the repository as owner/name, and a token');
      }
      _repo = r;
    });

Future<String?> githubRepoName() async => previewOpen(() => _repo);

Future<SyncResult> syncNow() async {
  previewOpen(() {});
  final repo = _repo;
  if (repo == null) throw AnyhowException('set up the GitHub repository first');
  await Future<void>.delayed(const Duration(milliseconds: 1500));
  previewOpen(() {}); // locked meanwhile
  if (repo == 'bad/repo') throw AnyhowException("GitHub can't find the repository $repo with this token");
  _lastSync = _now();
  _phoneSynced = _now() - 25 * 60;
  if (_syncedOnce) return SyncResult(sent: 0, received: 0, conflicts: 0);
  _syncedOnce = true;
  _theirs = (
    username: 'dev@phone.example',
    notes: 'Primary code repository (edited on the phone)',
    password: 'ph0ne-Gh!Tq7@Lm2x',
    modified: _now() - 3600,
  );
  return SyncResult(sent: 3, received: 1, conflicts: 1);
}

Future<PlatformInt64?> lastSyncTime() async => previewOpen(() => lastSynced(true));

Future<List<ConflictCard>> syncConflicts() async => previewOpen(() {
      final t = _theirs;
      if (t == null) return <ConflictCard>[];
      final m = previewEntryFields(_conflictId);
      return [
        ConflictCard(
          id: _conflictId,
          mine: ConflictSide(name: m.name, username: m.username, url: m.url, notes: m.notes, modified: _seconds(m.modified)),
          theirs: ConflictSide(name: m.name, username: t.username, url: m.url, notes: t.notes, modified: _seconds(t.modified)),
        ),
      ];
    });

PlatformInt64 _seconds(int s) => PlatformInt64Util.from(s);

Future<String> conflictPassword({required String id, required bool theirs}) async => previewOpen(() {
      final t = _theirs;
      if (id != _conflictId || t == null) throw AnyhowException('that conflict is already settled');
      return theirs ? t.password : previewEntryFields(id).password;
    });

Future<void> resolveSyncConflict({required String id, required bool keepTheirs}) async => previewOpen(() {
      final t = _theirs;
      if (id != _conflictId || t == null) throw AnyhowException('that conflict is already settled');
      if (keepTheirs) previewSetEntryFields(id, username: t.username, notes: t.notes, password: t.password, modified: t.modified);
      _theirs = null;
    });

// Wi-Fi sync (F8b): pretend. One sample sync arrives a few seconds after starting, so the Sync page's card can be
// seen; it changes nothing (received 0), so the page doesn't reload.
int _wifiRun = 0;

Stream<SyncResult> wifiStart() async* {
  previewOpen(() {});
  final me = ++_wifiRun;
  await Future<void>.delayed(const Duration(seconds: 4));
  if (me != _wifiRun) return;
  previewOpen(() {}); // locked meanwhile
  _lastSync = _phoneSynced = _now();
  yield SyncResult(sent: 1, received: 0, conflicts: 0);
}

void wifiStop() => _wifiRun++;
