import 'dart:io';

import 'package:flutter/foundation.dart';

import 'package:flutter/material.dart';
import 'package:path_provider/path_provider.dart';

import 'home.dart';
import 'login.dart';
import 'vault_api.dart' as rpv;
import 'src/rust/frb_generated.dart';

// Neon Vault's palette, sampled from its screenshots (DESIGN.md).
const accent = Color(0xFF00FF66);
const danger = Color(0xFFFF3366);
const background = Color(0xFF03070C);
const panel = Color(0xFF09101B);
const muted = Color(0xFF8A9BB2);
const faint = Color(0xFF425168);
const mono = TextStyle(fontFamily: 'IBM Plex Mono');

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  if (!kIsWeb) await RustLib.init(); // web previews use preview_vault.dart instead
  final dir = kIsWeb
      ? ''
      : Platform.isWindows
      ? '${Platform.environment['APPDATA']}\\RemotePasswordVault'
      : (await getApplicationSupportDirectory()).path;
  runApp(VaultApp(dir: dir));
}

class VaultApp extends StatefulWidget {
  const VaultApp({super.key, required this.dir});
  final String dir;

  @override
  State<VaultApp> createState() => _VaultAppState();
}

class _VaultAppState extends State<VaultApp> {
  bool _unlocked = false;

  // Locking swaps the whole tree back to the login, so every screen and text field is thrown away.
  void _lock() {
    rpv.lock();
    setState(() => _unlocked = false);
  }

  @override
  Widget build(BuildContext context) => MaterialApp(
        title: 'Remote Password Vault',
        debugShowCheckedModeBanner: false,
        theme: ThemeData(
          brightness: Brightness.dark,
          scaffoldBackgroundColor: background,
          colorScheme: const ColorScheme.dark(primary: accent, surface: background, error: danger),
        ),
        home: _unlocked
            ? Home(onLock: _lock)
            : Login(
                dir: widget.dir,
                setup: !rpv.vaultExists(dir: widget.dir),
                onUnlocked: () => setState(() => _unlocked = true),
              ),
      );
}
