import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

import 'vault_api.dart' as rpv;

/// FEATURES: screenshots are blocked everywhere except the Images tab. Blocked windows show black
/// in captures (Windows) or can't be captured at all (Android, which also hides the app in recent apps).
Future<void> allowScreenCapture(bool allowed) async {
  if (kIsWeb) return;
  if (Platform.isWindows) return rpv.setScreenCaptureAllowed(allowed: allowed);
  if (Platform.isAndroid) await const MethodChannel('rpv/screen').invokeMethod('setSecure', !allowed);
}
