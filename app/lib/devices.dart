import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:qr_flutter/qr_flutter.dart';

import 'ui.dart';
import 'vault_api.dart' as rpv;

const dialogBg = Color(0xFF050911);
const cardBg = Color(0xFF08101A);
const _codeSeconds = 120; // how long a linking code works (TECH-PLAN 8)

// shortcut: scanning needs the in-app camera (FEATURES 27), a native Android plugin added at the Android build step.
// Until then Windows shows its code, and Android shows a disabled SCAN button (plus a paste field in debug builds).
bool get _android => !kIsWeb && defaultTargetPlatform == TargetPlatform.android;

/// Devices (F7): the linked devices, renaming this one, and linking a new device by QR code (FEATURES 10, 12, 29).
class DevicesPage extends StatefulWidget {
  const DevicesPage({super.key});

  @override
  State<DevicesPage> createState() => DevicesPageState();
}

class DevicesPageState extends State<DevicesPage> {
  List<rpv.DeviceCard> _devices = [];
  bool _loaded = false, _renaming = false, _busy = false;
  String? _error;
  final _name = TextEditingController();
  final _nameFocus = FocusNode();

  @override
  void initState() {
    super.initState();
    _load();
  }

  @override
  void dispose() {
    _name.dispose();
    _nameFocus.dispose();
    super.dispose();
  }

  Future<void> _load() async {
    try {
      final devices = await rpv.devices();
      if (!mounted) return;
      setState(() {
        _devices = devices;
        _loaded = true;
      });
    } catch (_) {
      // Locked meanwhile: Home is already taking us back to the login.
    }
  }

  void _startRename(String current) => setState(() {
        _renaming = true;
        _error = null;
        _name.text = current;
      });

  Future<void> _saveRename() async {
    if (_busy) return;
    setState(() => _busy = true);
    try {
      await rpv.renameThisDevice(name: _name.text);
      if (!mounted) return;
      setState(() => _renaming = false);
      toast(context, 'Device renamed');
      notifyVaultChanged(); // Home's header shows this name
    } catch (e) {
      if (mounted) setState(() => _error = errorText(e));
      if (mounted) _nameFocus.requestFocus(); // Enter had closed the keyboard focus; let them fix the name
    }
    if (mounted) setState(() => _busy = false);
    _load();
  }

  Future<void> _link({required bool scan}) async {
    final message = await showDialog<String>(
      context: context,
      barrierDismissible: false,
      barrierColor: Colors.black.withValues(alpha: 0.75),
      builder: (_) => _LinkSend(scan: scan),
    );
    if (message != null && mounted) toast(context, message);
    _load();
  }

  @override
  Widget build(BuildContext context) {
    if (!_loaded) return const SizedBox();
    return LayoutBuilder(builder: (context, box) {
      final wide = box.maxWidth >= 640;
      final heading = Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text('YOUR DEVICES', style: label.copyWith(color: accent.withValues(alpha: 0.7))),
          const SizedBox(height: 6),
          Text('Linked devices', style: mono.copyWith(fontSize: 22, fontWeight: FontWeight.bold)),
        ],
      );
      final buttons = Wrap(spacing: 10, runSpacing: 10, children: [
        FilledButton.icon(
          onPressed: () => _link(scan: false),
          icon: const Icon(Icons.qr_code_2, size: 18),
          label: const Text('LINK A DEVICE', style: TextStyle(letterSpacing: 1.4)),
          style: FilledButton.styleFrom(
            backgroundColor: accent,
            foregroundColor: background,
            padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 14),
            shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(6)),
          ),
        ),
        if (_android)
          OutlinedButton.icon(
            onPressed: () => _link(scan: true),
            icon: const Icon(Icons.qr_code_scanner, size: 18),
            label: const Text("SCAN A NEW DEVICE'S CODE", style: TextStyle(letterSpacing: 1.4)),
            style: OutlinedButton.styleFrom(
              foregroundColor: accent,
              side: BorderSide(color: accent.withValues(alpha: 0.4)),
              padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 14),
              shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(6)),
            ),
          ),
      ]);
      return Align(
        alignment: Alignment.topCenter,
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 760),
          child: ListView(
            padding: EdgeInsets.all(wide ? 24 : 16),
            children: [
              if (wide)
                Row(crossAxisAlignment: CrossAxisAlignment.end, children: [Expanded(child: heading), buttons])
              else ...[heading, const SizedBox(height: 14), buttons],
              const SizedBox(height: 22),
              for (final d in _devices) _row(d),
              const SizedBox(height: 8),
              Text('EVERY LINKED DEVICE HOLDS THE FULL VAULT, EVEN OFFLINE', style: label),
            ],
          ),
        ),
      );
    });
  }

  Widget _row(rpv.DeviceCard d) {
    final editing = _renaming && d.thisDevice;
    return Padding(
      padding: const EdgeInsets.only(bottom: 10),
      child: Container(
        constraints: const BoxConstraints(minHeight: 52),
        alignment: Alignment.center,
        padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 6),
        decoration: BoxDecoration(color: cardBg, borderRadius: BorderRadius.circular(12), border: Border.all(color: line)),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Row(children: [
              Icon(Icons.devices_outlined, size: 20, color: d.thisDevice ? accent : muted),
              const SizedBox(width: 14),
              if (editing) ...[
                Expanded(
                  child: TextField(
                    controller: _name,
                    focusNode: _nameFocus,
                    autofocus: true,
                    autocorrect: false,
                    autofillHints: null,
                    onSubmitted: (_) => _saveRename(),
                    style: const TextStyle(fontSize: 14),
                    decoration: panelDecoration('Device name'),
                  ),
                ),
                IconButton(onPressed: _busy ? null : _saveRename, icon: const Icon(Icons.check, size: 18), color: accent, tooltip: 'Save'),
                IconButton(
                  onPressed: _busy ? null : () => setState(() => _renaming = false),
                  icon: const Icon(Icons.close, size: 18),
                  color: muted,
                  tooltip: 'Cancel',
                ),
              ] else ...[
                Expanded(
                  child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                    Text(d.name, style: mono.copyWith(fontSize: 15, fontWeight: FontWeight.bold), overflow: TextOverflow.ellipsis),
                    const SizedBox(height: 3),
                    Text(
                      d.lastSynced == null ? 'NEVER SYNCED' : 'SYNCED ${formatDate(d.lastSynced!.toInt()).toUpperCase()}',
                      style: label,
                    ),
                  ]),
                ),
                if (d.thisDevice) ...[
                  const SizedBox(width: 10),
                  const Pill('This device', accent),
                  IconButton(
                    onPressed: () => _startRename(d.name),
                    icon: const Icon(Icons.edit_outlined, size: 16),
                    color: muted,
                    tooltip: 'Rename this device',
                  ),
                ],
              ],
            ]),
            if (editing && _error != null)
              Padding(
                padding: const EdgeInsets.only(top: 8, left: 34),
                child: Text(_error!.toUpperCase(), style: mono.copyWith(fontSize: 11, letterSpacing: 1.2, color: danger)),
              ),
          ],
        ),
      ),
    );
  }
}

InputDecoration panelDecoration(String hint) => InputDecoration(
      isDense: true,
      hintText: hint,
      hintStyle: const TextStyle(color: faint, fontSize: 13),
      contentPadding: const EdgeInsets.symmetric(horizontal: 12, vertical: 12),
      enabledBorder: OutlineInputBorder(borderRadius: BorderRadius.circular(8), borderSide: const BorderSide(color: line)),
      focusedBorder: OutlineInputBorder(borderRadius: BorderRadius.circular(8), borderSide: BorderSide(color: accent.withValues(alpha: 0.6))),
    );

/// The window both linking dialogs share (same look as the entry editor's).
class PanelFrame extends StatelessWidget {
  const PanelFrame({super.key, required this.kicker, required this.title, required this.child, required this.actions, this.status, this.onClose, this.width = 460});
  final String kicker, title;
  final double width;
  final Widget child;
  final List<Widget> actions;
  final String? status;
  final VoidCallback? onClose;

  @override
  Widget build(BuildContext context) => Dialog(
        backgroundColor: dialogBg,
        surfaceTintColor: Colors.transparent, // Material 3 would tint it with the accent
        shadowColor: accent.withValues(alpha: 0.6),
        elevation: 24,
        insetPadding: EdgeInsets.all(MediaQuery.sizeOf(context).width >= 640 ? 40 : 12),
        shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(4), side: BorderSide(color: accent.withValues(alpha: 0.3))),
        child: ConstrainedBox(
          constraints: BoxConstraints(maxWidth: width),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Padding(
                padding: const EdgeInsets.fromLTRB(24, 22, 12, 18),
                child: Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
                  Expanded(
                    child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                      Text(kicker, style: label.copyWith(color: accent, fontWeight: FontWeight.w600)),
                      const SizedBox(height: 8),
                      Text(title, style: mono.copyWith(fontSize: 18, fontWeight: FontWeight.bold)),
                    ]),
                  ),
                  if (onClose != null) IconButton(onPressed: onClose, icon: const Icon(Icons.close, size: 18), color: muted, tooltip: 'Close'),
                ]),
              ),
              const Divider(color: line, height: 1),
              Flexible(child: SingleChildScrollView(padding: const EdgeInsets.all(24), child: child)),
              const Divider(color: line, height: 1),
              if (status != null)
                Padding(
                  padding: const EdgeInsets.fromLTRB(24, 12, 24, 0),
                  child: Text(status!.toUpperCase(), style: mono.copyWith(fontSize: 11, letterSpacing: 1.2, color: danger)),
                ),
              Padding(
                padding: const EdgeInsets.fromLTRB(16, 14, 24, 14),
                child: Row(mainAxisAlignment: MainAxisAlignment.end, children: [
                  for (final (i, a) in actions.indexed) ...[if (i > 0) const SizedBox(width: 12), a],
                ]),
              ),
            ],
          ),
        ),
      );
}

Widget panelCancelButton(String text, VoidCallback? onPressed) => TextButton(
      onPressed: onPressed,
      style: TextButton.styleFrom(foregroundColor: muted),
      child: Text(text, style: const TextStyle(letterSpacing: 1.4)),
    );

Widget panelPrimaryButton(String text, IconData icon, VoidCallback? onPressed) => FilledButton.icon(
      onPressed: onPressed,
      icon: Icon(icon, size: 16),
      label: Text(text, style: const TextStyle(letterSpacing: 1.4)),
      style: FilledButton.styleFrom(
        backgroundColor: accent,
        foregroundColor: background,
        shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(6)),
      ),
    );

/// A name that came from another device: no control characters or newlines, at most 40 characters.
String _shown(String name) {
  final clean = name.replaceAll(RegExp(r'[\u0000-\u001F\u007F-\u009F\u2028\u2029]'), ' ').trim();
  final chars = clean.characters;
  return chars.length > 40 ? '${chars.take(40)}…' : clean;
}

Widget _message(String text, {bool spinner = false}) => Padding(
      padding: const EdgeInsets.symmetric(vertical: 12),
      child: Row(mainAxisAlignment: MainAxisAlignment.center, children: [
        if (spinner) ...[
          const SizedBox(width: 16, height: 16, child: CircularProgressIndicator(strokeWidth: 2, color: accent)),
          const SizedBox(width: 12),
        ],
        Flexible(child: Text(text.toUpperCase(), textAlign: TextAlign.center, style: mono.copyWith(fontSize: 11, letterSpacing: 1.4, color: muted))),
      ]),
    );

/// The two minutes a code works, ticking once a second.
class _Countdown {
  _Countdown(this._changed);
  final VoidCallback _changed;
  Timer? _timer;
  int left = _codeSeconds;

  void start(VoidCallback onExpired) {
    final end = DateTime.now().add(const Duration(seconds: _codeSeconds));
    left = _codeSeconds;
    _timer?.cancel();
    _timer = Timer.periodic(const Duration(seconds: 1), (t) {
      left = (end.difference(DateTime.now()).inMilliseconds / 1000).ceil();
      if (left <= 0) {
        left = 0;
        t.cancel();
        onExpired();
      }
      _changed();
    });
  }

  void stop() => _timer?.cancel();

  String get text => '${left ~/ 60}:${'${left % 60}'.padLeft(2, '0')}';
}

/// The QR code: dark modules on a light tile with a quiet zone of 4+ modules (scanners reject light-on-dark
/// codes), big enough to scan from a phone, with its countdown.
class _CodeView extends StatelessWidget {
  const _CodeView({required this.qr, required this.time, required this.note});
  final String qr, time, note;

  @override
  Widget build(BuildContext context) => Column(children: [
        LayoutBuilder(
          builder: (_, box) {
            final tile = box.maxWidth.clamp(0, 260).toDouble();
            return Container(
              width: tile,
              padding: const EdgeInsets.all(26), // about 5 modules for a code of this size
              decoration: BoxDecoration(color: Colors.white, borderRadius: BorderRadius.circular(8)),
              child: QrImageView(
                data: qr,
                size: tile - 52,
                padding: EdgeInsets.zero,
                backgroundColor: Colors.white,
                eyeStyle: const QrEyeStyle(eyeShape: QrEyeShape.square, color: Colors.black),
                dataModuleStyle: const QrDataModuleStyle(dataModuleShape: QrDataModuleShape.square, color: Colors.black),
              ),
            );
          },
        ),
        const SizedBox(height: 16),
        Text(time, style: mono.copyWith(fontSize: 26, color: accent, fontWeight: FontWeight.w300, letterSpacing: 2)),
        const SizedBox(height: 4),
        Text('CODE EXPIRES', style: label),
        const SizedBox(height: 14),
        _message(note, spinner: true),
      ]);
}

/// A linked device sends its vault to a new one (FEATURES 12): it shows a code and waits, or (Android, `scan`)
/// scans the code of a new device that has no camera. Either way the user must allow it before anything is sent.
class _LinkSend extends StatefulWidget {
  const _LinkSend({required this.scan});
  final bool scan;

  @override
  State<_LinkSend> createState() => _LinkSendState();
}

class _LinkSendState extends State<_LinkSend> {
  late final _countdown = _Countdown(() {
    if (mounted) setState(() {});
  });
  final _paste = TextEditingController();
  String? _qr, _asking, _status;
  bool _busy = false, _sending = false, _expired = false, _closed = false;
  Completer<bool>? _decision;

  @override
  void initState() {
    super.initState();
    if (!widget.scan) _showCode();
  }

  // Closing (also when auto-lock throws the dialog away) ends the wait and declines anything being asked.
  @override
  void dispose() {
    _closed = true;
    _countdown.stop();
    rpv.linkCancel();
    if (_decision?.isCompleted == false) _decision!.complete(false);
    _paste.dispose();
    super.dispose();
  }

  Future<void> _showCode() async {
    setState(() {
      _status = null;
      _qr = null;
      _busy = true;
      _expired = false;
    });
    try {
      final qr = await rpv.linkShowCode();
      if (_closed) return rpv.linkCancel();
      _countdown.start(() {
        if (_asking != null || _sending) return;
        _expired = true;
        rpv.linkCancel();
        setState(() {
          _qr = null;
          _busy = false;
          _status = 'the code expired';
        });
      });
      setState(() => _qr = qr);
      _finish(rpv.linkWaitAndSend(confirm: _confirm));
    } catch (e) {
      if (mounted) _fail(e);
    }
  }

  void _scanPasted() {
    setState(() {
      _status = null;
      _busy = true;
    });
    _finish(rpv.linkScanAndSend(qr: _paste.text.trim(), confirm: _confirm));
  }

  Future<bool> _confirm(String name) {
    if (_closed) return Future.value(false);
    _countdown.stop();
    final c = _decision = Completer<bool>();
    setState(() {
      _asking = name;
      _qr = null;
      _status = null;
    });
    return c.future;
  }

  void _answer(bool allow) {
    _decision?.complete(allow);
    setState(() {
      _asking = null;
      _sending = allow;
    });
  }

  Future<void> _finish(Future<String> link) async {
    try {
      final name = await link;
      if (mounted) Navigator.pop(context, 'Linked $name');
    } catch (e) {
      if (!_closed && !_expired) _fail(e);
    }
  }

  void _fail(Object e) {
    _countdown.stop();
    setState(() {
      _qr = null;
      _asking = null;
      _sending = false;
      _busy = false;
      _status = errorText(e);
    });
  }

  @override
  Widget build(BuildContext context) {
    final asking = _asking;
    final Widget body;
    if (asking != null) {
      body = Column(children: [
        Text('LINK THIS DEVICE?', style: label),
        const SizedBox(height: 10),
        Text(_shown(asking), maxLines: 1, overflow: TextOverflow.ellipsis, style: mono.copyWith(fontSize: 18, fontWeight: FontWeight.bold, color: accent)),
        _message('It gets a full copy of this vault.'),
      ]);
    } else if (_sending) {
      body = _message('Sending the vault', spinner: true);
    } else if (_qr != null) {
      body = _CodeView(qr: _qr!, time: _countdown.text, note: 'Waiting for the new device');
    } else if (_busy) {
      body = _message(widget.scan ? 'Connecting' : 'Making a code', spinner: true);
    } else if (widget.scan) {
      body = _scanView();
    } else {
      body = _message('No device was linked');
    }
    return PanelFrame(
      kicker: 'LINK A DEVICE',
      title: asking != null
          ? 'Allow this device?'
          : widget.scan
              ? "Scan the new device's code"
              : 'Scan this on the new device',
      onClose: asking == null && !_sending ? () => Navigator.pop(context) : null,
      status: _status,
      actions: [
        if (asking != null) ...[
          panelCancelButton('DECLINE', () => _answer(false)),
          panelPrimaryButton('ALLOW', Icons.check, () => _answer(true)),
        ] else ...[
          if (!_sending) panelCancelButton('CANCEL', () => Navigator.pop(context)),
          if (!widget.scan && _qr == null && !_busy) panelPrimaryButton('SHOW A NEW CODE', Icons.qr_code_2, _showCode),
        ],
      ],
      child: body,
    );
  }

  Widget _scanView() => Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        // shortcut: until the in-app camera (FEATURES 27) this button stays disabled.
        OutlinedButton.icon(
          onPressed: null,
          icon: const Icon(Icons.qr_code_scanner, size: 18),
          label: const Text('SCAN', style: TextStyle(letterSpacing: 1.4)),
        ),
        const SizedBox(height: 10),
        Text('THE IN-APP CAMERA COMES WITH THE ANDROID BUILD', textAlign: TextAlign.center, style: label),
        // shortcut: until the in-app camera (FEATURES 27), debug builds take the code as pasted text.
        if (kDebugMode) ...[
          const SizedBox(height: 18),
          TextField(controller: _paste, autocorrect: false, autofillHints: null, decoration: panelDecoration('Paste the code (debug)')),
          const SizedBox(height: 10),
          panelPrimaryButton('LINK', Icons.link, _scanPasted),
        ],
      ]);
}

/// First setup: link this new device to an existing vault (FEATURES 12). Asks the device name and the existing
/// vault's master password, then shows this device's code (Windows) or scans a linked device's (Android).
/// Returns true once the vault is copied and open.
Future<bool> showLinkToExistingVault(BuildContext context, String dir) async =>
    await showDialog<bool>(
      context: context,
      barrierDismissible: false,
      barrierColor: Colors.black.withValues(alpha: 0.75),
      builder: (_) => _LinkJoin(dir: dir),
    ) ??
    false;

class _LinkJoin extends StatefulWidget {
  const _LinkJoin({required this.dir});
  final String dir;

  @override
  State<_LinkJoin> createState() => _LinkJoinState();
}

class _LinkJoinState extends State<_LinkJoin> {
  late final _countdown = _Countdown(() {
    if (mounted) setState(() {});
  });
  final _name = TextEditingController(), _password = TextEditingController(), _paste = TextEditingController();
  String? _qr, _status;
  bool _busy = false, _expired = false, _closed = false;

  @override
  void dispose() {
    _closed = true;
    _countdown.stop();
    rpv.linkCancel();
    _name.dispose();
    _password.dispose();
    _paste.dispose();
    super.dispose();
  }

  bool _fieldsOk() {
    final ok = _name.text.trim().isNotEmpty && _password.text.isNotEmpty;
    if (!ok) setState(() => _status = 'enter this device\'s name and the master password');
    return ok;
  }

  Future<void> _showCode() async {
    if (!_fieldsOk()) return;
    setState(() {
      _status = null;
      _busy = true;
      _expired = false;
    });
    try {
      final qr = await rpv.linkNewShowCode();
      if (_closed) return rpv.linkCancel();
      _countdown.start(() {
        _expired = true;
        rpv.linkCancel();
        setState(() {
          _qr = null;
          _busy = false;
          _status = 'the code expired';
        });
      });
      setState(() => _qr = qr);
      _finish(rpv.linkNewReceive(dir: widget.dir, deviceName: _name.text, password: _password.text));
    } catch (e) {
      if (mounted) _fail(e);
    }
  }

  void _joinPasted() {
    if (!_fieldsOk()) return;
    setState(() {
      _status = null;
      _busy = true;
    });
    _finish(rpv.linkNewJoin(dir: widget.dir, qr: _paste.text.trim(), deviceName: _name.text, password: _password.text));
  }

  Future<void> _finish(Future<void> link) async {
    try {
      await link;
      if (mounted) Navigator.pop(context, true);
    } catch (e) {
      if (!_closed && !_expired) _fail(e);
    }
  }

  void _fail(Object e) {
    _countdown.stop();
    setState(() {
      _qr = null;
      _busy = false;
      _status = errorText(e);
    });
  }

  @override
  Widget build(BuildContext context) {
    final showing = _qr != null;
    return PanelFrame(
      kicker: 'FIRST SETUP',
      title: 'Link to an existing vault',
      onClose: () => Navigator.pop(context, false),
      status: _status,
      actions: [
        panelCancelButton('CANCEL', () => Navigator.pop(context, false)),
        if (!_android && !showing) panelPrimaryButton('SHOW LINK CODE', Icons.qr_code_2, _busy ? null : _showCode),
      ],
      child: showing
          ? _CodeView(qr: _qr!, time: _countdown.text, note: 'Scan this with a linked phone')
          : _busy
              ? _message('Linking', spinner: true)
              : _form(),
    );
  }

  Widget _form() => Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        Text('NAME OF THIS DEVICE', style: label.copyWith(color: muted)),
        const SizedBox(height: 8),
        TextField(controller: _name, autofocus: true, autocorrect: false, autofillHints: null, decoration: panelDecoration('e.g. Office PC')),
        const SizedBox(height: 16),
        Text("THE VAULT'S MASTER PASSWORD", style: label.copyWith(color: muted)),
        const SizedBox(height: 8),
        TextField(
          controller: _password,
          obscureText: true,
          autocorrect: false,
          enableSuggestions: false,
          autofillHints: null, // no password manager or autofill service may offer to save the master password
          keyboardType: TextInputType.visiblePassword,
          decoration: panelDecoration('Master password'),
          onSubmitted: (_) => _android ? null : _showCode(),
        ),
        if (_android) ...[
          const SizedBox(height: 20),
          // shortcut: until the in-app camera (FEATURES 27) this button stays disabled.
          const OutlinedButton(onPressed: null, child: Text('SCAN THE CODE ON A LINKED DEVICE', style: TextStyle(letterSpacing: 1.4))),
          const SizedBox(height: 10),
          Text('THE IN-APP CAMERA COMES WITH THE ANDROID BUILD', textAlign: TextAlign.center, style: label),
          // shortcut: until the in-app camera (FEATURES 27), debug builds take the code as pasted text.
          if (kDebugMode) ...[
            const SizedBox(height: 18),
            TextField(controller: _paste, autocorrect: false, autofillHints: null, decoration: panelDecoration('Paste the code (debug)')),
            const SizedBox(height: 10),
            panelPrimaryButton('LINK', Icons.link, _joinPasted),
          ],
        ] else ...[
          const SizedBox(height: 14),
          Text('THEN SCAN THE CODE THIS DEVICE SHOWS WITH A LINKED PHONE', style: label),
        ],
      ]);
}
