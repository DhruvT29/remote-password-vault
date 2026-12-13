// Web preview only: the stand-in for src/rust/api/trash.dart. Password entries come from
// preview_vault.dart, so trashing in the Passwords tab shows here and restoring brings them back.
import 'package:flutter_rust_bridge/flutter_rust_bridge.dart' show AnyhowException;
import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart' show PlatformInt64Util;

import 'preview_vault.dart';
import 'src/rust/api/trash.dart' show TrashItem;

export 'src/rust/api/trash.dart' show TrashItem;

// shortcut: pretend trashed images of its own; the lead wires these to preview_images.dart at the merge.
final _images = <TrashItem>[
  TrashItem(id: 'i1', image: true, name: 'Passport scan', detail: 'PDF · 412 KB',
      trashed: PlatformInt64Util.from(DateTime.now().millisecondsSinceEpoch ~/ 1000 - 86400 * 4)),
  TrashItem(id: 'i2', image: true, name: 'Holiday ticket', detail: 'PNG · 1.8 MB',
      trashed: PlatformInt64Util.from(DateTime.now().millisecondsSinceEpoch ~/ 1000 - 86400 * 20)),
];

Future<List<TrashItem>> trashItems() async => previewOpen(() => [
      for (final e in previewTrashedEntries())
        TrashItem(id: e.id, image: false, name: e.name, detail: e.detail, trashed: PlatformInt64Util.from(e.at)),
      ..._images,
    ]..sort((a, b) => b.trashed.toInt().compareTo(a.trashed.toInt())));

Future<void> restoreItem({required String id}) async => previewOpen(() {
      if (previewHasTrashedEntry(id)) return previewRestoreEntry(id);
      _images.removeWhere((i) => i.id == id);
    });

Future<void> deleteForever({required String id}) async => previewOpen(() {
      if (previewHasTrashedEntry(id)) return previewPurgeEntry(id);
      if (!_images.any((i) => i.id == id)) throw AnyhowException('move it to the trash first');
      _images.removeWhere((i) => i.id == id);
    });

Future<int> emptyTrash() async => previewOpen(() {
      final entries = previewTrashedEntries();
      for (final e in entries) {
        previewPurgeEntry(e.id);
      }
      final n = entries.length + _images.length;
      _images.clear();
      return n;
    });
