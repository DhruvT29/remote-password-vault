// Web preview only: in-memory stand-in for src/rust/api/devices.dart (see preview_vault.dart). Nothing is linked or saved.
import 'dart:async' show FutureOr;
import 'dart:math';

import 'package:flutter_rust_bridge/flutter_rust_bridge.dart' show AnyhowException;

import 'preview_vault.dart' as vault show createVault, deviceName;
import 'preview_sync.dart' as sync show lastSynced;
import 'preview_vault.dart' show previewOpen, previewSetDeviceName;
import 'src/rust/api/devices.dart' show DeviceCard;

export 'src/rust/api/devices.dart' show DeviceCard;

// Pretend devices, kept until the tab reloads. The first is this device.
List<DeviceCard>? _devices;
int _cancelled = 0; // linkCancel bumps it; a wait that began earlier ends

const _others = ['Office PC', 'Pixel phone'];
// A password the pretend linked device rejects, to preview the wrong-password message.
const _wrongPassword = 'wrong password!!';

List<DeviceCard> _list() => _devices ??= [
      DeviceCard(id: 'd1', name: vault.deviceName(), thisDevice: true),
      DeviceCard(id: 'd2', name: 'Pixel phone', thisDevice: false),
    ];

Future<List<DeviceCard>> devices() async => previewOpen(() => [
      for (final d in _list()) DeviceCard(id: d.id, name: d.name, thisDevice: d.thisDevice, lastSynced: sync.lastSynced(d.thisDevice)),
    ]..sort((a, b) => a.name.toLowerCase().compareTo(b.name.toLowerCase())));

Future<void> renameThisDevice({required String name}) async => previewOpen(() {
      final n = name.trim();
      if (n.isEmpty) throw AnyhowException('the device needs a name');
      final list = _list();
      if (list.any((d) => !d.thisDevice && d.name.toLowerCase() == n.toLowerCase())) {
        throw AnyhowException("another device is already called '$n'");
      }
      final i = list.indexWhere((d) => d.thisDevice);
      list[i] = DeviceCard(id: list[i].id, name: n, thisDevice: true);
      previewSetDeviceName(n);
    });

String _code(String role) {
  final r = Random.secure();
  return 'rpv1 $role 192.168.1.20:${49152 + r.nextInt(1000)} ${List.generate(64, (_) => r.nextInt(16).toRadixString(16)).join()}';
}

/// Waits about 3 seconds for "the other device", unless linkCancel comes first.
Future<void> _wait() async {
  final started = _cancelled;
  for (var i = 0; i < 30; i++) {
    await Future<void>.delayed(const Duration(milliseconds: 100));
    if (started != _cancelled) throw AnyhowException('no device connected in time');
  }
}

Future<String> linkShowCode() async => previewOpen(() => _code('s'));

Future<String> linkWaitAndSend({required FutureOr<bool> Function(String) confirm}) async {
  previewOpen(() {});
  await _wait();
  var name = 'Test tablet';
  for (var i = 2; _list().any((d) => d.name == name); i++) {
    name = 'Test tablet $i'; // so the preview can link again and again
  }
  return _allow(name, confirm);
}

Future<String> linkScanAndSend({required String qr, required FutureOr<bool> Function(String) confirm}) async {
  previewOpen(() {});
  if (!qr.startsWith('rpv1 r ')) throw AnyhowException("that isn't a vault linking code");
  return _allow('Test desktop', confirm);
}

Future<String> _allow(String name, FutureOr<bool> Function(String) confirm) async {
  if (_list().any((d) => d.name.toLowerCase() == name.toLowerCase())) throw AnyhowException('another device already has that name');
  final allowed = await confirm(name);
  previewOpen(() {}); // locked meanwhile
  if (!allowed) throw AnyhowException('linking was declined on the other device');
  _list().add(DeviceCard(id: 'd${_list().length + 1}', name: name, thisDevice: false));
  return name;
}

Future<String> linkNewShowCode() async => _code('r');

Future<void> linkNewReceive({required String dir, required String deviceName, required String password}) async {
  await _wait();
  await _join(dir, deviceName, password);
}

Future<void> linkNewJoin({required String dir, required String qr, required String deviceName, required String password}) async {
  if (!qr.startsWith('rpv1 s ')) throw AnyhowException("that isn't a vault linking code");
  await _join(dir, deviceName, password);
}

/// The new device ends up unlocked with a copy of the pretend vault, like after first setup.
Future<void> _join(String dir, String deviceName, String password) async {
  final name = deviceName.trim();
  if (name.isEmpty) throw AnyhowException('the device needs a name');
  if (_others.any((n) => n.toLowerCase() == name.toLowerCase())) throw AnyhowException('another device already has that name');
  if (password == _wrongPassword) throw AnyhowException('wrong password');
  await vault.createVault(dir: dir, deviceName: name, password: password);
  _devices = [
    DeviceCard(id: 'd1', name: name, thisDevice: true),
    for (final (i, n) in _others.indexed) DeviceCard(id: 'd${i + 2}', name: n, thisDevice: false),
  ];
}

void linkCancel() => _cancelled++;
