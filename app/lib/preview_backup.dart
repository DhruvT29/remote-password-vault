// Web preview only: the stand-in for src/rust/api/backup.dart. Browsers have no file system, so "back up" only
// records the time, and "restore" offers a few sample items that it adds to the pretend vault's entries.
// The reminder is due on the first unlock of a session that was opened with ?backupdue=1 (so other previews aren't blocked by it).
import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart' show PlatformInt64, PlatformInt64Util;

import 'preview_vault.dart';
import 'src/rust/api/backup.dart' show BackupItem;

export 'src/rust/api/backup.dart' show BackupItem;

int? _last;
bool _reminded = false;

// name, user, password, deleted for good since the backup
const _samples = [
  ('Work VPN', 'me@work.example', 'vpn-Pw-2025!', false),
  ('Library card', '2100 4455', 'lib-card-7731', false),
  ('Old gym', 'member88', 'gym-pw-2022', true),
];

Future<void> makeBackup({required String path}) async => previewOpen(() {});

Future<void> backupSaved() async => previewOpen(() => _last = DateTime.now().millisecondsSinceEpoch ~/ 1000);

Future<List<BackupItem>> backupPreview({required String path}) async => previewOpen(() => [
      for (final (i, (name, _, _, gone)) in _samples.indexed)
        if (!previewHasEntry(name)) BackupItem(id: 's$i', kind: 'entry', name: name, deletedSince: gone),
    ]);

Future<int> restoreFromBackup({required String path, required List<String> ids}) async => previewOpen(() {
      var n = 0;
      for (final (i, (name, user, pw, _)) in _samples.indexed) {
        if (!ids.contains('s$i') || previewHasEntry(name)) continue;
        previewAddEntry(name, user, pw);
        n++;
      }
      return n;
    });

Future<bool> backupDue() async => previewOpen(() => !_reminded && Uri.base.queryParameters['backupdue'] == '1');

Future<void> backupReminded() async => previewOpen(() => _reminded = true);

Future<PlatformInt64?> lastBackupTime() async => previewOpen(() => _last == null ? null : PlatformInt64Util.from(_last!));
