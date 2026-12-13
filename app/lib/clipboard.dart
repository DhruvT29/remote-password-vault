import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:url_launcher/url_launcher.dart';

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

/// FEATURES 22: copies the password and opens the entry's website. Only web addresses open, so a
/// synced entry can't launch other kinds of links. Returns the host it opened.
Future<String> copyAndOpen(String id, String url) async {
  final uri = Uri.tryParse(url.contains('://') ? url : 'https://$url');
  if (uri == null || !{'http', 'https'}.contains(uri.scheme) || uri.host.isEmpty) {
    throw const FormatException('only web addresses (http or https) can be opened');
  }
  await copyPassword(id);
  if (!await launchUrl(uri, mode: LaunchMode.externalApplication)) {
    throw const FormatException("couldn't open the browser");
  }
  return uri.host;
}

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
