import 'package:flutter/material.dart';

import 'ui.dart';

/// Sync (F8). Owned by team B; a placeholder until then.
class SyncPage extends StatefulWidget {
  const SyncPage({super.key});

  @override
  State<SyncPage> createState() => SyncPageState();
}

class SyncPageState extends State<SyncPage> {
  @override
  Widget build(BuildContext context) => const ComingSoon('Sync arrives in F8');
}

/// Called by Home once after each unlock: GitHub sync at unlock and Wi-Fi sync start here (FEATURES 11).
Future<void> syncAfterUnlock(BuildContext context) async {}

/// Called by Home when the vault locks: stop anything syncAfterUnlock started.
void syncOnLock() {}
