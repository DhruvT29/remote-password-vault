import 'dart:async';
import 'dart:ui';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'devices.dart';
import 'ui.dart';
import 'vault_api.dart' as rpv;

enum _Step { name, password, confirm }

/// Login and first setup (DESIGN.md): no box, no button. Type anywhere, Enter submits.
/// Each character pushes the two symbols apart: `<?> **** <?>`.
class Login extends StatefulWidget {
  const Login({super.key, required this.dir, required this.setup, required this.onUnlocked});
  final String dir;
  final bool setup;
  final VoidCallback onUnlocked;

  @override
  State<Login> createState() => _LoginState();
}

class _LoginState extends State<Login> with TickerProviderStateMixin {
  // A hidden text field, so the phone's keyboard can type into it too.
  final _input = TextEditingController();
  final _focus = FocusNode();
  late final _shake = AnimationController(vsync: this, duration: const Duration(milliseconds: 400));
  late final _pulse = AnimationController(vsync: this, duration: const Duration(milliseconds: 1200));
  late _Step _step = widget.setup ? _Step.name : _Step.password;
  String _name = '', _first = '';
  String? _error;
  Timer? _errorTimer;
  bool _busy = false;
  final _phone = defaultTargetPlatform == TargetPlatform.android;

  // vault.py's shake: 0, -10, 10, -6, 6, 0 px over 0.4 s.
  static final _shakeX = TweenSequence<double>([
    for (final (a, b) in [(0.0, -10.0), (-10.0, 10.0), (10.0, -6.0), (-6.0, 6.0), (6.0, 0.0)])
      TweenSequenceItem(tween: Tween(begin: a, end: b).chain(CurveTween(curve: Curves.ease)), weight: 1),
  ]);

  String get _prompt => switch (_step) {
        _Step.name => 'name this device',
        _Step.password when widget.setup => 'choose a master password, ${rpv.minPasswordChars()}+ characters',
        _Step.password => '',
        _Step.confirm => 'type the master password again',
      };

  Future<void> _submit() async {
    final text = _input.text;
    if (_busy || text.isEmpty) return;
    _input.clear();
    switch (_step) {
      case _Step.name:
        _name = text.trim();
        if (_name.isEmpty) return _fail('the device needs a name');
        setState(() => _step = _Step.password);
      case _Step.password when widget.setup:
        // runes, to count characters the way the Rust check does.
        if (text.runes.length < rpv.minPasswordChars()) return _fail('at least ${rpv.minPasswordChars()} characters');
        _first = text;
        setState(() => _step = _Step.confirm);
      case _Step.confirm:
        if (text != _first) {
          _first = '';
          setState(() => _step = _Step.password);
          return _fail('passwords do not match, try again');
        }
        await _open(rpv.createVault(dir: widget.dir, deviceName: _name, password: text));
      case _Step.password:
        await _open(rpv.unlock(dir: widget.dir, password: text));
    }
  }

  Future<void> _open(Future<void> call) async {
    setState(() => _busy = true);
    _pulse.repeat(reverse: true);
    try {
      // At least one slow pulse, so unlocking reads as work, not a flicker.
      await Future.wait([call, Future.delayed(const Duration(seconds: 1))]);
      widget.onUnlocked();
    } catch (e) {
      if (!mounted) return;
      _first = '';
      _pulse.animateTo(0, duration: const Duration(milliseconds: 300));
      setState(() {
        _busy = false;
        if (widget.setup) _step = _Step.name;
      });
      _fail(errorText(e));
    }
  }

  /// First setup: copy an existing vault from a linked device instead of making a new one (FEATURES 12).
  Future<void> _link() async {
    final linked = await showLinkToExistingVault(context, widget.dir);
    if (!mounted) return;
    if (linked) return _open(Future.value()); // the vault is already open in Rust; this is the unlock pulse
    if (!_phone) _focus.requestFocus();
  }

  void _fail(String message) {
    setState(() => _error = message);
    _shake.forward(from: 0);
    _errorTimer?.cancel();
    _errorTimer = Timer(const Duration(milliseconds: 2500), () {
      if (mounted) setState(() => _error = null);
    });
  }

  void _showKeyboard() {
    _focus.requestFocus();
    SystemChannels.textInput.invokeMethod('TextInput.show'); // reopens it if dismissed while focused
  }

  @override
  void dispose() {
    _errorTimer?.cancel();
    _input.dispose();
    _focus.dispose();
    _shake.dispose();
    _pulse.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final shown = _step == _Step.name ? _input.text : '*' * _input.text.characters.length;
    final message = _busy ? (widget.setup ? 'creating your vault' : 'unlocking') : (_error ?? _prompt);
    return Scaffold(
      body: GestureDetector(
        behavior: HitTestBehavior.opaque,
        // DESIGN.md: on the phone, double-tap anywhere opens the keyboard.
        onTap: _phone ? null : _focus.requestFocus,
        onDoubleTap: _phone ? _showKeyboard : null,
        child: SizedBox.expand(
          child: Stack(
          alignment: Alignment.center,
          children: [
            AnimatedBuilder(
              animation: _pulse,
              builder: (_, _) => _Glow(strength: 1 + 1.5 * Curves.easeInOut.transform(_pulse.value)),
            ),
            Opacity(
              opacity: 0,
              child: SizedBox(
                width: 1,
                height: 1,
                child: TextField(
                  controller: _input,
                  focusNode: _focus,
                  autofocus: !_phone,
                  obscureText: _step != _Step.name,
                  enableSuggestions: false,
                  autocorrect: false,
                  autofillHints: null, // no password manager or autofill service may offer to save the master password
                  keyboardType: _step == _Step.name ? TextInputType.text : TextInputType.visiblePassword,
                  showCursor: false,
                  enableInteractiveSelection: false,
                  inputFormatters: [TextInputFormatter.withFunction((old, typed) => _busy ? old : typed)],
                  onChanged: (_) => setState(() => _error = null),
                  onSubmitted: (_) => _submit(),
                  onEditingComplete: () {}, // keeps the keyboard open between steps
                ),
              ),
            ),
            AnimatedBuilder(
              animation: _shake,
              builder: (_, child) => Transform.translate(offset: Offset(_shakeX.transform(_shake.value), 0), child: child),
              child: Padding(
                padding: const EdgeInsets.symmetric(horizontal: 24),
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    FittedBox(
                      fit: BoxFit.scaleDown,
                      child: Text(
                        shown.isEmpty ? '<?> <?>' : '<?> $shown <?>',
                        style: mono.copyWith(fontSize: 20, fontWeight: FontWeight.w300, letterSpacing: 1.6, color: accent),
                      ),
                    ),
                    const SizedBox(height: 14),
                    AnimatedOpacity(
                      opacity: message.isEmpty ? 0 : 1,
                      duration: const Duration(milliseconds: 400),
                      child: Text(
                        message.isEmpty ? ' ' : message.toUpperCase(),
                        textAlign: TextAlign.center,
                        style: mono.copyWith(fontSize: 11, letterSpacing: 1.65, color: _error == null ? accent : danger),
                      ),
                    ),
                  ],
                ),
              ),
            ),
            if (widget.setup && _step == _Step.name && !_busy)
              Positioned(
                bottom: 32,
                child: TextButton(
                  onPressed: _link,
                  style: TextButton.styleFrom(foregroundColor: muted),
                  child: Text('LINK TO AN EXISTING VAULT', style: mono.copyWith(fontSize: 11, letterSpacing: 1.65)),
                ),
              ),
          ],
          ),
        ),
      ),
    );
  }
}

/// password_manager's lock-screen wash: a 36rem accent circle at 10%, blurred 120px.
class _Glow extends StatelessWidget {
  const _Glow({required this.strength});
  final double strength;

  @override
  Widget build(BuildContext context) => IgnorePointer(
        child: ImageFiltered(
          imageFilter: ImageFilter.blur(sigmaX: 120, sigmaY: 120, tileMode: TileMode.decal),
          child: Container(
            width: 576,
            height: 576,
            decoration: BoxDecoration(shape: BoxShape.circle, color: accent.withValues(alpha: 0.10 * strength)),
          ),
        ),
      );
}
