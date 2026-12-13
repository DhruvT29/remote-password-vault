import 'package:file_picker/file_picker.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import 'ui.dart';
import 'vault_api.dart' as rpv;

// Change master password and import from vault.py (F10).

const _dialog = Color(0xFF050911);

/// Asks for the current and a new master password. Other devices ask for the new one at their next unlock.
Future<void> showChangePasswordDialog(BuildContext context) async {
  final changed = await showDialog<bool>(
    context: context,
    barrierDismissible: false,
    barrierColor: Colors.black.withValues(alpha: 0.75),
    builder: (_) => const _ChangePassword(),
  );
  if (changed == true && context.mounted) {
    toast(context, 'Master password changed. Other devices will ask for the new one at their next unlock.',
        duration: const Duration(seconds: 7));
  }
}

/// Imports vault.py's encrypted file (`.secure_vault.enc`) as uncategorised entries, skipping duplicates.
Future<void> showImportDialog(BuildContext context) async {
  final result = await showDialog<rpv.ImportResult>(
    context: context,
    barrierDismissible: false,
    barrierColor: Colors.black.withValues(alpha: 0.75),
    builder: (_) => const _Import(),
  );
  if (result != null && context.mounted) toast(context, '${result.imported} imported, ${result.skipped} skipped');
}

InputDecoration _decoration({String? hint, Widget? suffix}) => InputDecoration(
      isDense: true,
      hintText: hint,
      hintStyle: const TextStyle(color: faint, fontSize: 13),
      suffixIcon: suffix,
      contentPadding: const EdgeInsets.symmetric(horizontal: 12, vertical: 12),
      enabledBorder: OutlineInputBorder(borderRadius: BorderRadius.circular(8), borderSide: const BorderSide(color: line)),
      focusedBorder: OutlineInputBorder(borderRadius: BorderRadius.circular(8), borderSide: BorderSide(color: accent.withValues(alpha: 0.6))),
    );

/// A password field with its own show/hide eye.
class _PasswordField extends StatelessWidget {
  const _PasswordField(this.controller, {required this.hint, required this.show, required this.onEye, this.autofocus = false, this.onSubmitted});
  final TextEditingController controller;
  final String hint;
  final bool show, autofocus;
  final VoidCallback onEye;
  final VoidCallback? onSubmitted;

  @override
  Widget build(BuildContext context) => TextField(
        controller: controller,
        autofocus: autofocus,
        obscureText: !show,
        keyboardType: TextInputType.visiblePassword,
        autocorrect: false,
        enableSuggestions: false,
        autofillHints: null, // web autofill would offer to save the master password (see login.dart)
        onSubmitted: onSubmitted == null ? null : (_) => onSubmitted!(),
        style: const TextStyle(fontSize: 14),
        decoration: _decoration(
          hint: hint,
          suffix: IconButton(
            onPressed: onEye,
            tooltip: show ? 'Hide password' : 'Show password',
            icon: Icon(show ? Icons.visibility_off_outlined : Icons.visibility_outlined, size: 18),
            color: faint,
          ),
        ),
      );
}

/// The window around these dialogs (and Backup and Restore), in the style of the entry editor: label and title, body, status line, buttons.
class DialogFrame extends StatelessWidget {
  const DialogFrame({super.key, required this.tag, required this.title, required this.children, required this.status, required this.busy, required this.action, required this.onAction, this.cancel = 'CANCEL'});
  final String tag, title, action, cancel;
  final List<Widget> children;
  final ({String text, bool error})? status;
  final bool busy;
  final VoidCallback onAction;

  @override
  Widget build(BuildContext context) {
    final wide = MediaQuery.sizeOf(context).width >= 640;
    return Dialog(
      backgroundColor: _dialog,
      surfaceTintColor: Colors.transparent, // Material 3 would tint it with the accent
      shadowColor: accent.withValues(alpha: 0.6),
      elevation: 24,
      insetPadding: EdgeInsets.all(wide ? 40 : 12),
      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(4), side: BorderSide(color: accent.withValues(alpha: 0.3))),
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 480),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(24, 22, 12, 18),
              child: Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
                Expanded(
                  child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                    Text(tag, style: label.copyWith(color: accent, fontWeight: FontWeight.w600)),
                    const SizedBox(height: 8),
                    Text(title, style: mono.copyWith(fontSize: 18, fontWeight: FontWeight.bold)),
                  ]),
                ),
                IconButton(
                  onPressed: busy ? null : () => Navigator.of(context).pop(),
                  icon: const Icon(Icons.close, size: 18),
                  color: accent,
                  tooltip: 'Close',
                ),
              ]),
            ),
            const Divider(color: line, height: 1),
            Flexible(
              child: SingleChildScrollView(
                padding: const EdgeInsets.all(24),
                child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: children),
              ),
            ),
            const Divider(color: line, height: 1),
            // Messages show inside the window: toasts would sit behind its backdrop.
            if (status != null)
              Padding(
                padding: const EdgeInsets.fromLTRB(24, 12, 24, 0),
                child: Text(status!.text.toUpperCase(),
                    style: mono.copyWith(fontSize: 11, letterSpacing: 1.2, color: status!.error ? danger : accent)),
              ),
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 10, 24, 12),
              child: Row(children: [
                const Spacer(),
                TextButton(
                  onPressed: busy ? null : () => Navigator.of(context).pop(),
                  style: TextButton.styleFrom(foregroundColor: muted),
                  child: Text(cancel, style: const TextStyle(letterSpacing: 1.4)),
                ),
                const SizedBox(width: 8),
                FilledButton(
                  onPressed: busy ? null : onAction,
                  style: FilledButton.styleFrom(
                    backgroundColor: accent,
                    foregroundColor: background,
                    padding: const EdgeInsets.symmetric(horizontal: 18, vertical: 14),
                    shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(6)),
                  ),
                  child: Text(action, style: const TextStyle(letterSpacing: 1.4, fontWeight: FontWeight.bold)),
                ),
              ]),
            ),
          ],
        ),
      ),
    );
  }
}

class _ChangePassword extends StatefulWidget {
  const _ChangePassword();

  @override
  State<_ChangePassword> createState() => _ChangePasswordState();
}

class _ChangePasswordState extends State<_ChangePassword> {
  final _current = TextEditingController(), _new = TextEditingController(), _confirm = TextEditingController();
  bool _show = false, _busy = false;
  ({String text, bool error})? _status;

  @override
  void dispose() {
    for (final c in [_current, _new, _confirm]) {
      c.clear();
      c.dispose();
    }
    super.dispose();
  }

  Future<void> _save() async {
    if (_busy) return;
    final min = rpv.minPasswordChars();
    // runes, to count characters the way the Rust check does.
    final problem = _current.text.isEmpty
        ? 'Type your current master password'
        : _new.text.runes.length < min
            ? 'The new password needs at least $min characters'
            : _new.text != _confirm.text
                ? 'The new passwords do not match'
                : null;
    if (problem != null) return setState(() => _status = (text: problem, error: true));
    setState(() {
      _busy = true;
      _status = (text: 'Changing the master password…', error: false);
    });
    try {
      await rpv.changeMasterPassword(current: _current.text, newPassword: _new.text);
      if (mounted) Navigator.of(context).pop(true);
    } catch (e) {
      if (mounted) {
        setState(() {
          _busy = false;
          _status = (text: errorText(e), error: true);
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    void eye() => setState(() => _show = !_show);
    return DialogFrame(
      tag: 'SECURITY',
      title: 'Change master password',
      status: _status,
      busy: _busy,
      action: 'CHANGE',
      onAction: _save,
      children: [
        Text('CURRENT PASSWORD', style: label),
        const SizedBox(height: 8),
        _PasswordField(_current, hint: 'Current master password', show: _show, onEye: eye, autofocus: MediaQuery.sizeOf(context).width >= 640),
        const SizedBox(height: 16),
        Text('NEW PASSWORD', style: label),
        const SizedBox(height: 8),
        _PasswordField(_new, hint: 'At least ${rpv.minPasswordChars()} characters', show: _show, onEye: eye),
        const SizedBox(height: 16),
        Text('CONFIRM NEW PASSWORD', style: label),
        const SizedBox(height: 8),
        _PasswordField(_confirm, hint: 'Type it again', show: _show, onEye: eye, onSubmitted: _save),
        const SizedBox(height: 16),
        Text('Your other devices will ask for the new password at their next unlock.', style: const TextStyle(fontSize: 12, color: muted)),
      ],
    );
  }
}

class _Import extends StatefulWidget {
  const _Import();

  @override
  State<_Import> createState() => _ImportState();
}

class _ImportState extends State<_Import> {
  final _password = TextEditingController();
  PlatformFile? _file;
  bool _show = false, _busy = false;
  ({String text, bool error})? _status;

  @override
  void dispose() {
    _password.clear();
    _password.dispose();
    super.dispose();
  }

  Future<void> _choose() async {
    try {
      final file = await FilePicker.pickFile(); // any extension: vault.py's file is .secure_vault.enc
      if (file != null && mounted) {
        setState(() {
          _file = file;
          _status = null;
        });
      }
    } catch (e) {
      if (mounted) setState(() => _status = (text: errorText(e), error: true));
    }
  }

  Future<void> _import() async {
    if (_busy) return;
    // shortcut: the web preview has no file paths, so it needs no file and imports pretend sample entries; native always needs one.
    final path = _file?.path;
    if (path == null && !kIsWeb) return setState(() => _status = (text: 'Choose vault.py\'s file first', error: true));
    if (_password.text.isEmpty) return setState(() => _status = (text: 'Type vault.py\'s master password', error: true));
    setState(() {
      _busy = true;
      _status = (text: 'Importing…', error: false);
    });
    try {
      final result = await rpv.importVaultPy(path: path ?? '', password: _password.text);
      notifyVaultChanged();
      if (mounted) Navigator.of(context).pop(result);
    } catch (e) {
      if (mounted) {
        setState(() {
          _busy = false;
          _status = (text: errorText(e), error: true);
        });
      }
    } finally {
      await FilePicker.clearTemporaryFiles(); // Android copied the file into the app cache; no-op elsewhere
    }
  }

  @override
  Widget build(BuildContext context) => DialogFrame(
        tag: 'FROM VAULT.PY',
        title: 'Import passwords',
        status: _status,
        busy: _busy,
        action: 'IMPORT',
        onAction: _import,
        children: [
          const Text(
            "Imports vault.py's encrypted file. The entries arrive uncategorised, and ones you already have are skipped, so it is safe to run twice. The file itself is not changed.",
            style: TextStyle(fontSize: 12, color: muted),
          ),
          const SizedBox(height: 18),
          Text('VAULT.PY FILE', style: label),
          const SizedBox(height: 8),
          Row(children: [
            OutlinedButton.icon(
              onPressed: _busy ? null : _choose,
              icon: const Icon(Icons.folder_open_outlined, size: 16),
              label: const Text('CHOOSE FILE', style: TextStyle(letterSpacing: 1.4)),
              style: OutlinedButton.styleFrom(
                foregroundColor: accent,
                side: BorderSide(color: accent.withValues(alpha: 0.4)),
                padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 14),
                shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(6)),
              ),
            ),
            const SizedBox(width: 12),
            Expanded(
              child: Text(_file?.name ?? 'No file chosen',
                  style: mono.copyWith(fontSize: 12, color: _file == null ? faint : Colors.white), overflow: TextOverflow.ellipsis),
            ),
          ]),
          const SizedBox(height: 16),
          Text("VAULT.PY'S MASTER PASSWORD", style: label),
          const SizedBox(height: 8),
          _PasswordField(_password,
              hint: 'Its password, not this vault\'s', show: _show, onEye: () => setState(() => _show = !_show), onSubmitted: _import),
        ],
      );
}
