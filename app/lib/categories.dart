import 'dart:async';

import 'package:flutter/material.dart';

import 'ui.dart';
import 'vault_api.dart' as rpv;

const _dialog = Color(0xFF050911);

/// Neon Vault's 8 category colours (sampled from its screenshot).
const categoryColours = ['#00ff66', '#00e5ff', '#3d8bff', '#a855f7', '#ff2bd6', '#ff3366', '#ff8a00', '#ffe500'];

final _hex = RegExp(r'^#[0-9a-fA-F]{6}$');

/// The swatches and a custom hex field. `onPick` gets `#rrggbb`; a typed hex counts once it's complete,
/// or on Enter when `typedOnEnter` (a popover that closes on pick shouldn't close mid-typing).
class ColourPicker extends StatefulWidget {
  const ColourPicker({super.key, required this.value, required this.onPick, this.size = 30, this.typedOnEnter = false});
  final String value;
  final ValueChanged<String> onPick;
  final double size;
  final bool typedOnEnter;

  @override
  State<ColourPicker> createState() => _ColourPickerState();
}

class _ColourPickerState extends State<ColourPicker> {
  late final _typed = TextEditingController(text: widget.value.toUpperCase());

  @override
  void didUpdateWidget(ColourPicker old) {
    super.didUpdateWidget(old);
    if (old.value != widget.value && widget.value.toLowerCase() != _typed.text.toLowerCase()) {
      _typed.text = widget.value.toUpperCase();
    }
  }

  @override
  void dispose() {
    _typed.dispose();
    super.dispose();
  }

  bool get _isCustom => !categoryColours.contains(widget.value.toLowerCase());

  void _pickTyped(String text) {
    if (_hex.hasMatch(text.trim())) widget.onPick(text.trim().toLowerCase());
  }

  @override
  Widget build(BuildContext context) => Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        mainAxisSize: MainAxisSize.min,
        children: [
          Wrap(spacing: widget.size >= 28 ? 8 : 6, runSpacing: 8, children: [
            for (final hex in categoryColours)
              _Swatch(hex, size: widget.size, selected: widget.value.toLowerCase() == hex, onTap: () => widget.onPick(hex)),
          ]),
          const SizedBox(height: 10),
          Container(
            padding: const EdgeInsets.fromLTRB(8, 5, 8, 5),
            decoration: BoxDecoration(
              borderRadius: BorderRadius.circular(4),
              border: Border.all(color: _isCustom ? colourOf(widget.value).withValues(alpha: 0.6) : line),
            ),
            child: Row(mainAxisSize: MainAxisSize.min, children: [
              Container(
                width: 22,
                height: 22,
                decoration: BoxDecoration(shape: BoxShape.circle, color: colourOf(widget.value)),
                child: const Icon(Icons.colorize, size: 12, color: background),
              ),
              const SizedBox(width: 8),
              Text('CUSTOM', style: label.copyWith(fontSize: 8, color: muted)),
              const SizedBox(width: 12),
              SizedBox(
                width: 78,
                child: TextField(
                  controller: _typed,
                  maxLength: 7,
                  autocorrect: false,
                  enableSuggestions: false,
                  textAlign: TextAlign.end,
                  onChanged: widget.typedOnEnter ? null : _pickTyped,
                  onSubmitted: widget.typedOnEnter ? _pickTyped : null,
                  style: mono.copyWith(fontSize: 11, color: accent, fontWeight: FontWeight.bold),
                  decoration: const InputDecoration(isDense: true, counterText: '', border: InputBorder.none, hintText: '#RRGGBB'),
                ),
              ),
            ]),
          ),
        ],
      );
}

class _Swatch extends StatelessWidget {
  const _Swatch(this.hex, {required this.size, required this.selected, required this.onTap});
  final String hex;
  final double size;
  final bool selected;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final colour = colourOf(hex);
    return InkResponse(
      onTap: onTap,
      radius: size / 2 + 4,
      child: Container(
        width: size,
        height: size,
        decoration: BoxDecoration(
          shape: BoxShape.circle,
          color: colour,
          border: selected ? Border.all(color: Colors.white, width: 2) : null,
          boxShadow: selected ? [BoxShadow(color: colour.withValues(alpha: 0.7), blurRadius: 8)] : null,
        ),
        child: selected ? Icon(Icons.check, size: size * 0.5, color: background) : null,
      ),
    );
  }
}

/// The small recolour window of a category (right-click or long-press); the new `#rrggbb`, or null if dismissed.
Future<String?> showColourPopover(BuildContext context, Offset at, {required String name, required String colour}) =>
    showMenu<String>(
      context: context,
      position: RelativeRect.fromLTRB(at.dx, at.dy, at.dx, at.dy),
      color: _dialog,
      surfaceTintColor: Colors.transparent,
      shadowColor: accent.withValues(alpha: 0.6),
      elevation: 12,
      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(4), side: BorderSide(color: accent.withValues(alpha: 0.3))),
      items: [
        PopupMenuItem<String>(
          enabled: false, // its own taps pick; the menu's tap-to-choose isn't wanted
          padding: const EdgeInsets.all(14),
          child: Builder(
            builder: (menu) => Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              mainAxisSize: MainAxisSize.min,
              children: [
                Text('SIGNAL COLOUR', style: label.copyWith(fontSize: 8)),
                const SizedBox(height: 6),
                Text(name, style: mono.copyWith(fontSize: 13, fontWeight: FontWeight.bold, color: colourOf(colour)), overflow: TextOverflow.ellipsis),
                const SizedBox(height: 12),
                SizedBox(
                  width: 234, // 8 swatches in one row
                  child: ColourPicker(value: colour, size: 24, typedOnEnter: true, onPick: (hex) => Navigator.of(menu).pop(hex)),
                ),
              ],
            ),
          ),
        ),
      ],
    );

/// The Manage categories window (F4).
Future<void> showManageCategories(BuildContext context) => showDialog<void>(
      context: context,
      barrierDismissible: false,
      barrierColor: Colors.black.withValues(alpha: 0.75),
      builder: (_) => const _ManageCategories(),
    );

class _ManageCategories extends StatefulWidget {
  const _ManageCategories();

  @override
  State<_ManageCategories> createState() => _ManageCategoriesState();
}

class _ManageCategoriesState extends State<_ManageCategories> {
  final _name = TextEditingController(), _rename = TextEditingController();
  List<rpv.CategoryCard> _cats = [];
  String _colour = categoryColours.first;
  String? _renaming;
  bool _busy = false;
  // Messages show inside the window: toasts would sit behind its backdrop.
  String? _note;
  Color _noteColour = accent;
  Timer? _noteTimer;

  @override
  void initState() {
    super.initState();
    _reload();
  }

  @override
  void dispose() {
    _noteTimer?.cancel();
    _name.dispose();
    _rename.dispose();
    super.dispose();
  }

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

  Future<void> _reload() async {
    try {
      final cats = await rpv.categories();
      if (mounted) setState(() => _cats = cats);
    } catch (e) {
      if (mounted) _say(errorText(e), error: true);
    }
  }

  /// Runs a change, reloads the list, and says `done`; an error goes to the status line. True when it worked.
  Future<bool> _run(Future<void> Function() action, String done) async {
    if (_busy) return false;
    setState(() => _busy = true);
    var ok = true;
    try {
      await action();
      await _reload();
      if (mounted) _say(done);
    } catch (e) {
      ok = false;
      if (mounted) _say(errorText(e), error: true);
    }
    if (mounted) setState(() => _busy = false);
    return ok;
  }

  Future<void> _create() async {
    if (_name.text.trim().isEmpty) return _say('Give it a name', error: true);
    if (await _run(() => rpv.addCategory(name: _name.text, colour: _colour), 'Category added')) _name.clear();
  }

  Future<void> _saveRename(rpv.CategoryCard c) async {
    if (await _run(() => rpv.updateCategory(id: c.id, name: _rename.text, colour: c.colour), 'Category renamed')) {
      setState(() => _renaming = null);
    }
  }

  Future<void> _recolour(rpv.CategoryCard c, Offset at) async {
    final hex = await showColourPopover(context, at, name: c.name, colour: c.colour);
    if (hex != null && mounted) await _run(() => rpv.updateCategory(id: c.id, name: c.name, colour: hex), 'Colour changed');
  }

  Future<void> _delete(rpv.CategoryCard c) async {
    final sure = await showDialog<bool>(
      context: context,
      barrierColor: Colors.black.withValues(alpha: 0.75),
      builder: (_) => _DeleteConfirm(c),
    );
    if (sure == true && mounted) await _run(() => rpv.deleteCategory(id: c.id), 'Category deleted');
  }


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
                        Text('ORGANISE YOUR CATEGORIES', style: label.copyWith(color: accent, fontWeight: FontWeight.w600)),
                        const SizedBox(height: 8),
                        Text('Manage categories', style: mono.copyWith(fontSize: 18, fontWeight: FontWeight.bold)),
                      ],
                    ),
                  ),
                  IconButton(onPressed: () => Navigator.of(context).pop(), icon: const Icon(Icons.close, size: 18), color: accent, tooltip: 'Close'),
                ],
              ),
            ),
            const Divider(color: line, height: 1),
            Flexible(
              child: SingleChildScrollView(
                padding: const EdgeInsets.all(24),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    Row(children: [
                      Expanded(
                        child: TextField(
                          controller: _name,
                          autofocus: wide,
                          autocorrect: false,
                          autofillHints: null,
                          onSubmitted: (_) => _create(),
                          style: const TextStyle(fontSize: 14),
                          decoration: _decoration(hint: 'New category name'),
                        ),
                      ),
                      const SizedBox(width: 10),
                      FilledButton.icon(
                        onPressed: _busy ? null : _create,
                        icon: const Icon(Icons.add, size: 16),
                        label: const Text('CREATE', style: TextStyle(letterSpacing: 1.4)),
                        style: FilledButton.styleFrom(
                          backgroundColor: accent,
                          foregroundColor: background,
                          padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 14),
                          shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(6)),
                        ),
                      ),
                    ]),
                    const SizedBox(height: 14),
                    Text('COLOUR', style: label),
                    const SizedBox(height: 8),
                    ColourPicker(value: _colour, onPick: (hex) => setState(() => _colour = hex)),
                    const SizedBox(height: 24),
                    if (_cats.isEmpty) Padding(padding: const EdgeInsets.all(16), child: Center(child: Text('NO CATEGORIES YET', style: label.copyWith(fontSize: 11)))),
                    for (final c in _cats) _row(c),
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
              padding: const EdgeInsets.fromLTRB(16, 10, 24, 12),
              child: Row(children: [
                const Spacer(),
                TextButton(
                  onPressed: () => Navigator.of(context).pop(),
                  style: TextButton.styleFrom(foregroundColor: muted),
                  child: const Text('CLOSE', style: TextStyle(letterSpacing: 1.4)),
                ),
              ]),
            ),
          ],
        ),
      ),
    );
  }

  Widget _row(rpv.CategoryCard c) {
    final renaming = _renaming == c.id;
    return Container(
      key: ValueKey(c.id),
      margin: const EdgeInsets.only(bottom: 8),
      padding: const EdgeInsets.fromLTRB(12, 0, 4, 0),
      constraints: const BoxConstraints(minHeight: 48),
      decoration: BoxDecoration(border: Border.all(color: line), borderRadius: BorderRadius.circular(4), color: panel.withValues(alpha: 0.5)),
      child: Row(children: [
        GestureDetector(
          onTapUp: (d) => _recolour(c, d.globalPosition),
          child: Tooltip(
            message: 'Change colour',
            child: Padding(
              padding: const EdgeInsets.only(right: 12),
              child: Container(width: 16, height: 16, decoration: BoxDecoration(shape: BoxShape.circle, color: colourOf(c.colour))),
            ),
          ),
        ),
        Expanded(
          child: renaming
              ? TextField(
                  controller: _rename,
                  autofocus: true,
                  autocorrect: false,
                  onSubmitted: (_) => _saveRename(c),
                  style: const TextStyle(fontSize: 14),
                  decoration: _decoration(),
                )
              : Text(c.name, style: const TextStyle(fontSize: 14), overflow: TextOverflow.ellipsis),
        ),
        if (!renaming) Text('${c.count} ${c.count == 1 ? 'item' : 'items'}', style: mono.copyWith(fontSize: 9, color: faint)),
        _icon(renaming ? Icons.check : Icons.edit_outlined, renaming ? 'Save name' : 'Rename', accent.withValues(alpha: renaming ? 1 : 0.7), () {
          if (renaming) {
            _saveRename(c);
          } else {
            _rename.value = TextEditingValue(text: c.name, selection: TextSelection(baseOffset: 0, extentOffset: c.name.length));
            setState(() => _renaming = c.id);
          }
        }),
        _icon(renaming ? Icons.close : Icons.delete_outline, renaming ? 'Cancel' : 'Delete', renaming ? muted : danger, () {
          if (renaming) {
            setState(() => _renaming = null);
          } else {
            _delete(c);
          }
        }),
      ]),
    );
  }

  Widget _icon(IconData icon, String tip, Color colour, VoidCallback onTap) => IconButton(
        onPressed: _busy ? null : onTap,
        tooltip: tip,
        icon: Icon(icon, size: 16),
        color: colour,
        visualDensity: VisualDensity.compact,
      );
}

/// Asks before deleting a category; true to go ahead.
class _DeleteConfirm extends StatelessWidget {
  const _DeleteConfirm(this.category);
  final rpv.CategoryCard category;

  @override
  Widget build(BuildContext context) {
    final n = category.count;
    return Dialog(
      backgroundColor: _dialog,
      surfaceTintColor: Colors.transparent,
      shadowColor: danger.withValues(alpha: 0.6),
      elevation: 24,
      insetPadding: const EdgeInsets.all(16),
      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(4), side: BorderSide(color: danger.withValues(alpha: 0.4))),
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 420),
        child: Padding(
          padding: const EdgeInsets.fromLTRB(24, 22, 16, 14),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Text('DELETE CATEGORY', style: label.copyWith(color: danger, fontWeight: FontWeight.w600)),
              const SizedBox(height: 8),
              Text(category.name, style: mono.copyWith(fontSize: 18, fontWeight: FontWeight.bold), overflow: TextOverflow.ellipsis),
              const SizedBox(height: 14),
              Text(
                n == 0
                    ? 'No passwords are in this category.'
                    : '${n == 1 ? '1 password is' : '$n passwords are'} in this category. '
                        '${n == 1 ? 'It stays' : 'They stay'} in your vault, as uncategorised.',
                style: const TextStyle(fontSize: 13, color: muted, height: 1.4),
              ),
              const SizedBox(height: 18),
              Row(children: [
                const Spacer(),
                TextButton(
                  onPressed: () => Navigator.of(context).pop(false),
                  style: TextButton.styleFrom(foregroundColor: muted),
                  child: const Text('CANCEL', style: TextStyle(letterSpacing: 1.4)),
                ),
                const SizedBox(width: 8),
                FilledButton.icon(
                  autofocus: true,
                  onPressed: () => Navigator.of(context).pop(true),
                  icon: const Icon(Icons.delete_outline, size: 16),
                  label: const Text('DELETE', style: TextStyle(letterSpacing: 1.4)),
                  style: FilledButton.styleFrom(
                    backgroundColor: danger,
                    foregroundColor: background,
                    shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(6)),
                  ),
                ),
              ]),
            ],
          ),
        ),
      ),
    );
  }
}

InputDecoration _decoration({String? hint}) => InputDecoration(
      isDense: true,
      hintText: hint,
      hintStyle: const TextStyle(color: faint, fontSize: 13),
      contentPadding: const EdgeInsets.symmetric(horizontal: 12, vertical: 12),
      enabledBorder: OutlineInputBorder(borderRadius: BorderRadius.circular(8), borderSide: const BorderSide(color: line)),
      focusedBorder: OutlineInputBorder(borderRadius: BorderRadius.circular(8), borderSide: BorderSide(color: accent.withValues(alpha: 0.6))),
    );
