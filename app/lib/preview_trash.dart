// Web preview only: the stand-in for src/rust/api/trash.dart. Password entries come from preview_vault.dart and
// images from preview_images.dart, so trashing in their tabs shows here and restoring brings them back.
import 'package:flutter_rust_bridge/flutter_rust_bridge.dart' show AnyhowException;
import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart' show PlatformInt64Util;

import 'preview_images.dart' show previewTrashedImages, previewRestoreImage, previewPurgeImage;
import 'preview_vault.dart';
import 'src/rust/api/trash.dart' show TrashItem;

export 'src/rust/api/trash.dart' show TrashItem;

Future<List<TrashItem>> trashItems() async => previewOpen(() => [
      for (final e in previewTrashedEntries())
        TrashItem(id: e.id, image: false, name: e.name, detail: e.detail, trashed: PlatformInt64Util.from(e.at)),
      for (final (id, name, detail, at) in previewTrashedImages())
        TrashItem(id: id, image: true, name: name, detail: detail, trashed: PlatformInt64Util.from(at)),
    ]..sort((a, b) => b.trashed.toInt().compareTo(a.trashed.toInt())));

Future<void> restoreItem({required String id}) async => previewOpen(() {
      if (previewHasTrashedEntry(id)) return previewRestoreEntry(id);
      previewRestoreImage(id);
    });

Future<void> deleteForever({required String id}) async => previewOpen(() {
      if (previewHasTrashedEntry(id)) return previewPurgeEntry(id);
      if (!previewTrashedImages().any((i) => i.$1 == id)) throw AnyhowException('move it to the trash first');
      previewPurgeImage(id);
    });

Future<int> emptyTrash() async => previewOpen(() {
      final entries = previewTrashedEntries();
      for (final e in entries) {
        previewPurgeEntry(e.id);
      }
      final images = previewTrashedImages();
      for (final i in images) {
        previewPurgeImage(i.$1);
      }
      return entries.length + images.length;
    });
