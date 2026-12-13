import 'dart:io';

import 'package:file_picker/file_picker.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:path_provider/path_provider.dart';

import 'settings.dart' show DialogFrame;
import 'ui.dart';
import 'vault_api.dart' as rpv;

// Backup, restore and the backup reminder (F9; FEATURES 14, 15, 23).

/// Shows [builder] over a dimmed backdrop; returns what it pops.
Future<T?> _show<T>(Widget Function(BuildContext) builder, BuildContext context) => showDialog<T>(
      context: context,
      barrierDismissible: false,
      barrierColor: Colors.black.withValues(alpha: 0.75),
      builder: builder,
    );

Future<void> showBackupDialog(BuildContext context) => _show<void>((_) => const _Backup(), context);

/// Restores from a `.rpvbak` file: lists what it would add, and adds what stays ticked.
Future<void> showRestoreDialog(BuildContext context) async {
  final restored = await _show<int>((_) => const _Restore(), context);
  if (restored != null && context.mounted) toast(context, '$restored ${restored == 1 ? 'item' : 'items'} restored');
}

/// Called by Home once after each unlock: the backup reminder (FEATURES 23), at most once a day.
Future<void> backupAfterUnlock(BuildContext context) async {
  int? last;
  try {
    if (!await rpv.backupDue()) return;
    last = (await rpv.lastBackupTime())?.toInt();
    await rpv.backupReminded();
  } catch (_) {
    return; // a failed check must never get in the way of unlocking
  }
  if (!context.mounted) return;
  final days = last == null ? null : (DateTime.now().millisecondsSinceEpoch ~/ 1000 - last) ~/ 86400;
  final backUp = await _show<bool>((_) => _Reminder(days), context);
  if (backUp == true && context.mounted) await showBackupDialog(context);
}

class _Reminder extends StatelessWidget {
  const _Reminder(this.days);
  final int? days;

  @override
  Widget build(BuildContext context) => DialogFrame(
        tag: 'REMINDER',
        title: 'Time for a backup',
        status: null,
        busy: false,
        action: 'BACK UP NOW',
        cancel: 'LATER',
        onAction: () => Navigator.of(context).pop(true),
        children: [
          Text(days == null ? 'NO BACKUP YET' : 'LAST BACKUP ${days == 1 ? '1 DAY' : '$days DAYS'} AGO', style: label.copyWith(color: accent)),
          const SizedBox(height: 12),
          const Text('The vault has changed since. A backup keeps a copy you can restore if this device is lost.',
              style: TextStyle(fontSize: 12, color: muted)),
        ],
      );
}

class _Backup extends StatefulWidget {
  const _Backup();

  @override
  State<_Backup> createState() => _BackupState();
}

class _BackupState extends State<_Backup> {
  int? _last;
  bool _busy = false, _done = false;
  ({String text, bool error})? _status;

  @override
  void initState() {
    super.initState();
    _loadLast();
  }

  Future<void> _loadLast() async {
    try {
      final last = (await rpv.lastBackupTime())?.toInt();
      if (mounted) setState(() => _last = last);
    } catch (e) {
      if (mounted) setState(() => _status = (text: errorText(e), error: true));
    }
  }

  Future<void> _backUp() async {
    if (_busy) return;
    setState(() {
      _busy = true;
      _status = (text: 'Backing up…', error: false);
    });
    File? temp;
    try {
      final n = DateTime.now();
      String two(int v) => '$v'.padLeft(2, '0');
      final name = 'vault-${n.year}-${two(n.month)}-${two(n.day)}.rpvbak';
      var saved = true;
      if (kIsWeb) {
        // shortcut: the web preview has no file system, so it only records the time.
        await rpv.makeBackup(path: '');
      } else {
        // Rust writes the (encrypted) file to the cache, then the save dialog copies it where you choose:
        // file_picker's saveFile takes bytes on every platform, and Android has no plain paths anyway.
        temp = File('${(await getTemporaryDirectory()).path}/$name');
        await rpv.makeBackup(path: temp.path);
        final saveTo = FilePicker.supportsSaveFileFromStream
            ? FilePicker.saveFileFromStream(fileName: name, data: temp.openRead().map(Uint8List.fromList))
            : FilePicker.saveFile(fileName: name, bytes: await temp.readAsBytes());
        saved = await saveTo != null;
      }
      if (saved) await rpv.backupSaved(); // only a delivered file counts, so a cancelled save leaves the reminder alone
      final last = (await rpv.lastBackupTime())?.toInt();
      if (!mounted) return;
      setState(() {
        _busy = false;
        _last = last;
        _done = saved;
        _status = saved ? (text: 'Backup saved', error: false) : (text: 'Not saved: no place chosen', error: true);
      });
    } catch (e) {
      if (mounted) {
        setState(() {
          _busy = false;
          _status = (text: errorText(e), error: true);
        });
      }
    } finally {
      try {
        if (temp != null && await temp.exists()) await temp.delete();
      } catch (_) {}
    }
  }

  @override
  Widget build(BuildContext context) => DialogFrame(
        tag: 'BACKUP',
        title: 'Back up the vault',
        status: _status,
        busy: _busy,
        action: 'BACK UP',
        cancel: _done ? 'CLOSE' : 'CANCEL',
        onAction: _backUp,
        children: [
          const Text(
            'A backup is one encrypted .rpvbak file that opens only on devices linked to this vault. '
            'Save it, then upload it to your Google Drive yourself: nothing is sent from here.',
            style: TextStyle(fontSize: 12, color: muted),
          ),
          const SizedBox(height: 18),
          Text('LAST BACKUP', style: label),
          const SizedBox(height: 8),
          Text(_last == null ? 'Never' : formatDate(_last!), style: mono.copyWith(fontSize: 13)),
        ],
      );
}

class _Restore extends StatefulWidget {
  const _Restore();

  @override
  State<_Restore> createState() => _RestoreState();
}

class _RestoreState extends State<_Restore> {
  String? _name, _path;
  List<rpv.BackupItem>? _items;
  final _ticked = <String>{};
  bool _busy = false;
  ({String text, bool error})? _status;

  @override
  void dispose() {
    FilePicker.clearTemporaryFiles(); // Android copied the file into the app cache; no-op elsewhere
    super.dispose();
  }

  Future<void> _choose() async {
    setState(() {
      _busy = true;
      _status = null;
    });
    try {
      // shortcut: the web preview has no file paths, so it needs no file and offers pretend sample items.
      final file = kIsWeb ? null : await FilePicker.pickFile(); // any extension: Drive may rename the file
      if (!kIsWeb && file?.path == null) return setState(() => _busy = false);
      final path = file?.path ?? '';
      setState(() => _status = (text: 'Reading the backup…', error: false));
      final items = await rpv.backupPreview(path: path);
      if (!mounted) return;
      setState(() {
        _busy = false;
        _name = file?.name ?? 'sample backup';
        _path = path;
        _items = items;
        _ticked
          ..clear()
          ..addAll([for (final i in items) if (!i.deletedSince) i.id]);
        _status = items.isEmpty ? (text: 'Nothing to restore: it is all in the vault already', error: false) : null;
      });
    } catch (e) {
      if (mounted) {
        setState(() {
          _busy = false;
          _status = (text: errorText(e), error: true);
        });
      }
    }
  }

  Future<void> _restore() async {
    if (_busy) return;
    if (_items == null) return setState(() => _status = (text: 'Choose a backup file first', error: true));
    if (_ticked.isEmpty) return setState(() => _status = (text: 'Tick what to restore', error: true));
    setState(() {
      _busy = true;
      _status = (text: 'Restoring…', error: false);
    });
    try {
      final n = await rpv.restoreFromBackup(path: _path!, ids: _ticked.toList());
      notifyVaultChanged();
      if (mounted) Navigator.of(context).pop(n);
    } catch (e) {
      if (mounted) {
        setState(() {
          _busy = false;
          _status = (text: errorText(e), error: true);
        });
      }
    }
  }

  Widget _row(rpv.BackupItem i) {
    final on = _ticked.contains(i.id);
    return InkWell(
      onTap: _busy ? null : () => setState(() => on ? _ticked.remove(i.id) : _ticked.add(i.id)),
      child: Row(children: [
        Checkbox(
          value: on,
          onChanged: _busy ? null : (_) => setState(() => on ? _ticked.remove(i.id) : _ticked.add(i.id)),
          activeColor: accent,
          checkColor: background,
          side: const BorderSide(color: faint, width: 1.5),
        ),
        Expanded(
          child: Padding(
            padding: const EdgeInsets.symmetric(vertical: 6),
            child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
              Text(i.name, style: const TextStyle(fontSize: 14), overflow: TextOverflow.ellipsis),
              if (i.deletedSince)
                Text('Deleted for good since this backup', style: mono.copyWith(fontSize: 10, color: danger)),
            ]),
          ),
        ),
        const SizedBox(width: 8),
        Pill(i.kind, i.deletedSince ? danger : accent),
      ]),
    );
  }

  @override
  Widget build(BuildContext context) {
    final items = _items;
    return DialogFrame(
      tag: 'RESTORE',
      title: 'Restore from a backup',
      status: _status,
      busy: _busy,
      action: 'RESTORE',
      onAction: _restore,
      children: [
        const Text(
          'Choose a .rpvbak file. It lists what it would add; nothing already in the vault is replaced. '
          'Untick anything you deleted on purpose.',
          style: TextStyle(fontSize: 12, color: muted),
        ),
        const SizedBox(height: 18),
        Text('BACKUP FILE', style: label),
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
            child: Text(_name ?? 'No file chosen',
                style: mono.copyWith(fontSize: 12, color: _name == null ? faint : Colors.white), overflow: TextOverflow.ellipsis),
          ),
        ]),
        if (items != null && items.isNotEmpty) ...[
          const SizedBox(height: 18),
          Row(children: [
            Text('${_ticked.length} OF ${items.length} TICKED', style: label),
            const Spacer(),
            TextButton(
              onPressed: _busy ? null : () => setState(() => _ticked.addAll(items.map((i) => i.id))),
              style: TextButton.styleFrom(foregroundColor: muted),
              child: const Text('ALL', style: TextStyle(letterSpacing: 1.4)),
            ),
            TextButton(
              onPressed: _busy ? null : () => setState(_ticked.clear),
              style: TextButton.styleFrom(foregroundColor: muted),
              child: const Text('NONE', style: TextStyle(letterSpacing: 1.4)),
            ),
          ]),
          const Divider(color: line, height: 1),
          for (final i in items) _row(i),
        ],
      ],
    );
  }
}
