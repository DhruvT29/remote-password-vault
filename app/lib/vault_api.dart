// The vault calls the screens use: the real Rust core, or the in-memory stand-in on web previews.
export 'src/rust/api/vault.dart' if (dart.library.js_interop) 'preview_vault.dart';
