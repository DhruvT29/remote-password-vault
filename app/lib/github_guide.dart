import 'package:flutter/material.dart';

import 'devices.dart' show PanelFrame, panelPrimaryButton;
import 'ui.dart';

/// Step by step: a GitHub account, a private repository and a token for sync, then the setup in this app.
Future<void> showGithubGuide(BuildContext context) => showDialog<void>(
  context: context,
  barrierColor: Colors.black.withValues(alpha: 0.75),
  builder: (context) => PanelFrame(
    kicker: 'SYNC SETUP GUIDE',
    title: 'Set up GitHub for sync',
    width: 560,
    onClose: () => Navigator.pop(context),
    actions: [
      panelPrimaryButton('DONE', Icons.check, () => Navigator.pop(context)),
    ],
    child: _body(),
  ),
);

// Steps are numbered across the parts, so "step 9" means the same thing everywhere.
Widget _body() {
  var n = 0;
  return Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      for (final (i, (part, steps)) in _guide.indexed) ...[
        if (i > 0) const SizedBox(height: 22),
        Text(
          part,
          style: label.copyWith(color: accent, fontWeight: FontWeight.w600),
        ),
        const SizedBox(height: 10),
        for (final step in steps) _step(++n, step),
      ],
      const SizedBox(height: 22),
      const Text(
        'GitHub only ever sees encrypted files: their names, sizes and times, never what is inside.',
        style: TextStyle(color: muted, fontSize: 12, height: 1.4),
      ),
    ],
  );
}

Widget _step(int n, String text) => Padding(
  padding: const EdgeInsets.only(bottom: 10),
  child: Row(
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      SizedBox(
        width: 30,
        child: Text('$n.', style: mono.copyWith(color: accent, fontSize: 13)),
      ),
      Expanded(
        child: Text(text, style: const TextStyle(fontSize: 13, height: 1.45)),
      ),
    ],
  ),
);

const _guide = [
  (
    '1 · A GITHUB ACCOUNT',
    [
      'In a web browser, open github.com and choose Sign up. (Already have an account? Sign in and go to part 2.)',
      'Enter your email address, a password and a username, then type in the code GitHub emails you.',
      'Recommended: turn on two-factor authentication. Profile picture (top right) → Settings → Password and authentication.',
    ],
  ),
  (
    '2 · A PRIVATE REPOSITORY FOR THE SYNC FILES',
    [
      'Click + (top right) → New repository.',
      'Name it, for example vault-sync. Choose Private. Leave everything else as it is and click Create repository.',
      'Note its full name, owner/name, for example yourname/vault-sync. It is the part of the address after github.com/.',
    ],
  ),
  (
    '3 · AN ACCESS TOKEN FOR THAT REPOSITORY ONLY',
    [
      'Profile picture → Settings → Developer settings (at the bottom of the left menu) → Personal access tokens → Fine-grained tokens → Generate new token.',
      'Token name: Remote Password Vault. Expiration: pick a date. When it expires, sync stops until you enter a new token.',
      'Repository access: Only select repositories, then pick vault-sync.',
      'Permissions → Repository permissions → Contents: Read and write. Leave everything else as it is.',
      'Click Generate token and copy the token straight away. GitHub shows it only once.',
    ],
  ),
  (
    '4 · IN THIS APP',
    [
      'Open the vault on your PC and go to the SYNC tab.',
      'Repository: type owner/name. Access token: paste the token. Click SAVE.',
      'Click SYNC NOW. A line like "SENT 12 · RECEIVED 0" means it works; an error says what to fix (for example the token was refused, or the repository was not found).',
      'Your phone gets the repository and token from the PC, so you need not type them twice. Phone linked after this setup? It already has them. Linked before? Unlock the vault on both, on the same Wi-Fi, until the phone\'s SYNC tab shows a Wi-Fi sync. Or type them on the phone\'s SYNC tab.',
      'Lost the token or it expired? Make a new one (part 3), then press CHANGE here and enter it.',
    ],
  ),
];
