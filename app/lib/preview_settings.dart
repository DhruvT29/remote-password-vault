// Web preview only: the stand-in for src/rust/api/settings.dart. It changes the pretend vault's master
// password and "imports" a few sample entries (browsers can't read a real vault.py file).
import 'package:flutter_rust_bridge/flutter_rust_bridge.dart' show AnyhowException;

import 'preview_vault.dart';
import 'src/rust/api/settings.dart' show ImportResult;

export 'src/rust/api/settings.dart' show ImportResult;

Future<void> changeMasterPassword({required String current, required String newPassword}) async =>
    previewOpen(() => previewChangePassword(current, newPassword));

/// Any password except "wrong" opens the sample file. A second run finds the entries already there.
Future<ImportResult> importVaultPy({required String path, required String password}) async => previewOpen(() {
      if (password == 'wrong') throw AnyhowException('wrong password');
      final (imported, skipped) = previewImportSample();
      return ImportResult(imported: imported, skipped: skipped);
    });
