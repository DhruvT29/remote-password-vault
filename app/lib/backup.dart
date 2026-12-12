import 'package:flutter/material.dart';

import 'ui.dart';

// Backup and restore (F9). Owned by team A; placeholders until then.

Future<void> showBackupDialog(BuildContext context) async => toast(context, 'Backup arrives in F9');

Future<void> showRestoreDialog(BuildContext context) async => toast(context, 'Restore arrives in F9');

/// Called by Home once after each unlock: the backup reminder (FEATURES 23) goes here.
Future<void> backupAfterUnlock(BuildContext context) async {}
