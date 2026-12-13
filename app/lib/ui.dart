import 'package:flutter/material.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge.dart' show AnyhowException;

// Neon Vault's palette, sampled from its screenshots (DESIGN.md).
const accent = Color(0xFF00FF66);
const danger = Color(0xFFFF3366);
const background = Color(0xFF03070C);
const panel = Color(0xFF09101B);
const muted = Color(0xFF8A9BB2);
const faint = Color(0xFF425168);
const mono = TextStyle(fontFamily: 'IBM Plex Mono');
const line = Color(0xFF16202E); // card and field borders

/// The message of an error from Rust.
String errorText(Object e) => switch (e) {
      AnyhowException(:final message) => message,
      FormatException(:final message) => message,
      _ => '$e',
    };

const _months = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];

/// `13 Dec 2026, 14:05` from Unix seconds, in local time.
String formatDate(int seconds) {
  final d = DateTime.fromMillisecondsSinceEpoch(seconds * 1000);
  String two(int n) => '$n'.padLeft(2, '0');
  return '${d.day} ${_months[d.month - 1]} ${d.year}, ${two(d.hour)}:${two(d.minute)}';
}

/// Neon Vault's toast: small, bottom right (full width on a phone).
void toast(BuildContext context, String text,
    {Color color = accent, IconData icon = Icons.check_circle_outline, Duration duration = const Duration(seconds: 3)}) {
  final width = MediaQuery.sizeOf(context).width;
  ScaffoldMessenger.of(context)
    ..hideCurrentSnackBar()
    ..showSnackBar(SnackBar(
      duration: duration,
      behavior: SnackBarBehavior.floating,
      margin: EdgeInsets.fromLTRB(width > 600 ? width - 420 : 16, 0, 16, 16),
      backgroundColor: panel,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(8),
        side: BorderSide(color: color.withValues(alpha: 0.35)),
      ),
      content: Row(children: [
        Icon(icon, size: 16, color: color),
        const SizedBox(width: 10),
        Expanded(child: Text(text.toUpperCase(), style: mono.copyWith(color: color, fontSize: 11, letterSpacing: 1.4))),
      ]),
    ));
}

/// Neon Vault's tiny letter-spaced labels.
final label = mono.copyWith(fontSize: 9, letterSpacing: 2, color: faint);

/// `#rrggbb` from a category, or muted grey if it isn't one.
Color colourOf(String hex) {
  final v = int.tryParse(hex.replaceFirst('#', ''), radix: 16);
  return v == null || hex.length != 7 ? muted : Color(0xFF000000 | v);
}

class Pill extends StatelessWidget {
  const Pill(this.text, this.colour, {super.key});
  final String text;
  final Color colour;

  @override
  Widget build(BuildContext context) => Container(
        padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 2),
        decoration: BoxDecoration(
          color: colour.withValues(alpha: 0.1),
          borderRadius: BorderRadius.circular(20),
          border: Border.all(color: colour.withValues(alpha: 0.5)),
        ),
        child: Text(text.toUpperCase(), style: mono.copyWith(fontSize: 8, letterSpacing: 1.2, color: colour)),
      );
}

/// Bumped by any page or dialog that changes vault data (restore, import, sync...); Home rebuilds the open page.
final vaultChanged = ValueNotifier<int>(0);
void notifyVaultChanged() => vaultChanged.value++;

/// Placeholder for a page that isn't built yet.
class ComingSoon extends StatelessWidget {
  const ComingSoon(this.text, {super.key});
  final String text;

  @override
  Widget build(BuildContext context) => Center(child: Text(text.toUpperCase(), style: label.copyWith(fontSize: 11)));
}
