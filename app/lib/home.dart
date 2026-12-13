import 'dart:async';

import 'package:flutter/material.dart';

import 'backup.dart';
import 'devices.dart';
import 'entry_editor.dart';
import 'images.dart';
import 'passwords.dart';
import 'screen_capture.dart';
import 'settings.dart';
import 'sync.dart';
import 'trash.dart';
import 'ui.dart';
import 'vault_api.dart' as rpv;

/// What the body shows: the two tabs (FEATURES 24), then the pages Neon Vault doesn't have.
enum View { passwords, images, trash, devices, sync }

/// The unlocked shell: Neon Vault's header (auto-lock countdown, Backup / Restore / Change key,
/// Lock, Add) over the open view.
class Home extends StatefulWidget {
  const Home({super.key, required this.onLock});
  final VoidCallback onLock;

  @override
  State<Home> createState() => _HomeState();
}

class _HomeState extends State<Home> {
  var _device = rpv.deviceName();
  var _passwords = GlobalKey<PasswordsPageState>();
  var _images = GlobalKey<ImagesPageState>();
  View _view = View.passwords;
  int _left = rpv.secondsLeft();
  late final Timer _tick;
  bool _draftSaved = false;
  // Android: the app may be closed once it's in the background, so an open editor is kept as a draft.
  final _lifecycle = AppLifecycleListener(onPause: () => saveOpenDraft?.call());

  @override
  void initState() {
    super.initState();
    allowScreenCapture(false);
    vaultChanged.addListener(_rebuild);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      backupAfterUnlock(context); // team A, F9
      syncAfterUnlock(context); // team B, F8
    });
    // Rust holds the deadline; this only shows it, and returns to the login once Rust has locked.
    _tick = Timer.periodic(const Duration(seconds: 1), (_) {
      final left = rpv.secondsLeft();
      if (left == 0) return widget.onLock();
      // FEATURES 25: an open editor is kept as a draft just before Rust locks (the keys go at 0).
      if (left <= 3 && !_draftSaved) {
        _draftSaved = true;
        saveOpenDraft?.call();
      }
      if (left <= 60 && _left > 60) _warn();
      setState(() => _left = left);
    });
  }

  @override
  void dispose() {
    _tick.cancel();
    _lifecycle.dispose();
    vaultChanged.removeListener(_rebuild);
    syncOnLock();
    allowScreenCapture(false);
    super.dispose();
  }

  void _rebuild() => setState(() {
    // New keys too: a GlobalKey would carry the old page's state over instead of reloading it.
    _passwords = GlobalKey();
    _images = GlobalKey();
    _device = rpv.deviceName(); // a rename on the Devices page
  });

  void _show(View view) {
    setState(() => _view = view);
    allowScreenCapture(
      view == View.images,
    ); // FEATURES: screenshots only on the Images tab
  }

  Widget get _page => KeyedSubtree(
    // A new key after any change (restore, import, sync) reloads the page.
    key: ValueKey((_view, vaultChanged.value)),
    child: switch (_view) {
      View.passwords => PasswordsPage(key: _passwords),
      View.images => ImagesPage(key: _images),
      View.trash => const TrashPage(),
      View.devices => const DevicesPage(),
      View.sync => const SyncPage(),
    },
  );

  Widget _nav() {
    Widget tab(View v, String text, IconData icon) {
      final on = _view == v;
      return InkWell(
        onTap: () => _show(v),
        child: Container(
          padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 12),
          decoration: BoxDecoration(
            border: Border(
              bottom: BorderSide(
                color: on ? accent : Colors.transparent,
                width: 2,
              ),
            ),
          ),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Icon(icon, size: 15, color: on ? accent : faint),
              const SizedBox(width: 8),
              Text(
                text,
                style: mono.copyWith(
                  fontSize: 11,
                  letterSpacing: 2,
                  color: on ? accent : muted,
                ),
              ),
            ],
          ),
        ),
      );
    }

    return Container(
      decoration: BoxDecoration(
        border: Border(
          bottom: BorderSide(color: accent.withValues(alpha: 0.1)),
        ),
      ),
      padding: const EdgeInsets.symmetric(horizontal: 10),
      child: SingleChildScrollView(
        scrollDirection: Axis.horizontal,
        child: Row(
          children: [
            tab(View.passwords, 'PASSWORDS', Icons.key_outlined),
            tab(View.images, 'IMAGES', Icons.image_outlined),
            Container(
              width: 1,
              height: 18,
              margin: const EdgeInsets.symmetric(horizontal: 10),
              color: line,
            ),
            tab(View.trash, 'TRASH', Icons.delete_outline),
            tab(View.devices, 'DEVICES', Icons.devices_outlined),
            tab(View.sync, 'SYNC', Icons.sync),
          ],
        ),
      ),
    );
  }

  /// Neon Vault's EXPORT | RESTORE | CHANGE KEY group, as Backup | Restore | Change key, plus Import.
  Widget _vaultActions() {
    // Phones get icons only, as in Neon Vault's phone layout.
    final compact = MediaQuery.sizeOf(context).width < 700;
    Widget button(
      String text,
      IconData icon,
      Future<void> Function(BuildContext) open,
    ) => compact
        ? IconButton(
            onPressed: () => open(context),
            tooltip: text[0] + text.substring(1).toLowerCase(),
            icon: Icon(icon, size: 18),
            color: muted,
          )
        : TextButton.icon(
            onPressed: () => open(context),
            icon: Icon(icon, size: 15),
            label: Text(text, style: const TextStyle(letterSpacing: 1.4)),
            style: TextButton.styleFrom(
              foregroundColor: muted,
              shape: const RoundedRectangleBorder(),
              padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 14),
            ),
          );
    return Container(
      decoration: BoxDecoration(border: Border.all(color: line)),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          button('BACKUP', Icons.download_outlined, showBackupDialog),
          button('RESTORE', Icons.restore_page_outlined, showRestoreDialog),
          button('CHANGE KEY', Icons.key_outlined, showChangePasswordDialog),
          button('IMPORT', Icons.input_outlined, showImportDialog),
        ],
      ),
    );
  }

  // FEATURES 25: a warning one minute before auto-lock.
  void _warn() => toast(
    context,
    'The vault locks in 1 minute',
    icon: Icons.timer_outlined,
    duration: const Duration(seconds: 15),
  );

  @override
  Widget build(BuildContext context) {
    String two(int n) => '$n'.padLeft(2, '0');
    final clock = '${two(_left ~/ 60)}:${two(_left % 60)}';
    final label = mono.copyWith(fontSize: 10, letterSpacing: 1.6);
    return Scaffold(
      body: CustomPaint(
        painter: _Grid(),
        child: SafeArea(
          child: Center(
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 1536),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment
                    .stretch, // header spans the width, like Neon Vault
                children: [
                  Container(
                    padding: const EdgeInsets.fromLTRB(24, 18, 24, 18),
                    decoration: BoxDecoration(
                      border: Border(
                        bottom: BorderSide(
                          color: accent.withValues(alpha: 0.1),
                        ),
                      ),
                    ),
                    child: Wrap(
                      alignment: WrapAlignment.spaceBetween,
                      crossAxisAlignment: WrapCrossAlignment.center,
                      spacing: 16,
                      runSpacing: 12,
                      children: [
                        Row(
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            Container(
                              width: 40,
                              height: 40,
                              decoration: BoxDecoration(
                                color: accent.withValues(alpha: 0.06),
                                border: Border.all(
                                  color: accent.withValues(alpha: 0.3),
                                ),
                              ),
                              child: const Icon(
                                Icons.key_outlined,
                                color: accent,
                                size: 20,
                              ),
                            ),
                            const SizedBox(width: 14),
                            Column(
                              crossAxisAlignment: CrossAxisAlignment.start,
                              children: [
                                Row(
                                  mainAxisSize: MainAxisSize.min,
                                  children: [
                                    Text(
                                      'REMOTE / VAULT',
                                      style: mono.copyWith(
                                        fontSize: 14,
                                        fontWeight: FontWeight.bold,
                                        letterSpacing: 4,
                                      ),
                                    ),
                                    const SizedBox(width: 10),
                                    Container(
                                      padding: const EdgeInsets.symmetric(
                                        horizontal: 8,
                                        vertical: 2,
                                      ),
                                      decoration: BoxDecoration(
                                        color: accent.withValues(alpha: 0.1),
                                        border: Border.all(
                                          color: accent.withValues(alpha: 0.5),
                                        ),
                                        borderRadius: BorderRadius.circular(20),
                                      ),
                                      child: Text(
                                        'UNLOCKED',
                                        style: label.copyWith(
                                          fontSize: 8,
                                          color: accent,
                                        ),
                                      ),
                                    ),
                                  ],
                                ),
                                const SizedBox(height: 4),
                                Text(
                                  '${_device.toUpperCase()}  ·  SESSION ACTIVE',
                                  style: label.copyWith(color: faint),
                                ),
                              ],
                            ),
                          ],
                        ),
                        Wrap(
                          spacing: 12,
                          runSpacing: 8,
                          crossAxisAlignment: WrapCrossAlignment.center,
                          children: [
                            Container(
                              padding: const EdgeInsets.symmetric(
                                horizontal: 12,
                                vertical: 8,
                              ),
                              decoration: BoxDecoration(
                                color: panel,
                                border: Border.all(
                                  color: const Color(0xFF16202E),
                                ),
                              ),
                              child: Row(
                                mainAxisSize: MainAxisSize.min,
                                children: [
                                  Icon(
                                    Icons.monitor_heart_outlined,
                                    size: 14,
                                    color: _left <= 60 ? danger : accent,
                                  ),
                                  const SizedBox(width: 8),
                                  Text(
                                    'AUTO-LOCK',
                                    style: label.copyWith(color: muted),
                                  ),
                                  const SizedBox(width: 8),
                                  Text(
                                    clock,
                                    style: label.copyWith(
                                      fontSize: 11,
                                      color: _left <= 60 ? danger : accent,
                                    ),
                                  ),
                                ],
                              ),
                            ),
                            _vaultActions(),
                            TextButton.icon(
                              onPressed: widget.onLock,
                              icon: const Icon(Icons.lock_outline, size: 16),
                              label: const Text(
                                'LOCK VAULT',
                                style: TextStyle(letterSpacing: 1.6),
                              ),
                              style: TextButton.styleFrom(
                                foregroundColor: const Color(0xFF62748E),
                              ),
                            ),
                            if (_view case View.passwords || View.images)
                              FilledButton.icon(
                                onPressed: () => _view == View.passwords
                                    ? _passwords.currentState?.add()
                                    : _images.currentState?.add(),
                                icon: const Icon(Icons.add, size: 16),
                                label: Text(
                                  _view == View.passwords
                                      ? 'ADD PASSWORD'
                                      : 'ADD IMAGE',
                                  style: const TextStyle(letterSpacing: 1.4),
                                ),
                                style: FilledButton.styleFrom(
                                  backgroundColor: accent,
                                  foregroundColor: background,
                                  shape: RoundedRectangleBorder(
                                    borderRadius: BorderRadius.circular(6),
                                  ),
                                ),
                              ),
                          ],
                        ),
                      ],
                    ),
                  ),
                  _nav(),
                  Expanded(child: _page),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// Neon Vault's faint background grid.
class _Grid extends CustomPainter {
  @override
  void paint(Canvas canvas, Size size) {
    final p = Paint()..color = accent.withValues(alpha: 0.03);
    // On the half pixel, so each line is one crisp pixel rather than two blurred ones.
    for (double x = 0.5; x < size.width; x += 40) {
      canvas.drawLine(Offset(x, 0), Offset(x, size.height), p);
    }
    for (double y = 0.5; y < size.height; y += 40) {
      canvas.drawLine(Offset(0, y), Offset(size.width, y), p);
    }
  }

  @override
  bool shouldRepaint(_Grid oldDelegate) => false;
}
