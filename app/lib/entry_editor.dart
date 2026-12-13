import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';

import 'clipboard.dart';
import 'ui.dart';
import 'vault_api.dart' as rpv;

/// Saves the open editor as a draft; set while an editor is open. Home calls it just before
/// auto-lock, and Android when the app goes to the background (FEATURES 25).
Future<void> Function()? saveOpenDraft;

const _dialog = Color(0xFF050911);
const _medium = Color(0xFFFFB800);

/// Adds an entry (no `id`) or shows and edits one (F3). `draft` refills fields saved at a lock.
/// Returns a message to show when something was saved or deleted, else null.
Future<String?> showEntryEditor(BuildContext context,
        {String? id, required List<rpv.CategoryCard> categories, Map<String, dynamic>? draft}) =>
    showDialog<String>(
      context: context,
      barrierDismissible: false,
      barrierColor: Colors.black.withValues(alpha: 0.75),
      builder: (_) => _EntryEditor(id: id, categories: categories, draft: draft),
    );

class _EntryEditor extends StatefulWidget {
  const _EntryEditor({this.id, required this.categories, this.draft});
  final String? id;
  final List<rpv.CategoryCard> categories;
  final Map<String, dynamic>? draft;

  @override
  State<_EntryEditor> createState() => _EntryEditorState();
}

class _EntryEditorState extends State<_EntryEditor> {
  final _name = TextEditingController(), _username = TextEditingController(), _url = TextEditingController();
  final _notes = TextEditingController(), _password = TextEditingController();
  String? _category;
  rpv.EntryDetails? _details;
  // Editing keeps the stored password in Rust until it's revealed, typed over, generated or restored.
  late bool _passwordLoaded = widget.id == null;
  bool _obscure = true, _symbols = true, _busy = false;
  double _length = 20;
  // Messages show inside the window: toasts would sit behind its backdrop.
  String? _note;
  Color _noteColour = accent;
  Timer? _noteTimer;

  bool get _editing => widget.id != null;

  @override
  void initState() {
    super.initState();
    saveOpenDraft = _saveDraft;
    _load();
  }

  Future<void> _load() async {
    if (_editing) {
      try {
        final d = await rpv.entryDetails(id: widget.id!);
        _details = d;
        _name.text = d.name;
        _username.text = d.username;
        _url.text = d.url;
        _notes.text = d.notes;
        _category = _known(d.category);
      } catch (e) {
        if (mounted) _say(errorText(e), error: true);
        return;
      }
    }
    final draft = widget.draft;
    if (draft != null) {
      _name.text = draft['name'] ?? '';
      _username.text = draft['username'] ?? '';
      _url.text = draft['url'] ?? '';
      _notes.text = draft['notes'] ?? '';
      _category = _known(draft['category']);
      if (draft['password'] case final String p) _setPassword(p);
    }
    if (mounted) setState(() {});
  }

  String? _known(String? category) => widget.categories.any((c) => c.id == category) ? category : null;

  void _setPassword(String p, {bool show = false}) {
    _password.text = p;
    _passwordLoaded = true;
    if (show) _obscure = false;
  }

  Map<String, dynamic> get _fields => {
        'id': widget.id,
        'name': _name.text,
        'username': _username.text,
        'url': _url.text,
        'notes': _notes.text,
        'category': _category,
        'password': _passwordLoaded ? _password.text : null,
      };

  Future<void> _saveDraft() => rpv.saveDraft(data: jsonEncode(_fields));

  rpv.EntryInput get _input => rpv.EntryInput(
        name: _name.text,
        username: _username.text,
        url: _url.text,
        notes: _notes.text,
        category: _category,
        password: _passwordLoaded ? _password.text : null,
      );

  Future<void> _save() async {
    if (_name.text.trim().isEmpty) return _say('Give it a name', error: true);
    if (_passwordLoaded && _password.text.isEmpty) return _say("The password can't be empty", error: true);
    await _run(() async {
      _editing ? await rpv.updateEntry(id: widget.id!, input: _input) : await rpv.addEntry(input: _input);
      _close(_editing ? 'Saved' : 'Password added');
    });
  }

  Future<void> _delete() => _run(() async {
        await rpv.trashEntry(id: widget.id!);
        _close('Moved to the trash');
      });

  Future<void> _run(Future<void> Function() action) async {
    setState(() => _busy = true);
    try {
      await action();
    } catch (e) {
      if (mounted) _say(errorText(e), error: true);
    }
    if (mounted) setState(() => _busy = false);
  }

  void _close([String? message]) => Navigator.of(context).pop(message);

  void _say(String text, {bool error = false}) {
    setState(() {
      _note = text;
      _noteColour = error ? danger : accent;
    });
    _noteTimer?.cancel();
    _noteTimer = Timer(const Duration(seconds: 4), () {
      if (mounted) setState(() => _note = null);
    });
  }

  Future<void> _reveal() async {
    if (_passwordLoaded) return setState(() => _obscure = !_obscure);
    try {
      final p = await rpv.revealPassword(id: widget.id!);
      setState(() => _setPassword(p, show: true));
    } catch (e) {
      if (mounted) _say(errorText(e), error: true);
    }
  }

  void _generate() {
    try {
      final p = rpv.generatePassword(length: _length.round(), symbols: _symbols);
      setState(() => _setPassword(p, show: true));
      _say('Strong password generated');
    } catch (e) {
      _say(errorText(e), error: true);
    }
  }

  Future<void> _restore(int index, rpv.Version v) async {
    try {
      final p = await rpv.versionPassword(id: widget.id!, index: index);
      setState(() {
        _name.text = v.name;
        _username.text = v.username;
        _url.text = v.url;
        _notes.text = v.notes;
        _category = _known(v.category);
        _setPassword(p);
      });
      if (mounted) _say('Version from ${formatDate(v.modified.toInt())} loaded · save to keep it');
    } catch (e) {
      if (mounted) _say(errorText(e), error: true);
    }
  }

  Future<void> _copy(Future<void> Function() copy, String done) async {
    try {
      await copy();
      if (mounted) _say(done);
    } catch (e) {
      if (mounted) _say(errorText(e), error: true);
    }
  }

  @override
  void dispose() {
    if (saveOpenDraft == _saveDraft) saveOpenDraft = null;
    _noteTimer?.cancel();
    for (final c in [_name, _username, _url, _notes, _password]) {
      c.dispose();
    }
    super.dispose();
  }

  /// zxcvbn score: the stored one until the password is loaded, then live.
  int? get _strength => !_passwordLoaded
      ? _details?.strength
      : _password.text.isEmpty
          ? null
          : rpv.passwordStrength(password: _password.text);

  @override
  Widget build(BuildContext context) {
    final wide = MediaQuery.sizeOf(context).width >= 640;
    final details = _details;
    return Dialog(
      backgroundColor: _dialog,
      surfaceTintColor: Colors.transparent, // Material 3 would tint it with the accent
      shadowColor: accent.withValues(alpha: 0.6), // Neon Vault's green glow around the window
      elevation: 24,
      insetPadding: EdgeInsets.all(wide ? 40 : 12),
      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(4), side: BorderSide(color: accent.withValues(alpha: 0.3))),
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 576),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(24, 22, 12, 18),
              child: Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(_editing ? 'PASSWORD DETAILS' : 'NEW ENCRYPTED RECORD',
                            style: label.copyWith(color: accent, fontWeight: FontWeight.w600)),
                        const SizedBox(height: 8),
                        Text(_editing ? (details?.name ?? '') : 'Add password',
                            style: mono.copyWith(fontSize: 18, fontWeight: FontWeight.bold), overflow: TextOverflow.ellipsis),
                      ],
                    ),
                  ),
                  IconButton(
                    onPressed: _busy ? null : _close,
                    icon: const Icon(Icons.close, size: 18),
                    color: _editing ? accent : muted,
                    tooltip: 'Close',
                  ),
                ],
              ),
            ),
            const Divider(color: line, height: 1),
            Flexible(
              child: _editing && details == null
                  ? const Padding(padding: EdgeInsets.all(48), child: Center(child: CircularProgressIndicator(color: accent)))
                  : SingleChildScrollView(
                      padding: const EdgeInsets.all(24),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        children: [
                          if (details != null) ...[
                            Wrap(spacing: 8, runSpacing: 8, children: [
                              _SmallButton(Icons.copy_outlined, 'COPY USERNAME',
                                  () => _copy(() => copyText(_username.text), 'Username copied')),
                              _SmallButton(Icons.copy_outlined, 'COPY PASSWORD',
                                  () => _copy(() => copyPassword(details.id), 'Password copied · clears in 3 minutes')),
                              if (details.url.isNotEmpty)
                                _SmallButton(Icons.open_in_new, 'OPEN',
                                    () => _copy(() => copyAndOpen(details.id, details.url), 'Password copied · website opened')),
                            ]),
                            const SizedBox(height: 22),
                          ],
                          _Field('NAME', required: true, child: _textField(_name, hint: 'e.g. GitHub', autofocus: !_editing)),
                          _pair(
                            wide,
                            _Field('USERNAME / EMAIL', child: _textField(_username, hint: 'you@domain.com')),
                            _Field('CATEGORY', child: _categoryPicker()),
                          ),
                          _Field('WEBSITE', optional: true, child: _textField(_url, hint: 'https://…', keyboard: TextInputType.url)),
                          _Field('PASSWORD', required: true, child: _passwordRow()),
                          _StrengthBar(_strength),
                          const SizedBox(height: 10),
                          _generatorOptions(),
                          const SizedBox(height: 18),
                          _Field('NOTES', optional: true, child: _textField(_notes, hint: 'Add a hint, recovery detail, or context…', lines: 4)),
                          if (details != null) ...[
                            Text(
                              'CREATED ${formatDate(details.created.toInt())}  ·  UPDATED ${formatDate(details.modified.toInt())}'
                                  .toUpperCase(),
                              style: label.copyWith(fontSize: 8, letterSpacing: 1.2),
                            ),
                            if (details.versions.isNotEmpty) _versions(details.versions),
                          ],
                        ],
                      ),
                    ),
            ),
            const Divider(color: line, height: 1),
            AnimatedSize(
              duration: const Duration(milliseconds: 200),
              child: _note == null
                  ? const SizedBox(width: double.infinity)
                  : Padding(
                      padding: const EdgeInsets.fromLTRB(24, 12, 24, 0),
                      child: Text(_note!.toUpperCase(), style: mono.copyWith(fontSize: 11, letterSpacing: 1.2, color: _noteColour)),
                    ),
            ),
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 14, 24, 14),
              child: Row(
                children: [
                  if (_editing)
                    TextButton.icon(
                      onPressed: _busy || details == null ? null : _delete,
                      icon: const Icon(Icons.delete_outline, size: 16),
                      label: const Text('DELETE', style: TextStyle(letterSpacing: 1.4)),
                      style: TextButton.styleFrom(foregroundColor: danger),
                    ),
                  const Spacer(),
                  TextButton(
                    onPressed: _busy ? null : _close,
                    style: TextButton.styleFrom(foregroundColor: muted),
                    child: const Text('CANCEL', style: TextStyle(letterSpacing: 1.4)),
                  ),
                  const SizedBox(width: 12),
                  FilledButton.icon(
                    onPressed: _busy || (_editing && details == null) ? null : _save,
                    icon: const Icon(Icons.check, size: 16),
                    label: Text(_editing ? 'SAVE' : 'SAVE PASSWORD', style: const TextStyle(letterSpacing: 1.4)),
                    style: FilledButton.styleFrom(
                      backgroundColor: accent,
                      foregroundColor: background,
                      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(6)),
                    ),
                  ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }

  Widget _pair(bool wide, Widget a, Widget b) => wide
      ? Row(crossAxisAlignment: CrossAxisAlignment.start, children: [Expanded(child: a), const SizedBox(width: 16), Expanded(child: b)])
      : Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [a, b]);

  Widget _textField(TextEditingController c,
          {String? hint, int lines = 1, TextInputType? keyboard, bool obscure = false, bool autofocus = false, Widget? suffix, ValueChanged<String>? onChanged}) =>
      TextField(
        controller: c,
        autofocus: autofocus,
        minLines: lines,
        maxLines: lines,
        obscureText: obscure,
        keyboardType: keyboard,
        autocorrect: false,
        enableSuggestions: !obscure,
        autofillHints: null,
        onChanged: onChanged,
        style: const TextStyle(fontSize: 14),
        decoration: _decoration(hint: hint, suffix: suffix),
      );

  Widget _passwordRow() => Row(
        children: [
          Expanded(
            child: _textField(
              _password,
              obscure: _obscure,
              keyboard: TextInputType.visiblePassword,
              hint: _passwordLoaded ? 'Your password' : '•••••••••••• (unchanged; the eye shows it)',
              // Typing before revealing replaces the stored password.
              onChanged: (_) => setState(() => _passwordLoaded = true),
              suffix: IconButton(
                onPressed: _reveal,
                tooltip: _obscure ? 'Show password' : 'Hide password',
                icon: Icon(_obscure ? Icons.visibility_outlined : Icons.visibility_off_outlined, size: 18),
                color: faint,
              ),
            ),
          ),
          const SizedBox(width: 8),
          Tooltip(
            message: 'Generate a password',
            child: Material(
              color: accent.withValues(alpha: 0.08),
              shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(8), side: BorderSide(color: accent.withValues(alpha: 0.3))),
              child: InkWell(
                onTap: _generate,
                borderRadius: BorderRadius.circular(8),
                child: const SizedBox(width: 42, height: 42, child: Icon(Icons.auto_awesome_outlined, size: 18, color: accent)),
              ),
            ),
          ),
        ],
      );

  // FEATURES 28: length and symbols.
  Widget _generatorOptions() => Row(
        children: [
          Text('LENGTH', style: label),
          Expanded(
            child: SliderTheme(
              data: SliderTheme.of(context).copyWith(
                trackHeight: 2,
                activeTrackColor: accent,
                inactiveTrackColor: line,
                thumbColor: accent,
                overlayColor: accent.withValues(alpha: 0.1),
                thumbShape: const RoundSliderThumbShape(enabledThumbRadius: 6),
              ),
              child: Slider(value: _length, min: 8, max: 64, divisions: 56, onChanged: (v) => setState(() => _length = v)),
            ),
          ),
          SizedBox(width: 26, child: Text('${_length.round()}', style: mono.copyWith(fontSize: 12, color: accent))),
          const SizedBox(width: 12),
          InkWell(
            onTap: () => setState(() => _symbols = !_symbols),
            borderRadius: BorderRadius.circular(4),
            child: Padding(
              padding: const EdgeInsets.all(4),
              child: Row(mainAxisSize: MainAxisSize.min, children: [
                Icon(_symbols ? Icons.check_box : Icons.check_box_outline_blank, size: 16, color: _symbols ? accent : faint),
                const SizedBox(width: 6),
                Text('SYMBOLS', style: label),
              ]),
            ),
          ),
        ],
      );

  Widget _categoryPicker() => DropdownButtonFormField<String?>(
        initialValue: _category,
        isExpanded: true,
        dropdownColor: panel,
        style: const TextStyle(fontSize: 14, color: Colors.white),
        iconEnabledColor: muted,
        decoration: _decoration(),
        items: [
          const DropdownMenuItem(value: null, child: Text('Uncategorised')),
          for (final c in widget.categories)
            DropdownMenuItem(
              value: c.id,
              child: Row(children: [
                Icon(Icons.circle, size: 9, color: colourOf(c.colour)),
                const SizedBox(width: 10),
                Expanded(child: Text(c.name, overflow: TextOverflow.ellipsis)),
              ]),
            ),
        ],
        onChanged: (v) => setState(() => _category = v),
      );

  // FEATURES 16: the last five versions; restoring one fills the form, saving keeps it.
  Widget _versions(List<rpv.Version> versions) => Padding(
        padding: const EdgeInsets.only(top: 22),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Text('OLDER VERSIONS', style: label),
            const SizedBox(height: 8),
            for (final (i, v) in versions.indexed)
              Container(
                margin: const EdgeInsets.only(bottom: 6),
                padding: const EdgeInsets.fromLTRB(12, 8, 4, 8),
                decoration: BoxDecoration(border: Border.all(color: line), borderRadius: BorderRadius.circular(6)),
                child: Row(
                  children: [
                    Expanded(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text(formatDate(v.modified.toInt()), style: mono.copyWith(fontSize: 11, color: muted)),
                          const SizedBox(height: 2),
                          Text(
                            [v.name, v.username, v.url].where((s) => s.isNotEmpty).join('  ·  '),
                            style: const TextStyle(fontSize: 12, color: faint),
                            overflow: TextOverflow.ellipsis,
                          ),
                        ],
                      ),
                    ),
                    TextButton(
                      onPressed: () => _restore(i, v),
                      style: TextButton.styleFrom(foregroundColor: accent),
                      child: const Text('RESTORE', style: TextStyle(fontSize: 12, letterSpacing: 1.2)),
                    ),
                  ],
                ),
              ),
          ],
        ),
      );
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

class _Field extends StatelessWidget {
  const _Field(this.title, {required this.child, this.required = false, this.optional = false});
  final String title;
  final Widget child;
  final bool required, optional;

  @override
  Widget build(BuildContext context) => Padding(
        padding: const EdgeInsets.only(bottom: 16),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Text.rich(
              TextSpan(children: [
                TextSpan(text: title, style: label.copyWith(color: muted)),
                if (required) TextSpan(text: '  *', style: label.copyWith(color: accent)),
                if (optional) TextSpan(text: '  OPTIONAL', style: label),
              ]),
            ),
            const SizedBox(height: 8),
            child,
          ],
        ),
      );
}

/// Neon Vault's strength meter: red, amber or green, with its word.
class _StrengthBar extends StatelessWidget {
  const _StrengthBar(this.score);
  final int? score;

  @override
  Widget build(BuildContext context) {
    final s = score;
    final (fill, colour, word) = switch (s) {
      null => (0.0, faint, ''),
      <= 1 => (1 / 3, danger, 'WEAK'),
      2 => (2 / 3, _medium, 'MEDIUM'),
      _ => (1.0, accent, 'STRONG'),
    };
    return Row(
      children: [
        Expanded(
          child: ClipRRect(
            borderRadius: BorderRadius.circular(2),
            child: LinearProgressIndicator(value: fill, minHeight: 4, backgroundColor: line, color: colour),
          ),
        ),
        SizedBox(width: 64, child: Text(word, textAlign: TextAlign.right, style: label.copyWith(color: colour))),
      ],
    );
  }
}

class _SmallButton extends StatelessWidget {
  const _SmallButton(this.icon, this.text, this.onPressed);
  final IconData icon;
  final String text;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) => OutlinedButton.icon(
        onPressed: onPressed,
        icon: Icon(icon, size: 14),
        label: Text(text, style: const TextStyle(fontSize: 12, letterSpacing: 1.2)),
        style: OutlinedButton.styleFrom(
          foregroundColor: accent,
          backgroundColor: accent.withValues(alpha: 0.04),
          side: BorderSide(color: accent.withValues(alpha: 0.3)),
          padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 10),
          shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(6)),
        ),
      );
}
