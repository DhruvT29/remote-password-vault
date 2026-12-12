import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

import 'vault_api.dart' as rpv;

Timer? _clearTimer;
String? _copied;

/// Copies an entry's password (FEATURES 3). Three minutes later the clipboard is cleared if it still holds it.
/// It isn't cleared if the app is closed first: the vault never runs in the background.
Future<void> copyPassword(String id) async {
  final text = await rpv.copyPassword(id: id); // null: Rust has copied it already, privately (Windows)
  if (text != null) await Clipboard.setData(ClipboardData(text: text));
  _copied = text;
  _clearTimer?.cancel();
  _clearTimer = Timer(const Duration(minutes: 3), _clear);
}

Future<void> copyText(String text) => Clipboard.setData(ClipboardData(text: text));

Future<void> _clear() async {
  final copied = _copied;
  _copied = null;
  if (copied == null) return rpv.clearClipboard(); // Windows: Rust checks it's still ours
  // shortcut: Android can't read the clipboard from the background, so this skips the clear there; a native
  // clear with the "sensitive" flag comes with the Android build. Browsers would ask before reading, so web just clears.
  if (kIsWeb || (await Clipboard.getData(Clipboard.kTextPlain))?.text == copied) {
    await Clipboard.setData(const ClipboardData(text: ''));
  }
}
