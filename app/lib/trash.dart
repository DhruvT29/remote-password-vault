import 'package:flutter/material.dart';

import 'ui.dart';
import 'vault_api.dart' as rpv;

const _card = Color(0xFF08101A);
const _dialog = Color(0xFF050911);

/// Trash (F6): deleted passwords and images, newest first, with restore, delete for good and Empty Trash.
/// Nothing in it expires (FEATURES 16).
class TrashPage extends StatefulWidget {
  const TrashPage({super.key});

  @override
  State<TrashPage> createState() => TrashPageState();
}

class TrashPageState extends State<TrashPage> {
  List<rpv.TrashItem> _items = [];
  bool _loaded = false, _busy = false;

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    try {
      final items = await rpv.trashItems();
      if (mounted) {
        setState(() {
          _items = items;
          _loaded = true;
        });
      }
    } catch (_) {
      // Locked meanwhile: Home is already taking us back to the login.
    }
  }

  /// Runs one change, toasts `done` (or the error), and refreshes the list.
  /// Home rebuilds a view when its tab opens, so the Passwords and Images tabs need no notifyVaultChanged.
  Future<void> _run(Future<Object?> Function() change, String Function(Object?) done) async {
    if (_busy) return;
    setState(() => _busy = true);
    try {
      final result = await change();
      if (mounted) toast(context, done(result));
    } catch (err) {
      if (mounted) toast(context, errorText(err), color: danger, icon: Icons.error_outline);
    }
    await _load(); // before clearing _busy, so a just-restored card isn't clickable meanwhile
    if (mounted) setState(() => _busy = false);
  }

  Future<void> _restore(rpv.TrashItem item) =>
      _run(() => rpv.restoreItem(id: item.id), (_) => '${item.name} restored');

  Future<void> _deleteForever(rpv.TrashItem item) async {
    final sure = await _confirm(
      title: 'DELETE FOR GOOD',
      name: item.name,
      text: 'This ${item.image ? 'image' : 'password'} will be deleted for good. It can\'t be undone.',
      button: 'DELETE FOREVER',
    );
    if (sure) await _run(() => rpv.deleteForever(id: item.id), (_) => '${item.name} deleted for good');
  }

  Future<void> _empty() async {
    final n = _items.length;
    final sure = await _confirm(
      title: 'EMPTY TRASH',
      name: n == 1 ? '1 item' : '$n items',
      text: '${n == 1 ? 'This item' : 'These $n items'} will be deleted for good. It can\'t be undone.',
      button: 'EMPTY TRASH',
    );
    if (sure) {
      await _run(rpv.emptyTrash, (n) => n == 1 ? '1 item deleted for good' : '$n items deleted for good');
    }
  }

  Future<bool> _confirm({required String title, required String name, required String text, required String button}) async =>
      await showDialog<bool>(
        context: context,
        barrierColor: Colors.black.withValues(alpha: 0.75),
        builder: (_) => _Confirm(title: title, name: name, text: text, button: button),
      ) ??
      false;

  @override
  Widget build(BuildContext context) {
    if (!_loaded) return const SizedBox();
    return LayoutBuilder(builder: (context, box) {
      final wide = box.maxWidth >= 900;
      final heading = Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text('STAYS HERE UNTIL YOU DELETE IT', style: label.copyWith(color: accent.withValues(alpha: 0.7))),
          const SizedBox(height: 6),
          Text('Trash', style: mono.copyWith(fontSize: 22, fontWeight: FontWeight.bold)),
        ],
      );
      final emptyButton = OutlinedButton.icon(
        onPressed: _items.isEmpty || _busy ? null : _empty,
        icon: const Icon(Icons.delete_sweep_outlined, size: 16),
        label: Text('EMPTY TRASH${_items.isEmpty ? '' : ' (${_items.length})'}', style: const TextStyle(fontSize: 13, letterSpacing: 1.4)),
        style: OutlinedButton.styleFrom(
          foregroundColor: danger,
          disabledForegroundColor: faint,
          side: BorderSide(color: _items.isEmpty ? line : danger.withValues(alpha: 0.5)),
          padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 14),
          shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(4)),
        ),
      );
      return SingleChildScrollView(
        padding: EdgeInsets.all(wide ? 24 : 16),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            if (wide)
              Row(crossAxisAlignment: CrossAxisAlignment.end, children: [Expanded(child: heading), emptyButton])
            else ...[heading, const SizedBox(height: 16), emptyButton],
            const SizedBox(height: 24),
            if (_items.isEmpty)
              Padding(
                padding: const EdgeInsets.symmetric(vertical: 60),
                child: Center(child: Text('THE TRASH IS EMPTY', style: label.copyWith(fontSize: 11))),
              )
            else
              LayoutBuilder(builder: (context, box) {
                final columns = box.maxWidth >= 700 ? 2 : 1;
                final width = (box.maxWidth - 16 * (columns - 1)) / columns;
                return Wrap(
                  spacing: 16,
                  runSpacing: 16,
                  children: [
                    for (final item in _items)
                      SizedBox(
                        width: width,
                        child: _ItemCard(item, busy: _busy, onRestore: () => _restore(item), onDelete: () => _deleteForever(item)),
                      ),
                  ],
                );
              }),
          ],
        ),
      );
    });
  }
}

class _ItemCard extends StatelessWidget {
  const _ItemCard(this.item, {required this.busy, required this.onRestore, required this.onDelete});
  final rpv.TrashItem item;
  final bool busy;
  final VoidCallback onRestore, onDelete;

  @override
  Widget build(BuildContext context) {
    final colour = item.image ? const Color(0xFF3D8BFF) : accent;
    return Container(
      padding: const EdgeInsets.all(20),
      decoration: BoxDecoration(color: _card, borderRadius: BorderRadius.circular(12), border: Border.all(color: line)),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(children: [
            Container(
              width: 40,
              height: 40,
              decoration: BoxDecoration(
                color: colour.withValues(alpha: 0.1),
                borderRadius: BorderRadius.circular(4),
                border: Border.all(color: colour.withValues(alpha: 0.5)),
              ),
              child: Icon(item.image ? Icons.image_outlined : Icons.key_outlined, size: 18, color: colour),
            ),
            const SizedBox(width: 12),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(item.name, style: mono.copyWith(fontSize: 15, fontWeight: FontWeight.bold), overflow: TextOverflow.ellipsis),
                  const SizedBox(height: 6),
                  Pill(item.image ? 'Image' : 'Password', colour),
                ],
              ),
            ),
          ]),
          const SizedBox(height: 16),
          Text(item.image ? 'FILE' : 'USERNAME / WEBSITE', style: label),
          const SizedBox(height: 6),
          Text(
            item.detail.isEmpty ? '—' : item.detail,
            style: mono.copyWith(fontSize: 12, color: const Color(0xFFCBD5E1)),
            overflow: TextOverflow.ellipsis,
          ),
          const Divider(color: line, height: 24),
          Text('DELETED', style: label),
          const SizedBox(height: 6),
          Text(formatDate(item.trashed.toInt()), style: mono.copyWith(fontSize: 12, color: muted)),
          const SizedBox(height: 16),
          Wrap(spacing: 8, runSpacing: 8, children: [
            OutlinedButton.icon(
              onPressed: busy ? null : onRestore,
              icon: const Icon(Icons.restore, size: 15),
              label: const Text('RESTORE', style: TextStyle(fontSize: 12, letterSpacing: 1.2)),
              style: OutlinedButton.styleFrom(
                foregroundColor: accent,
                backgroundColor: accent.withValues(alpha: 0.06),
                side: BorderSide(color: accent.withValues(alpha: 0.3)),
                padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 12),
                shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(6)),
              ),
            ),
            OutlinedButton.icon(
              onPressed: busy ? null : onDelete,
              icon: const Icon(Icons.delete_forever_outlined, size: 15),
              label: const Text('DELETE FOREVER', style: TextStyle(fontSize: 12, letterSpacing: 1.2)),
              style: OutlinedButton.styleFrom(
                foregroundColor: danger,
                side: BorderSide(color: danger.withValues(alpha: 0.4)),
                padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 12),
                shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(6)),
              ),
            ),
          ]),
        ],
      ),
    );
  }
}

/// Asks before something is deleted for good; true to go ahead. Same look as the category delete dialog.
class _Confirm extends StatelessWidget {
  const _Confirm({required this.title, required this.name, required this.text, required this.button});
  final String title, name, text, button;

  @override
  Widget build(BuildContext context) => Dialog(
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
                Text(title, style: label.copyWith(color: danger, fontWeight: FontWeight.w600)),
                const SizedBox(height: 8),
                Text(name, style: mono.copyWith(fontSize: 18, fontWeight: FontWeight.bold), overflow: TextOverflow.ellipsis),
                const SizedBox(height: 14),
                Text(text, style: const TextStyle(fontSize: 13, color: muted, height: 1.4)),
                const SizedBox(height: 18),
                Wrap(alignment: WrapAlignment.end, spacing: 8, runSpacing: 8, crossAxisAlignment: WrapCrossAlignment.center, children: [
                  TextButton(
                    onPressed: () => Navigator.of(context).pop(false),
                    style: TextButton.styleFrom(foregroundColor: muted),
                    child: const Text('CANCEL', style: TextStyle(letterSpacing: 1.4)),
                  ),
                  FilledButton.icon(
                    onPressed: () => Navigator.of(context).pop(true),
                    icon: const Icon(Icons.delete_forever_outlined, size: 16),
                    label: Text(button, style: const TextStyle(letterSpacing: 1.4)),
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
