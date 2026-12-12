import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';

import 'main.dart';
import 'vault_api.dart' as rpv;

/// The unlocked shell: Neon Vault's header with the auto-lock countdown and Lock.
/// The tabs arrive from F2 on.
class Home extends StatefulWidget {
  const Home({super.key, required this.onLock});
  final VoidCallback onLock;

  @override
  State<Home> createState() => _HomeState();
}

class _HomeState extends State<Home> {
  final _device = rpv.deviceName();
  int _left = rpv.secondsLeft();
  late final Timer _tick;

  @override
  void initState() {
    super.initState();
    // Rust holds the deadline; this only shows it, and returns to the login once Rust has locked.
    _tick = Timer.periodic(const Duration(seconds: 1), (_) {
      final left = rpv.secondsLeft();
      if (left == 0) return widget.onLock();
      if (left <= 60 && _left > 60) _warn();
      setState(() => _left = left);
    });
  }

  @override
  void dispose() {
    _tick.cancel();
    super.dispose();
  }

  // FEATURES 25: a warning one minute before auto-lock.
  void _warn() => ScaffoldMessenger.of(context).showSnackBar(SnackBar(
        duration: const Duration(seconds: 15),
        behavior: SnackBarBehavior.floating,
        width: math.min(420, MediaQuery.sizeOf(context).width - 32),
        backgroundColor: panel,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(8),
          side: BorderSide(color: accent.withValues(alpha: 0.35)),
        ),
        content: Text('THE VAULT LOCKS IN 1 MINUTE', style: mono.copyWith(color: accent, fontSize: 12, letterSpacing: 1.6)),
      ));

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
                crossAxisAlignment: CrossAxisAlignment.stretch, // header spans the width, like Neon Vault
                children: [
                  Container(
                    padding: const EdgeInsets.fromLTRB(24, 18, 24, 18),
                    decoration: BoxDecoration(border: Border(bottom: BorderSide(color: accent.withValues(alpha: 0.1)))),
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
                                border: Border.all(color: accent.withValues(alpha: 0.3)),
                              ),
                              child: const Icon(Icons.key_outlined, color: accent, size: 20),
                            ),
                            const SizedBox(width: 14),
                            Column(
                              crossAxisAlignment: CrossAxisAlignment.start,
                              children: [
                                Row(
                                  mainAxisSize: MainAxisSize.min,
                                  children: [
                                    Text('REMOTE / VAULT',
                                        style: mono.copyWith(fontSize: 14, fontWeight: FontWeight.bold, letterSpacing: 4)),
                                    const SizedBox(width: 10),
                                    Container(
                                      padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 2),
                                      decoration: BoxDecoration(
                                        color: accent.withValues(alpha: 0.1),
                                        border: Border.all(color: accent.withValues(alpha: 0.5)),
                                        borderRadius: BorderRadius.circular(20),
                                      ),
                                      child: Text('UNLOCKED', style: label.copyWith(fontSize: 8, color: accent)),
                                    ),
                                  ],
                                ),
                                const SizedBox(height: 4),
                                Text('${_device.toUpperCase()}  ·  SESSION ACTIVE', style: label.copyWith(color: faint)),
                              ],
                            ),
                          ],
                        ),
                        Row(
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            Container(
                              padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
                              decoration: BoxDecoration(color: panel, border: Border.all(color: const Color(0xFF16202E))),
                              child: Row(
                                mainAxisSize: MainAxisSize.min,
                                children: [
                                  Icon(Icons.monitor_heart_outlined, size: 14, color: _left <= 60 ? danger : accent),
                                  const SizedBox(width: 8),
                                  Text('AUTO-LOCK', style: label.copyWith(color: muted)),
                                  const SizedBox(width: 8),
                                  Text(clock, style: label.copyWith(fontSize: 11, color: _left <= 60 ? danger : accent)),
                                ],
                              ),
                            ),
                            const SizedBox(width: 12),
                            TextButton.icon(
                              onPressed: widget.onLock,
                              icon: const Icon(Icons.lock_outline, size: 16),
                              label: const Text('LOCK VAULT', style: TextStyle(letterSpacing: 1.6)),
                              style: TextButton.styleFrom(foregroundColor: const Color(0xFF62748E)),
                            ),
                          ],
                        ),
                      ],
                    ),
                  ),
                  Expanded(
                    child: Center(
                      child: Text('PASSWORDS ARRIVE IN F2', style: label.copyWith(fontSize: 11, color: faint)),
                    ),
                  ),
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
