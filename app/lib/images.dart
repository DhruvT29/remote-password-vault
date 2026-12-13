import 'dart:async';
import 'dart:typed_data';

import 'package:file_picker/file_picker.dart';
import 'package:flutter/material.dart';
import 'package:pdfrx/pdfrx.dart';

import 'ui.dart';
import 'vault_api.dart' as rpv;

// Category list filters that aren't a category id.
const _everything = '*all', _uncategorised = '*none';
const _card = Color(0xFF08101A);
const _dialog = Color(0xFF050911);

/// The Images tab (F5): images and PDFs with a name and an image category (FEATURES 24).
class ImagesPage extends StatefulWidget {
  const ImagesPage({super.key});

  @override
  State<ImagesPage> createState() => ImagesPageState();
}

class ImagesPageState extends State<ImagesPage> {
  List<rpv.ImageCard> _images = [];
  List<rpv.ImageCategoryCard> _categories = [];
  String _filter = _everything, _query = '';
  bool _loaded = false;

  @override
  void initState() {
    super.initState();
    _load();
  }

  @override
  void dispose() {
    // Decoded vault images would otherwise stay in Flutter's image cache after leaving the tab or locking.
    PaintingBinding.instance.imageCache
      ..clear()
      ..clearLiveImages();
    super.dispose();
  }

  Future<void> _load() async {
    try {
      final (images, categories) = await (rpv.images(), rpv.imageCategories()).wait;
      if (!mounted) return;
      setState(() {
        _images = images;
        _categories = categories;
        _loaded = true;
        // A category deleted elsewhere (sync, manage dialog) can't stay selected.
        if (_filter != _everything && _filter != _uncategorised && !_categoryIds.contains(_filter)) _filter = _everything;
      });
    } catch (_) {
      // Locked meanwhile: Home is already taking us back to the login.
    }
  }

  /// Home's ADD IMAGE button on this tab: pick a file, then name it and choose a category.
  // shortcut: no in-app camera (FEATURES 27); it needs the native Android plugin. Add a TAKE PHOTO button here, Android only, once it exists.
  Future<void> add() async {
    try {
      final picked = await FilePicker.pickFiles(type: FileType.custom, allowedExtensions: const ['jpg', 'jpeg', 'png', 'webp', 'pdf']);
      if (picked.isEmpty || !mounted) return;
      final Uint8List bytes;
      try {
        bytes = await picked.first.readAsBytes();
      } finally {
        // Android: file_picker copied the file into the app cache; don't leave a plaintext copy there.
        await FilePicker.clearTemporaryFiles();
      }
      if (!mounted) return;
      final name = picked.first.name;
      final dot = name.lastIndexOf('.');
      final message = await showDialog<String>(
        context: context,
        barrierDismissible: false,
        barrierColor: Colors.black.withValues(alpha: 0.75),
        builder: (_) => _AddDialog(
          bytes: bytes,
          fileName: name,
          initialName: dot > 0 ? name.substring(0, dot) : name,
          categories: _categories,
          initialCategory: _categoryIds.contains(_filter) ? _filter : null,
        ),
      );
      if (message != null && mounted) toast(context, message);
    } catch (e) {
      if (mounted) toast(context, errorText(e), color: danger, icon: Icons.error_outline);
    }
    _load();
  }

  Future<void> _open(rpv.ImageCard image) async {
    final message = await showDialog<String>(
      context: context,
      barrierDismissible: false,
      barrierColor: Colors.black.withValues(alpha: 0.75),
      builder: (_) => _Viewer(image: image, categories: _categories),
    );
    if (message != null && mounted) toast(context, message);
    _load();
  }

  Future<void> _manage() async {
    await showDialog<void>(
      context: context,
      barrierDismissible: false,
      barrierColor: Colors.black.withValues(alpha: 0.75),
      builder: (_) => const _ManageCategories(),
    );
    _load();
  }

  Set<String> get _categoryIds => {for (final c in _categories) c.id};

  bool _inFilter(rpv.ImageCard m) => switch (_filter) {
        _everything => true,
        _uncategorised => !_categoryIds.contains(m.category),
        final id => m.category == id,
      };

  List<rpv.ImageCard> get _shown {
    final q = _query.toLowerCase();
    return _images.where((m) => _inFilter(m) && m.name.toLowerCase().contains(q)).toList();
  }

  String get _title => switch (_filter) {
        _everything => 'All images',
        _uncategorised => 'Uncategorised',
        final id => _categories.firstWhere((c) => c.id == id).name,
      };

  List<(String, String, int, IconData)> get _filters {
    final none = _images.where((m) => !_categoryIds.contains(m.category)).length;
    return [
      (_everything, 'ALL FILES', _images.length, Icons.image_outlined),
      for (final c in _categories) (c.id, c.name.toUpperCase(), c.count, Icons.folder_outlined),
      if (none > 0) (_uncategorised, 'UNCATEGORISED', none, Icons.folder_off_outlined),
    ];
  }

  @override
  Widget build(BuildContext context) {
    if (!_loaded) return const SizedBox();
    return LayoutBuilder(builder: (context, box) {
      final wide = box.maxWidth >= 900;
      final content = _content(wide);
      return Padding(
        padding: EdgeInsets.all(wide ? 24 : 16),
        child: wide
            ? Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [SizedBox(width: 220, child: _sidebar()), const SizedBox(width: 32), Expanded(child: content)],
              )
            : Column(children: [_chips(), const SizedBox(height: 20), Expanded(child: content)]),
      );
    });
  }

  Widget _sidebar() => SingleChildScrollView(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Padding(
              padding: const EdgeInsets.only(bottom: 12),
              child: Row(children: [
                Expanded(child: Text('CATEGORIES', style: label)),
                TextButton(
                  onPressed: _manage,
                  style: TextButton.styleFrom(foregroundColor: accent, minimumSize: Size.zero, padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 4)),
                  child: Text('MANAGE', style: label.copyWith(color: accent)),
                ),
              ]),
            ),
            for (final (id, name, count, icon) in _filters)
              Padding(
                padding: const EdgeInsets.only(bottom: 4),
                child: _FilterRow(name: name, count: count, icon: icon, selected: _filter == id, onTap: () => setState(() => _filter = id)),
              ),
          ],
        ),
      );

  Widget _chips() => SizedBox(
        height: 36,
        child: ListView(
          scrollDirection: Axis.horizontal,
          children: [
            for (final (id, name, count, icon) in _filters)
              Padding(
                padding: const EdgeInsets.only(right: 8),
                child: _FilterRow(name: name, count: count, icon: icon, selected: _filter == id, compact: true, onTap: () => setState(() => _filter = id)),
              ),
            _FilterRow(name: 'MANAGE', count: null, icon: Icons.tune, selected: false, compact: true, onTap: _manage),
          ],
        ),
      );

  Widget _content(bool wide) {
    final shown = _shown;
    final search = SizedBox(
      width: wide ? 300 : double.infinity,
      height: 40,
      child: TextField(
        onChanged: (v) => setState(() => _query = v.trim()),
        style: const TextStyle(fontSize: 13),
        decoration: InputDecoration(
          hintText: 'Search images…',
          hintStyle: const TextStyle(color: faint, fontSize: 13),
          prefixIcon: const Icon(Icons.search, size: 18, color: faint),
          contentPadding: EdgeInsets.zero,
          enabledBorder: OutlineInputBorder(borderRadius: BorderRadius.circular(8), borderSide: const BorderSide(color: line)),
          focusedBorder: OutlineInputBorder(borderRadius: BorderRadius.circular(8), borderSide: BorderSide(color: accent.withValues(alpha: 0.5))),
        ),
      ),
    );
    final heading = Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text('ENCRYPTED FILES', style: label.copyWith(color: accent.withValues(alpha: 0.7))),
        const SizedBox(height: 6),
        Text(_title, style: mono.copyWith(fontSize: 22, fontWeight: FontWeight.bold)),
      ],
    );
    return CustomScrollView(
      slivers: [
        SliverToBoxAdapter(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              if (wide)
                Row(crossAxisAlignment: CrossAxisAlignment.end, children: [Expanded(child: heading), search])
              else ...[heading, const SizedBox(height: 12), search],
              const SizedBox(height: 20),
              if (shown.isEmpty)
                Padding(
                  padding: const EdgeInsets.symmetric(vertical: 60),
                  child: Center(child: Text(_images.isEmpty ? 'NO IMAGES YET' : 'NOTHING MATCHES', style: label.copyWith(fontSize: 11))),
                ),
            ],
          ),
        ),
        // Lazy: only the cards on screen decrypt their thumbnails.
        SliverGrid.builder(
          gridDelegate: SliverGridDelegateWithMaxCrossAxisExtent(maxCrossAxisExtent: wide ? 260 : 200, mainAxisExtent: 250, crossAxisSpacing: 16, mainAxisSpacing: 16),
          itemCount: shown.length,
          itemBuilder: (_, i) {
            final m = shown[i];
            return _ImageTile(
              key: ValueKey(m.id),
              image: m,
              category: _categories.where((c) => c.id == m.category).firstOrNull?.name,
              onTap: () => _open(m),
            );
          },
        ),
        const SliverToBoxAdapter(child: SizedBox(height: 28)),
      ],
    );
  }
}

String _size(int bytes) => bytes < 1024
    ? '$bytes B'
    : bytes < 1024 * 1024
        ? '${(bytes / 1024).round()} KB'
        : '${(bytes / 1024 / 1024).toStringAsFixed(1)} MB';

String _day(int seconds) => formatDate(seconds).split(',').first;

class _FilterRow extends StatelessWidget {
  const _FilterRow({required this.name, required this.count, required this.icon, required this.selected, required this.onTap, this.compact = false});
  final String name;
  final int? count;
  final IconData icon;
  final bool selected, compact;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final style = mono.copyWith(fontSize: 10, letterSpacing: 1.6, color: selected ? accent : muted, fontWeight: FontWeight.w500);
    return Material(
      color: selected ? accent.withValues(alpha: 0.08) : Colors.transparent,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(4),
        side: BorderSide(color: selected ? accent.withValues(alpha: 0.6) : (compact ? line : Colors.transparent)),
      ),
      child: InkWell(
        onTap: onTap,
        borderRadius: BorderRadius.circular(4),
        child: Padding(
          padding: EdgeInsets.symmetric(horizontal: 12, vertical: compact ? 0 : 11),
          child: Row(
            mainAxisSize: compact ? MainAxisSize.min : MainAxisSize.max,
            children: [
              Icon(icon, size: 15, color: selected ? accent : muted),
              const SizedBox(width: 10),
              if (compact) Text(name, style: style) else Expanded(child: Text(name, style: style, overflow: TextOverflow.ellipsis)),
              if (count != null) ...[const SizedBox(width: 10), Text('$count', style: style.copyWith(color: selected ? accent : faint))],
            ],
          ),
        ),
      ),
    );
  }
}

/// One card of the grid: thumbnail (or PDF tile), name, category, size and date.
class _ImageTile extends StatelessWidget {
  const _ImageTile({super.key, required this.image, required this.category, required this.onTap});
  final rpv.ImageCard image;
  final String? category;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) => Material(
        color: _card,
        shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(12), side: const BorderSide(color: line)),
        clipBehavior: Clip.antiAlias,
        child: InkWell(
          onTap: onTap,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Expanded(child: _Thumb(image)),
              Padding(
                padding: const EdgeInsets.fromLTRB(14, 12, 14, 14),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(image.name, style: mono.copyWith(fontSize: 13, fontWeight: FontWeight.bold), overflow: TextOverflow.ellipsis),
                    const SizedBox(height: 6),
                    Pill(category ?? 'Uncategorised', category == null ? muted : accent),
                    const SizedBox(height: 8),
                    Text(
                      '${image.pdf ? 'PDF · ' : ''}${_size(image.size)} · ${_day(image.created.toInt())}'.toUpperCase(),
                      style: label.copyWith(fontSize: 8, letterSpacing: 1.1),
                      overflow: TextOverflow.ellipsis,
                    ),
                  ],
                ),
              ),
            ],
          ),
        ),
      );
}

/// Decrypts the file when the card first appears and shows it small.
// shortcut: the whole file is decrypted for each thumbnail; store small thumbnails if big libraries feel slow.
class _Thumb extends StatefulWidget {
  const _Thumb(this.image);
  final rpv.ImageCard image;

  @override
  State<_Thumb> createState() => _ThumbState();
}

class _ThumbState extends State<_Thumb> {
  late final Future<Uint8List>? _bytes = widget.image.pdf ? null : rpv.imageBytes(id: widget.image.id);

  @override
  Widget build(BuildContext context) {
    if (_bytes == null) return const _FileTile('PDF', Icons.picture_as_pdf_outlined);
    return FutureBuilder(
      future: _bytes,
      builder: (_, snap) => snap.hasData
          ? Image.memory(snap.data!, fit: BoxFit.cover, cacheWidth: 400, gaplessPlayback: true, errorBuilder: (_, _, _) => const _FileTile('CAN\'T SHOW', Icons.broken_image_outlined))
          : snap.hasError
              ? const _FileTile('CAN\'T SHOW', Icons.broken_image_outlined)
              : const ColoredBox(color: panel),
    );
  }
}

class _FileTile extends StatelessWidget {
  const _FileTile(this.text, this.icon);
  final String text;
  final IconData icon;

  @override
  Widget build(BuildContext context) => ColoredBox(
        color: panel,
        child: Column(
          mainAxisAlignment: MainAxisAlignment.center,
          children: [Icon(icon, size: 40, color: accent.withValues(alpha: 0.7)), const SizedBox(height: 8), Text(text, style: label.copyWith(color: muted))],
        ),
      );
}

// ---- dialogs ----

/// Messages inside a dialog go to its status line: toasts would sit behind the backdrop.
mixin _Notes<T extends StatefulWidget> on State<T> {
  String? note;
  Color noteColour = accent;
  Timer? _noteTimer;

  void say(String text, {bool error = false}) {
    setState(() {
      note = text;
      noteColour = error ? danger : accent;
    });
    _noteTimer?.cancel();
    _noteTimer = Timer(const Duration(seconds: 4), () {
      if (mounted) setState(() => note = null);
    });
  }

  @override
  void dispose() {
    _noteTimer?.cancel();
    super.dispose();
  }
}

/// The window frame shared by the dialogs, in the style of the entry editor.
class _Shell extends StatelessWidget {
  const _Shell({required this.label_, required this.title, required this.body, required this.footer, this.note, this.noteColour = accent, this.onClose});
  final String label_, title;
  final Widget body, footer;
  final String? note;
  final Color noteColour;
  final VoidCallback? onClose;

  @override
  Widget build(BuildContext context) => Dialog(
        backgroundColor: _dialog,
        surfaceTintColor: Colors.transparent, // Material 3 would tint it with the accent
        shadowColor: accent.withValues(alpha: 0.6), // Neon Vault's green glow around the window
        elevation: 24,
        insetPadding: EdgeInsets.all(MediaQuery.sizeOf(context).width >= 640 ? 40 : 12),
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
                          Text(label_, style: label.copyWith(color: accent, fontWeight: FontWeight.w600)),
                          const SizedBox(height: 8),
                          Text(title, style: mono.copyWith(fontSize: 18, fontWeight: FontWeight.bold), overflow: TextOverflow.ellipsis),
                        ],
                      ),
                    ),
                    IconButton(onPressed: onClose ?? () => Navigator.of(context).pop(), icon: const Icon(Icons.close, size: 18), color: muted, tooltip: 'Close'),
                  ],
                ),
              ),
              const Divider(color: line, height: 1),
              Flexible(child: body),
              const Divider(color: line, height: 1),
              AnimatedSize(
                duration: const Duration(milliseconds: 200),
                child: note == null
                    ? const SizedBox(width: double.infinity)
                    : Padding(
                        padding: const EdgeInsets.fromLTRB(24, 12, 24, 0),
                        child: Text(note!.toUpperCase(), style: mono.copyWith(fontSize: 11, letterSpacing: 1.2, color: noteColour)),
                      ),
              ),
              Padding(padding: const EdgeInsets.fromLTRB(16, 14, 24, 14), child: footer),
            ],
          ),
        ),
      );
}

InputDecoration _decoration({String? hint}) => InputDecoration(
      isDense: true,
      hintText: hint,
      hintStyle: const TextStyle(color: faint, fontSize: 13),
      contentPadding: const EdgeInsets.symmetric(horizontal: 12, vertical: 12),
      enabledBorder: OutlineInputBorder(borderRadius: BorderRadius.circular(8), borderSide: const BorderSide(color: line)),
      focusedBorder: OutlineInputBorder(borderRadius: BorderRadius.circular(8), borderSide: BorderSide(color: accent.withValues(alpha: 0.6))),
    );

class _Field extends StatelessWidget {
  const _Field(this.title, {required this.child, this.required = false});
  final String title;
  final Widget child;
  final bool required;

  @override
  Widget build(BuildContext context) => Padding(
        padding: const EdgeInsets.only(bottom: 16),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Text.rich(TextSpan(children: [
              TextSpan(text: title, style: label.copyWith(color: muted)),
              if (required) TextSpan(text: '  *', style: label.copyWith(color: accent)),
            ])),
            const SizedBox(height: 8),
            child,
          ],
        ),
      );
}

Widget _nameField(TextEditingController c, {bool autofocus = false, VoidCallback? onSubmit}) => _Field(
      'NAME',
      required: true,
      child: TextField(
        controller: c,
        autofocus: autofocus,
        autocorrect: false,
        onSubmitted: onSubmit == null ? null : (_) => onSubmit(),
        style: const TextStyle(fontSize: 14),
        decoration: _decoration(hint: 'e.g. Passport'),
      ),
    );

Widget _categoryField(List<rpv.ImageCategoryCard> categories, String? value, ValueChanged<String?> onChanged) => _Field(
      'CATEGORY',
      child: DropdownButtonFormField<String?>(
        initialValue: categories.any((c) => c.id == value) ? value : null,
        isExpanded: true,
        dropdownColor: panel,
        style: const TextStyle(fontSize: 14, color: Colors.white),
        iconEnabledColor: muted,
        decoration: _decoration(),
        items: [
          const DropdownMenuItem(value: null, child: Text('Uncategorised')),
          for (final c in categories) DropdownMenuItem(value: c.id, child: Text(c.name, overflow: TextOverflow.ellipsis)),
        ],
        onChanged: onChanged,
      ),
    );

ButtonStyle get _saveStyle => FilledButton.styleFrom(backgroundColor: accent, foregroundColor: background, shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(6)));

/// Names and files a picked image or PDF.
class _AddDialog extends StatefulWidget {
  const _AddDialog({required this.bytes, required this.fileName, required this.initialName, required this.categories, this.initialCategory});
  final Uint8List bytes;
  final String fileName, initialName;
  final List<rpv.ImageCategoryCard> categories;
  final String? initialCategory;

  @override
  State<_AddDialog> createState() => _AddDialogState();
}

class _AddDialogState extends State<_AddDialog> with _Notes {
  late final _name = TextEditingController(text: widget.initialName);
  late String? _category = widget.initialCategory;
  bool _busy = false;

  bool get _pdf => widget.fileName.toLowerCase().endsWith('.pdf');

  Future<void> _save() async {
    if (_name.text.trim().isEmpty) return say('Give it a name', error: true);
    setState(() => _busy = true);
    try {
      await rpv.addImage(name: _name.text, bytes: widget.bytes, category: _category);
      if (mounted) Navigator.of(context).pop(_pdf ? 'PDF added' : 'Image added');
      return;
    } catch (e) {
      if (mounted) say(errorText(e), error: true);
    }
    if (mounted) setState(() => _busy = false);
  }

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => _Shell(
        label_: 'NEW ENCRYPTED FILE',
        title: _pdf ? 'Add PDF' : 'Add image',
        note: note,
        noteColour: noteColour,
        onClose: _busy ? null : () => Navigator.of(context).pop(),
        body: SingleChildScrollView(
          padding: const EdgeInsets.all(24),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Row(children: [
                ClipRRect(borderRadius: BorderRadius.circular(6), child: SizedBox(width: 72, height: 72, child: _pdf ? const _FileTile('PDF', Icons.picture_as_pdf_outlined) : Image.memory(widget.bytes, fit: BoxFit.cover, cacheWidth: 200, errorBuilder: (_, _, _) => const _FileTile('?', Icons.broken_image_outlined)))),
                const SizedBox(width: 16),
                Expanded(
                  child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                    Text(widget.fileName, style: mono.copyWith(fontSize: 12), overflow: TextOverflow.ellipsis),
                    const SizedBox(height: 6),
                    Text(_size(widget.bytes.length).toUpperCase(), style: label),
                  ]),
                ),
              ]),
              const SizedBox(height: 22),
              _nameField(_name, autofocus: true, onSubmit: _save),
              _categoryField(widget.categories, _category, (v) => setState(() => _category = v)),
              Text('IMAGES OVER 10 MB ARE SHRUNK TO FIT · PDFS OVER 10 MB ARE REFUSED', style: label.copyWith(fontSize: 8, letterSpacing: 1.2)),
            ],
          ),
        ),
        footer: Row(children: [
          const Spacer(),
          TextButton(onPressed: _busy ? null : () => Navigator.of(context).pop(), style: TextButton.styleFrom(foregroundColor: muted), child: const Text('CANCEL', style: TextStyle(letterSpacing: 1.4))),
          const SizedBox(width: 12),
          FilledButton.icon(onPressed: _busy ? null : _save, icon: const Icon(Icons.check, size: 16), label: const Text('SAVE', style: TextStyle(letterSpacing: 1.4)), style: _saveStyle),
        ]),
      );
}

/// Shows an image (zoomable) or a PDF, and renames, recategorises or deletes it.
class _Viewer extends StatefulWidget {
  const _Viewer({required this.image, required this.categories});
  final rpv.ImageCard image;
  final List<rpv.ImageCategoryCard> categories;

  @override
  State<_Viewer> createState() => _ViewerState();
}

class _ViewerState extends State<_Viewer> with _Notes {
  late final _name = TextEditingController(text: widget.image.name);
  late String? _category = widget.categories.any((c) => c.id == widget.image.category) ? widget.image.category : null;
  late final Future<Uint8List> _bytes = rpv.imageBytes(id: widget.image.id);
  bool _busy = false;

  Future<void> _run(Future<void> Function() action) async {
    setState(() => _busy = true);
    try {
      await action();
    } catch (e) {
      if (mounted) say(errorText(e), error: true);
    }
    if (mounted) setState(() => _busy = false);
  }

  Future<void> _save() async {
    if (_name.text.trim().isEmpty) return say('Give it a name', error: true);
    await _run(() async {
      await rpv.updateImage(id: widget.image.id, name: _name.text, category: _category);
      if (mounted) Navigator.of(context).pop('Saved');
    });
  }

  Future<void> _delete() => _run(() async {
        await rpv.trashImage(id: widget.image.id);
        if (mounted) Navigator.of(context).pop('Moved to the trash');
      });

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  Widget _viewer() => ColoredBox(
        color: Colors.black,
        child: FutureBuilder(
          future: _bytes,
          builder: (_, snap) {
            if (snap.hasError) return Center(child: Text(errorText(snap.error!).toUpperCase(), style: label.copyWith(color: danger)));
            if (!snap.hasData) return const Center(child: CircularProgressIndicator(color: accent));
            return widget.image.pdf
                ? PdfViewer.data(snap.data!, sourceName: widget.image.id)
                : InteractiveViewer(
                    maxScale: 8,
                    child: SizedBox.expand(child: Image.memory(snap.data!, fit: BoxFit.contain, errorBuilder: (_, _, _) => const _FileTile('CAN\'T SHOW', Icons.broken_image_outlined))),
                  );
          },
        ),
      );

  Widget _details() => Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _nameField(_name, onSubmit: _save),
          _categoryField(widget.categories, _category, (v) => setState(() => _category = v)),
          Text(
            '${widget.image.pdf ? 'PDF' : 'IMAGE'}  ·  ${_size(widget.image.size)}\nADDED ${formatDate(widget.image.created.toInt())}\nUPDATED ${formatDate(widget.image.modified.toInt())}'.toUpperCase(),
            style: label.copyWith(fontSize: 8, letterSpacing: 1.2, height: 1.8),
          ),
          const SizedBox(height: 20),
          Row(children: [
            TextButton.icon(
              onPressed: _busy ? null : _delete,
              icon: const Icon(Icons.delete_outline, size: 16),
              label: const Text('DELETE', style: TextStyle(letterSpacing: 1.4)),
              style: TextButton.styleFrom(foregroundColor: danger),
            ),
            const Spacer(),
            FilledButton.icon(onPressed: _busy ? null : _save, icon: const Icon(Icons.check, size: 16), label: const Text('SAVE', style: TextStyle(letterSpacing: 1.4)), style: _saveStyle),
          ]),
        ],
      );

  @override
  Widget build(BuildContext context) {
    final size = MediaQuery.sizeOf(context);
    final wide = size.width >= 760;
    final height = size.height - (wide ? 80 : 24);
    return Dialog(
      backgroundColor: _dialog,
      surfaceTintColor: Colors.transparent,
      shadowColor: accent.withValues(alpha: 0.6),
      elevation: 24,
      insetPadding: EdgeInsets.all(wide ? 40 : 12),
      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(4), side: BorderSide(color: accent.withValues(alpha: 0.3))),
      child: ConstrainedBox(
        constraints: BoxConstraints(maxWidth: 1100, maxHeight: height),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(24, 16, 12, 12),
              child: Row(children: [
                Expanded(
                  child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                    Text(widget.image.pdf ? 'PDF' : 'IMAGE', style: label.copyWith(color: accent, fontWeight: FontWeight.w600)),
                    const SizedBox(height: 6),
                    Text(widget.image.name, style: mono.copyWith(fontSize: 18, fontWeight: FontWeight.bold), overflow: TextOverflow.ellipsis),
                  ]),
                ),
                IconButton(onPressed: _busy ? null : () => Navigator.of(context).pop(), icon: const Icon(Icons.close, size: 18), color: muted, tooltip: 'Close'),
              ]),
            ),
            const Divider(color: line, height: 1),
            Expanded(
              child: wide
                  ? Row(children: [
                      Expanded(child: _viewer()),
                      const VerticalDivider(color: line, width: 1),
                      SizedBox(width: 300, child: SingleChildScrollView(padding: const EdgeInsets.all(20), child: _details())),
                    ])
                  : Column(children: [
                      Expanded(child: _viewer()),
                      const Divider(color: line, height: 1),
                      ConstrainedBox(constraints: const BoxConstraints(maxHeight: 300), child: SingleChildScrollView(padding: const EdgeInsets.all(16), child: _details())),
                    ]),
            ),
            if (note != null) ...[
              const Divider(color: line, height: 1),
              Padding(padding: const EdgeInsets.all(12), child: Text(note!.toUpperCase(), style: mono.copyWith(fontSize: 11, letterSpacing: 1.2, color: noteColour))),
            ],
          ],
        ),
      ),
    );
  }
}

/// Add, rename and delete image categories (name only).
class _ManageCategories extends StatefulWidget {
  const _ManageCategories();

  @override
  State<_ManageCategories> createState() => _ManageCategoriesState();
}

class _ManageCategoriesState extends State<_ManageCategories> with _Notes {
  List<rpv.ImageCategoryCard> _categories = [];
  final _new = TextEditingController(), _rename = TextEditingController();
  String? _editing;

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    try {
      final c = await rpv.imageCategories();
      if (mounted) setState(() => _categories = c);
    } catch (e) {
      if (mounted) say(errorText(e), error: true);
    }
  }

  Future<void> _run(Future<void> Function() action, String done) async {
    try {
      await action();
      if (mounted) say(done);
    } catch (e) {
      if (mounted) say(errorText(e), error: true);
      return;
    }
    _load();
  }

  Future<void> _add() async {
    if (_new.text.trim().isEmpty) return;
    await _run(() => rpv.addImageCategory(name: _new.text), 'Category added');
    if (note == 'Category added') _new.clear();
  }

  Future<void> _saveRename() async {
    final id = _editing!;
    await _run(() => rpv.renameImageCategory(id: id, name: _rename.text), 'Renamed');
    if (note == 'Renamed' && mounted) setState(() => _editing = null);
  }

  @override
  void dispose() {
    _new.dispose();
    _rename.dispose();
    super.dispose();
  }

  Widget _row(rpv.ImageCategoryCard c) {
    final editing = _editing == c.id;
    return Container(
      margin: const EdgeInsets.only(bottom: 6),
      padding: const EdgeInsets.fromLTRB(12, 4, 4, 4),
      decoration: BoxDecoration(border: Border.all(color: line), borderRadius: BorderRadius.circular(6)),
      child: Row(children: [
        if (editing) ...[
          Expanded(child: TextField(controller: _rename, autofocus: true, onSubmitted: (_) => _saveRename(), style: const TextStyle(fontSize: 14), decoration: _decoration())),
          IconButton(onPressed: _saveRename, icon: const Icon(Icons.check, size: 18), color: accent, tooltip: 'Save name'),
          IconButton(onPressed: () => setState(() => _editing = null), icon: const Icon(Icons.close, size: 18), color: muted, tooltip: 'Cancel'),
        ] else ...[
          Expanded(child: Text(c.name, style: mono.copyWith(fontSize: 13), overflow: TextOverflow.ellipsis)),
          Text('${c.count}', style: label),
          IconButton(
            onPressed: () => setState(() {
              _editing = c.id;
              _rename.text = c.name;
            }),
            icon: const Icon(Icons.edit_outlined, size: 17),
            color: muted,
            tooltip: 'Rename',
          ),
          IconButton(
            onPressed: () => _run(() => rpv.deleteImageCategory(id: c.id), c.count == 0 ? 'Category deleted' : 'Category deleted · its images are now uncategorised'),
            icon: const Icon(Icons.delete_outline, size: 18),
            color: danger,
            tooltip: 'Delete',
          ),
        ],
      ]),
    );
  }

  @override
  Widget build(BuildContext context) => _Shell(
        label_: 'IMAGE CATEGORIES',
        title: 'Manage categories',
        note: note,
        noteColour: noteColour,
        body: SingleChildScrollView(
          padding: const EdgeInsets.all(24),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              if (_categories.isEmpty) Padding(padding: const EdgeInsets.only(bottom: 16), child: Text('NO CATEGORIES YET', style: label.copyWith(fontSize: 11))),
              for (final c in _categories) _row(c),
              const SizedBox(height: 14),
              Text('NEW CATEGORY', style: label.copyWith(color: muted)),
              const SizedBox(height: 8),
              Row(children: [
                Expanded(child: TextField(controller: _new, onSubmitted: (_) => _add(), style: const TextStyle(fontSize: 14), decoration: _decoration(hint: 'e.g. Documents'))),
                const SizedBox(width: 8),
                FilledButton.icon(onPressed: _add, icon: const Icon(Icons.add, size: 16), label: const Text('ADD', style: TextStyle(letterSpacing: 1.4)), style: _saveStyle),
              ]),
            ],
          ),
        ),
        footer: Row(children: [
          const Spacer(),
          TextButton(onPressed: () => Navigator.of(context).pop(), style: TextButton.styleFrom(foregroundColor: muted), child: const Text('DONE', style: TextStyle(letterSpacing: 1.4))),
        ]),
      );
}
