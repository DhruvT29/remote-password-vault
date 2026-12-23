import 'package:flutter/material.dart';
import 'package:mobile_scanner/mobile_scanner.dart';

import 'ui.dart';

/// The vault's own camera screen for linking codes (FEATURES 12). It reads the code from the live camera feed:
/// no photo is taken or saved. Returns the code's text, or null if closed.
Future<String?> scanLinkCode(BuildContext context) =>
    Navigator.of(context).push<String>(
      MaterialPageRoute(
        fullscreenDialog: true,
        builder: (_) => const _Scanner(),
      ),
    );

class _Scanner extends StatefulWidget {
  const _Scanner();

  @override
  State<_Scanner> createState() => _ScannerState();
}

class _ScannerState extends State<_Scanner> {
  final _camera = MobileScannerController(
    formats: const [BarcodeFormat.qrCode],
  );
  bool _done = false;

  @override
  void dispose() {
    _camera.dispose();
    super.dispose();
  }

  void _found(BarcodeCapture capture) {
    // Only this app's codes; any other QR code in view is ignored.
    final code = capture.barcodes
        .map((b) => b.rawValue)
        .whereType<String>()
        .where((v) => v.startsWith('rpv1 '))
        .firstOrNull;
    if (_done || code == null) return;
    _done = true;
    Navigator.pop(context, code);
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    backgroundColor: Colors.black,
    appBar: AppBar(
      backgroundColor: background,
      surfaceTintColor: Colors.transparent,
      foregroundColor: Colors.white,
      title: Text(
        'SCAN THE LINK CODE',
        style: mono.copyWith(fontSize: 14, letterSpacing: 1.6),
      ),
    ),
    body: Stack(
      fit: StackFit.expand,
      children: [
        MobileScanner(
          controller: _camera,
          onDetect: _found,
          errorBuilder: (context, error) => Center(
            child: Padding(
              padding: const EdgeInsets.all(24),
              child: Text(
                error.errorCode == MobileScannerErrorCode.permissionDenied
                    ? 'The camera is needed to scan the code. Allow it for this app in Android settings.'
                    : 'The camera could not start: ${error.errorDetails?.message ?? error.errorCode.name}',
                textAlign: TextAlign.center,
                style: const TextStyle(color: muted, height: 1.4),
              ),
            ),
          ),
        ),
        Center(
          child: Container(
            width: 260,
            height: 260,
            decoration: BoxDecoration(
              border: Border.all(color: accent, width: 2),
              borderRadius: BorderRadius.circular(12),
            ),
          ),
        ),
        Positioned(
          left: 24,
          right: 24,
          bottom: 48,
          child: Text(
            'POINT THE CAMERA AT THE CODE ON THE OTHER DEVICE',
            textAlign: TextAlign.center,
            style: label.copyWith(color: Colors.white),
          ),
        ),
      ],
    ),
  );
}
