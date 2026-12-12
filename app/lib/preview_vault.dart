// Web preview only. The vault core (Rust, SQLite) can't run in a browser, so web builds use this
// stand-in with the same calls as src/rust/api/vault.dart. It keeps one pretend vault in memory
// until the tab reloads, and nothing is encrypted or saved: never use the web build for real data.
import 'package:flutter_rust_bridge/flutter_rust_bridge.dart' show AnyhowException;

String? _password, _device;
DateTime? _deadline;

// Add ?lock=75 to the address to shorten auto-lock and preview the warning.
final _autoLock = Duration(seconds: int.tryParse(Uri.base.queryParameters['lock'] ?? '') ?? 15 * 60);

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

String deviceName() => secondsLeft() > 0 ? _device! : throw AnyhowException('the vault is locked');
