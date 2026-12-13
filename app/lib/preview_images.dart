// Web preview only: in-memory stand-in for src/rust/api/images.dart (see preview_vault.dart). Nothing is encrypted or saved.
import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter_rust_bridge/flutter_rust_bridge.dart' show AnyhowException;
import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart' show PlatformInt64Util;

import 'preview_vault.dart' show previewOpen;
import 'src/rust/api/images.dart' show ImageCard, ImageCategoryCard;

export 'src/rust/api/images.dart' show ImageCard, ImageCategoryCard;

int _now() => DateTime.now().millisecondsSinceEpoch ~/ 1000;
const _maxBytes = 10 * 1024 * 1024;

class _Image {
  _Image(this.name, this.category, this.bytes, int daysAgo)
      : pdf = bytes.length > 4 && String.fromCharCodes(bytes.take(4)) == '%PDF',
        created = _now() - 86400 * daysAgo,
        modified = _now() - 86400 * daysAgo;
  String name;
  String? category;
  final Uint8List bytes;
  final bool pdf;
  int created, modified;
  int? trashed; // when it went to the trash
}

var _nextId = 100; // ids stay unique after deletes
final _categories = <String, String>{'i1': 'Documents', 'i2': 'Travel', 'i3': 'Receipts'};
final _images = <String, _Image>{
  'm1': _Image('Passport photo page', 'i1', _gradient(480, 320, (0x1e, 0x3a, 0x8a), (0x22, 0xd3, 0xee)), 40),
  'm2': _Image('Rental agreement', 'i1', _pdf('Rental agreement'), 22),
  'm3': _Image('Hotel booking', 'i2', _gradient(360, 480, (0xa8, 0x55, 0xf7), (0xec, 0x48, 0x99)), 12),
  'm4': _Image('Boarding pass', 'i2', _gradient(480, 240, (0x00, 0x66, 0x33), (0x00, 0xff, 0x66)), 9),
  'm5': _Image('Electricity bill', 'i3', _gradient(400, 400, (0x78, 0x35, 0x0f), (0xfa, 0xcc, 0x15)), 5),
  'm6': _Image('Whiteboard sketch', null, _gradient(480, 320, (0x33, 0x41, 0x55), (0xf8, 0xfa, 0xfc)), 2),
  'm7': _Image('Old library card', 'i1', _gradient(400, 260, (0x47, 0x55, 0x69), (0x94, 0xa3, 0xb8)), 60)..trashed = _now() - 86400 * 4,
};

// For preview_trash.dart, so the Trash page shows and restores the same images as the Images tab.
List<(String, String, String, int)> previewTrashedImages() => [
      for (final MapEntry(key: id, value: m) in _images.entries)
        if (m.trashed != null) (id, m.name, '${m.pdf ? 'PDF' : 'PNG'} · ${(m.bytes.length / 1024).ceil()} KB', m.trashed!),
    ];
void previewRestoreImage(String id) => _images[id]!.trashed = null;
void previewPurgeImage(String id) => _images.remove(id);

ImageCard _card(String id, _Image m) => ImageCard(
      id: id,
      name: m.name,
      category: m.category,
      pdf: m.pdf,
      size: m.bytes.length,
      created: PlatformInt64Util.from(m.created),
      modified: PlatformInt64Util.from(m.modified),
    );

Future<List<ImageCard>> images() async => previewOpen(() => [
      for (final MapEntry(key: id, value: m) in _images.entries)
        if (m.trashed == null) _card(id, m),
    ]..sort((a, b) => a.name.toLowerCase().compareTo(b.name.toLowerCase())));

Future<Uint8List> imageBytes({required String id}) async => previewOpen(() => _images[id]!.bytes);

Future<String> addImage({required String name, required List<int> bytes, String? category}) async => previewOpen(() {
      if (name.trim().isEmpty) throw AnyhowException('an image needs a name');
      final b = Uint8List.fromList(bytes);
      final png = b.length > 8 && b[0] == 0x89 && b[1] == 0x50;
      final jpeg = b.length > 3 && b[0] == 0xFF && b[1] == 0xD8;
      final webp = b.length > 12 && String.fromCharCodes(b.sublist(8, 12)) == 'WEBP';
      final pdf = b.length > 4 && String.fromCharCodes(b.sublist(0, 4)) == '%PDF';
      if (!(png || jpeg || webp || pdf)) throw AnyhowException('only JPEG, PNG, WebP and PDF files can be added');
      if (pdf && b.length > _maxBytes) throw AnyhowException("PDFs over 10 MB can't be added");
      final id = 'm${_nextId++}';
      _images[id] = _Image(name.trim(), category, b, 0);
      return id;
    });

Future<void> updateImage({required String id, required String name, String? category}) async => previewOpen(() {
      if (name.trim().isEmpty) throw AnyhowException('an image needs a name');
      _images[id]!
        ..name = name.trim()
        ..category = category
        ..modified = _now();
    });

Future<void> trashImage({required String id}) async => previewOpen(() => _images[id]!.trashed = _now());

Future<List<ImageCategoryCard>> imageCategories() async => previewOpen(() => [
      for (final MapEntry(key: id, value: name) in _categories.entries)
        ImageCategoryCard(id: id, name: name, count: _images.values.where((m) => m.trashed == null && m.category == id).length),
    ]);

Future<String> addImageCategory({required String name}) async => previewOpen(() {
      _checkCategory(name, null);
      final id = 'i${_nextId++}';
      _categories[id] = name.trim();
      return id;
    });

Future<void> renameImageCategory({required String id, required String name}) async => previewOpen(() {
      _checkCategory(name, id);
      _categories[id] = name.trim();
    });

Future<void> deleteImageCategory({required String id}) async => previewOpen(() => _categories.remove(id));

void _checkCategory(String name, String? own) {
  if (name.trim().isEmpty) throw AnyhowException('a category needs a name');
  if (_categories.entries.any((c) => c.key != own && c.value.toLowerCase() == name.trim().toLowerCase())) {
    throw AnyhowException('there is already a category called "${name.trim()}"');
  }
}

// ---- sample files, made in code ----

/// A diagonal gradient with a soft ring, as a PNG.
Uint8List _gradient(int w, int h, (int, int, int) a, (int, int, int) b) {
  final raw = BytesBuilder();
  for (var y = 0; y < h; y++) {
    raw.addByte(0); // no filter
    for (var x = 0; x < w; x++) {
      final t = (x / w + y / h) / 2;
      final dx = x - w / 2, dy = y - h / 2;
      final ring = ((dx * dx + dy * dy) / (h * h / 9) - 1).abs() < 0.15 ? 60 : 0;
      int mix(int p, int q) => (p + (q - p) * t + ring).round().clamp(0, 255);
      raw..addByte(mix(a.$1, b.$1))..addByte(mix(a.$2, b.$2))..addByte(mix(a.$3, b.$3));
    }
  }
  final header = ByteData(13)
    ..setUint32(0, w)
    ..setUint32(4, h)
    ..setUint8(8, 8)
    ..setUint8(9, 2); // 8-bit RGB
  return (BytesBuilder()
        ..add([0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A])
        ..add(_chunk('IHDR', header.buffer.asUint8List()))
        ..add(_chunk('IDAT', _zlibStored(raw.toBytes())))
        ..add(_chunk('IEND', Uint8List(0))))
      .toBytes();
}

Uint8List _chunk(String type, Uint8List data) {
  final body = Uint8List.fromList([...type.codeUnits, ...data]);
  final out = ByteData(12 + data.length)..setUint32(0, data.length);
  final bytes = out.buffer.asUint8List()..setRange(4, 4 + body.length, body);
  out.setUint32(8 + data.length, _crc32(body));
  return bytes;
}

/// zlib without compression (stored blocks): fine for sample images.
Uint8List _zlibStored(Uint8List data) {
  final out = BytesBuilder()..add([0x78, 0x01]);
  for (var i = 0; i < data.length; i += 65535) {
    final n = data.length - i > 65535 ? 65535 : data.length - i;
    out
      ..addByte(i + n >= data.length ? 1 : 0)
      ..add([n & 255, n >> 8, ~n & 255, (~n >> 8) & 255])
      ..add(data.sublist(i, i + n));
  }
  var s1 = 1, s2 = 0;
  for (final v in data) {
    s1 = (s1 + v) % 65521;
    s2 = (s2 + s1) % 65521;
  }
  return (out..add((ByteData(4)..setUint32(0, (s2 << 16) | s1)).buffer.asUint8List())).toBytes();
}

int _crc32(List<int> data) {
  var c = 0xFFFFFFFF;
  for (final v in data) {
    c ^= v;
    for (var k = 0; k < 8; k++) {
      c = (c & 1) != 0 ? (c >> 1) ^ 0xEDB88320 : c >> 1;
    }
  }
  return c ^ 0xFFFFFFFF;
}

/// A one-page PDF with a line of text.
Uint8List _pdf(String text) {
  final stream = 'BT /F1 24 Tf 72 700 Td ($text) Tj ET';
  final objects = [
    '<< /Type /Catalog /Pages 2 0 R >>',
    '<< /Type /Pages /Kids [3 0 R] /Count 1 >>',
    '<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>',
    '<< /Length ${stream.length} >>\nstream\n$stream\nendstream',
    '<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>',
  ];
  final out = StringBuffer('%PDF-1.4\n');
  final offsets = <int>[];
  for (final (i, o) in objects.indexed) {
    offsets.add(out.length);
    out.write('${i + 1} 0 obj\n$o\nendobj\n');
  }
  final xref = out.length;
  out.write('xref\n0 ${objects.length + 1}\n0000000000 65535 f \n');
  for (final o in offsets) {
    out.write('${o.toString().padLeft(10, '0')} 00000 n \n');
  }
  out.write('trailer\n<< /Size ${objects.length + 1} /Root 1 0 R >>\nstartxref\n$xref\n%%EOF\n');
  return Uint8List.fromList(utf8.encode(out.toString()));
}
