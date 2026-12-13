import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'github_guide.dart';
import 'devices.dart' show PanelFrame, cardBg, panelCancelButton, panelDecoration, panelPrimaryButton;
import 'ui.dart';
import 'vault_api.dart' as rpv;

// What the last sync did, and whether one is running now. Module-level because the page is rebuilt after every
// sync that changes something (notifyVaultChanged), and a sync can outlive the page that started it.
rpv.SyncResult? _lastResult;
final _running = ValueNotifier<bool>(false);

/// Runs one sync. Anything it received or any conflict it found reloads the open page.
Future<rpv.SyncResult> _sync() async {
  _running.value = true;
  try {
    final r = await rpv.syncNow();
    _lastResult = r;
    if (r.received > 0 || r.conflicts > 0) notifyVaultChanged();
    return r;
  } finally {
    _running.value = false;
  }
}

// Wi-Fi sync (F8b): runs in Rust from unlock to lock. Module-level for the same reason as the sync result above.
// shortcut: the card shows only the latest Wi-Fi sync, not a history; upgrade if the owner wants a log.
StreamSubscription<rpv.SyncResult>? _wifiSub;
final _wifiOn = ValueNotifier<bool>(false);
final _wifiNote = ValueNotifier<String?>(null); // why it isn't running, if it isn't
final _wifiLast = ValueNotifier<({int at, rpv.SyncResult result})?>(null);
const _wifiLock = MethodChannel('rpv/wifi'); // Android's multicast lock, which mDNS needs while listening
bool get _android => !kIsWeb && defaultTargetPlatform == TargetPlatform.android;

Future<void> _startWifi(BuildContext context) async {
  _stopWifi();
  try {
    if (_android) await _wifiLock.invokeMethod('acquire');
    _wifiSub = rpv.wifiStart().listen((r) {
      _wifiLast.value = (at: DateTime.now().millisecondsSinceEpoch ~/ 1000, result: r);
      if (r.received == 0 && r.conflicts == 0) return;
      notifyVaultChanged();
      if (context.mounted && r.conflicts > 0) _conflictToast(context, r.conflicts);
    }, onError: (Object e) => _stopWifi(note: errorText(e)));
    _wifiOn.value = true;
  } catch (e) {
    _stopWifi(note: errorText(e)); // quiet: the Sync page says why
  }
}

void _stopWifi({String? note}) {
  _wifiSub?.cancel();
  _wifiSub = null;
  rpv.wifiStop();
  if (_android) _wifiLock.invokeMethod('release').catchError((_) {});
  _wifiOn.value = false;
  _wifiNote.value = note;
}

void _conflictToast(BuildContext context, int n) => toast(context, '${_plural(n, 'conflict')} to pick: see Sync', icon: Icons.call_split);

String _plural(int n, String one) => n == 1 ? '$n $one' : '$n ${one}s';

String _resultLine(rpv.SyncResult r) => 'SENT ${r.sent} · RECEIVED ${r.received} · ${_plural(r.conflicts, 'conflict').toUpperCase()}';

/// Sync through GitHub (F8, FEATURES 11, 13): set up the repository, Sync now, and pick a version for conflicts.
class SyncPage extends StatefulWidget {
  const SyncPage({super.key});

  @override
  State<SyncPage> createState() => SyncPageState();
}

class SyncPageState extends State<SyncPage> {
  String? _repo, _error, _setupError;
  int? _lastSync;
  List<rpv.ConflictCard> _conflicts = [];
  bool _loaded = false, _changing = false, _saving = false;
  final _repoField = TextEditingController();
  final _tokenField = TextEditingController();

  @override
  void initState() {
    super.initState();
    _load();
  }

  @override
  void dispose() {
    _repoField.dispose();
    _tokenField.dispose();
    super.dispose();
  }

  Future<void> _load() async {
    try {
      final repo = await rpv.githubRepoName();
      final last = await rpv.lastSyncTime();
      final conflicts = await rpv.syncConflicts();
      if (!mounted) return;
      setState(() {
        _repo = repo;
        _lastSync = last?.toInt();
        _conflicts = conflicts;
        _loaded = true;
      });
    } catch (_) {
      // Locked meanwhile: Home is already taking us back to the login.
    }
  }

  void _change() => setState(() {
        _changing = true;
        _setupError = null;
        _repoField.text = _repo ?? '';
        _tokenField.clear();
      });

  Future<void> _save() async {
    if (_saving) return;
    setState(() {
      _saving = true;
      _setupError = null;
    });
    try {
      await rpv.setGithubSync(repo: _repoField.text, token: _tokenField.text);
      _tokenField.clear(); // never shown back
      _repoField.clear();
      if (!mounted) return;
      setState(() => _changing = false);
      toast(context, 'Repository saved');
      await _load();
    } catch (e) {
      if (mounted) setState(() => _setupError = errorText(e));
    }
    if (mounted) setState(() => _saving = false);
  }

  Future<void> _syncNow() async {
    setState(() => _error = null);
    try {
      await _sync();
    } catch (e) {
      if (mounted) setState(() => _error = errorText(e));
    }
    if (mounted) await _load();
  }

  Future<void> _pick(rpv.ConflictCard c) async {
    final kept = await showDialog<String>(
      context: context,
      barrierDismissible: false,
      barrierColor: Colors.black.withValues(alpha: 0.75),
      builder: (_) => _ConflictDialog(c),
    );
    if (kept == null) return;
    if (mounted) toast(context, kept);
    notifyVaultChanged(); // the picked version replaces the other everywhere once synced
  }

  @override
  Widget build(BuildContext context) {
    if (!_loaded) return const SizedBox();
    return LayoutBuilder(builder: (context, box) {
      final wide = box.maxWidth >= 640;
      return Align(
        alignment: Alignment.topCenter,
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 760),
          child: ListView(
            padding: EdgeInsets.all(wide ? 24 : 16),
            children: [
              Text('SYNC', style: label.copyWith(color: accent.withValues(alpha: 0.7))),
              const SizedBox(height: 6),
              Text('Sync through GitHub', style: mono.copyWith(fontSize: 22, fontWeight: FontWeight.bold)),
              const SizedBox(height: 22),
              _card(_repoCard()),
              const SizedBox(height: 12),
              _card(_syncCard()),
              const SizedBox(height: 12),
              _card(_wifiCard()),
              if (_conflicts.isNotEmpty) ...[const SizedBox(height: 12), _card(_conflictsCard())],
              const SizedBox(height: 16),
              Text('SYNC FILES ARE ENCRYPTED: GITHUB SEES ONLY THEIR NAMES AND SIZES', style: label),
            ],
          ),
        ),
      );
    });
  }

  Widget _card(Widget child) => Container(
        padding: const EdgeInsets.all(16),
        decoration: BoxDecoration(color: cardBg, borderRadius: BorderRadius.circular(12), border: Border.all(color: line)),
        child: child,
      );

  Widget _repoCard() {
    final setUp = _repo != null && !_changing;
    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      Row(children: [
        Expanded(child: Text('GITHUB REPOSITORY', style: label)),
        TextButton.icon(
          onPressed: () => showGithubGuide(context),
          style: TextButton.styleFrom(foregroundColor: accent),
          icon: const Icon(Icons.menu_book_outlined, size: 16),
          label: const Text('SETUP GUIDE', style: TextStyle(letterSpacing: 1.4)),
        ),
      ]),
      const SizedBox(height: 8),
      if (setUp)
        Wrap(spacing: 12, runSpacing: 8, crossAxisAlignment: WrapCrossAlignment.center, children: [
          const Icon(Icons.cloud_done_outlined, size: 20, color: accent),
          Text(_repo!, style: mono.copyWith(fontSize: 15, fontWeight: FontWeight.bold)),
          const Pill('Token saved', accent),
          TextButton(
            onPressed: _change,
            style: TextButton.styleFrom(foregroundColor: accent),
            child: const Text('CHANGE', style: TextStyle(letterSpacing: 1.4)),
          ),
        ])
      else ...[
        TextField(
          controller: _repoField,
          autocorrect: false,
          enableSuggestions: false,
          autofillHints: null,
          style: const TextStyle(fontSize: 14),
          decoration: panelDecoration('Repository, as owner/name'),
        ),
        const SizedBox(height: 10),
        TextField(
          controller: _tokenField,
          obscureText: true,
          autocorrect: false,
          enableSuggestions: false,
          autofillHints: null,
          keyboardType: TextInputType.visiblePassword,
          onSubmitted: (_) => _save(),
          style: const TextStyle(fontSize: 14),
          decoration: panelDecoration('Access token'),
        ),
        const SizedBox(height: 10),
        const Text(
          'Use a fine-grained token limited to that one private repository, with Contents set to read and write. '
          'It is stored encrypted in the vault and never shown again.',
          style: TextStyle(color: muted, fontSize: 12, height: 1.4),
        ),
        if (_setupError != null) ...[
          const SizedBox(height: 10),
          Text(_setupError!.toUpperCase(), style: mono.copyWith(fontSize: 11, letterSpacing: 1.2, color: danger)),
        ],
        const SizedBox(height: 12),
        Wrap(spacing: 10, children: [
          panelPrimaryButton('SAVE', Icons.check, _saving ? null : _save),
          if (_changing) panelCancelButton('CANCEL', _saving ? null : () => setState(() {
                _changing = false;
                _tokenField.clear(); // never kept around
              })),
        ]),
      ],
    ]);
  }

  Widget _syncCard() => ValueListenableBuilder<bool>(
        valueListenable: _running,
        builder: (context, running, _) {
          final r = _lastResult;
          return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
            Text('SYNC', style: label),
            const SizedBox(height: 12),
            Align(
              alignment: Alignment.centerLeft,
              child: panelPrimaryButton(running ? 'SYNCING' : 'SYNC NOW', running ? Icons.hourglass_top : Icons.sync, _repo == null || running ? null : _syncNow),
            ),
            const SizedBox(height: 12),
            if (r != null) Text(_resultLine(r), style: mono.copyWith(fontSize: 12, letterSpacing: 1.2, color: accent)),
            if (_error != null) Text(_error!.toUpperCase(), style: mono.copyWith(fontSize: 11, letterSpacing: 1.2, color: danger)),
            const SizedBox(height: 6),
            Text(_lastSync == null ? 'NEVER SYNCED' : 'LAST SYNCED ${formatDate(_lastSync!).toUpperCase()}', style: label),
          ]);
        },
      );

  Widget _wifiCard() => ListenableBuilder(
        listenable: Listenable.merge([_wifiOn, _wifiNote, _wifiLast]),
        builder: (context, _) {
          final last = _wifiLast.value, note = _wifiNote.value;
          return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
            Text('WI-FI', style: label),
            const SizedBox(height: 12),
            Row(children: [
              Icon(Icons.wifi, size: 20, color: _wifiOn.value ? accent : faint),
              const SizedBox(width: 10),
              Expanded(
                child: Text(_wifiOn.value ? 'On while unlocked' : 'Off${note == null ? '' : ': $note'}', style: const TextStyle(fontSize: 14)),
              ),
            ]),
            const SizedBox(height: 8),
            const Text(
              'Linked devices on the same Wi-Fi sync with each other directly while both are unlocked.',
              style: TextStyle(color: muted, fontSize: 12, height: 1.4),
            ),
            const SizedBox(height: 12),
            if (last != null) Text(_resultLine(last.result), style: mono.copyWith(fontSize: 12, letterSpacing: 1.2, color: accent)),
            const SizedBox(height: 6),
            Text(last == null ? 'NO WI-FI SYNC YET' : 'LAST WI-FI SYNC ${formatDate(last.at).toUpperCase()}', style: label),
          ]);
        },
      );

  Widget _conflictsCard() => Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        Text(_plural(_conflicts.length, 'conflict').toUpperCase(), style: label.copyWith(color: danger)),
        const SizedBox(height: 4),
        for (final c in _conflicts)
          Padding(
            padding: const EdgeInsets.only(top: 8),
            child: Row(children: [
              const Icon(Icons.call_split, size: 18, color: danger),
              const SizedBox(width: 10),
              Expanded(child: Text('${c.mine.name}: changed on two devices', style: const TextStyle(fontSize: 14))),
              const SizedBox(width: 8),
              TextButton(
                onPressed: () => _pick(c),
                style: TextButton.styleFrom(foregroundColor: accent),
                child: const Text('PICK', style: TextStyle(letterSpacing: 1.4)),
              ),
            ]),
          ),
      ]);
}

/// Both versions of an entry changed on two devices, side by side (stacked on a phone). Pops with a message once one is kept.
class _ConflictDialog extends StatefulWidget {
  const _ConflictDialog(this.card);
  final rpv.ConflictCard card;

  @override
  State<_ConflictDialog> createState() => _ConflictDialogState();
}

class _ConflictDialogState extends State<_ConflictDialog> {
  String? _status;
  bool _busy = false;

  Future<void> _keep(bool theirs) async {
    setState(() {
      _busy = true;
      _status = null;
    });
    try {
      await rpv.resolveSyncConflict(id: widget.card.id, keepTheirs: theirs);
      if (mounted) Navigator.pop(context, theirs ? 'Kept the other device\'s version' : 'Kept this device\'s version');
    } catch (e) {
      if (mounted) {
        setState(() {
          _busy = false;
          _status = errorText(e);
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final c = widget.card;
    Widget side(bool theirs) => _Side(
          id: c.id,
          theirs: theirs,
          side: theirs ? c.theirs : c.mine,
          busy: _busy,
          onKeep: () => _keep(theirs),
          onError: (e) => setState(() => _status = e),
        );
    return PanelFrame(
      kicker: 'CHANGED ON TWO DEVICES',
      title: c.mine.name,
      width: 760,
      onClose: _busy ? null : () => Navigator.pop(context),
      status: _status,
      actions: [panelCancelButton('DECIDE LATER', _busy ? null : () => Navigator.pop(context))],
      child: LayoutBuilder(
        builder: (_, box) => box.maxWidth >= 560
            ? Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
                Expanded(child: side(false)),
                const SizedBox(width: 16),
                Expanded(child: side(true)),
              ])
            : Column(children: [side(false), const SizedBox(height: 16), side(true)]),
      ),
    );
  }
}

/// One version: its fields, the password behind an eye (fetched from Rust only when first revealed), and KEEP THIS ONE.
class _Side extends StatefulWidget {
  const _Side({required this.id, required this.theirs, required this.side, required this.busy, required this.onKeep, required this.onError});
  final String id;
  final bool theirs, busy;
  final rpv.ConflictSide side;
  final VoidCallback onKeep;
  final ValueChanged<String> onError;

  @override
  State<_Side> createState() => _SideState();
}

class _SideState extends State<_Side> {
  String? _password; // null until the eye is first pressed
  bool _shown = false;

  Future<void> _reveal() async {
    if (_password == null) {
      try {
        _password = await rpv.conflictPassword(id: widget.id, theirs: widget.theirs);
      } catch (e) {
        if (mounted) widget.onError(errorText(e));
        return;
      }
    }
    if (mounted) setState(() => _shown = !_shown);
  }

  Widget _field(String name, String value) => Padding(
        padding: const EdgeInsets.only(bottom: 12),
        child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          Text(name.toUpperCase(), style: label),
          const SizedBox(height: 3),
          value.isEmpty
              ? const Text('-', style: TextStyle(color: faint, fontSize: 14))
              : Text(value, style: const TextStyle(fontSize: 14), maxLines: 6, overflow: TextOverflow.ellipsis),
        ]),
      );

  @override
  Widget build(BuildContext context) {
    final s = widget.side;
    return Container(
      padding: const EdgeInsets.all(16),
      decoration: BoxDecoration(
        color: background,
        borderRadius: BorderRadius.circular(8),
        border: Border.all(color: widget.theirs ? line : accent.withValues(alpha: 0.35)),
      ),
      child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        Text(widget.theirs ? 'FROM ANOTHER DEVICE' : 'ON THIS DEVICE', style: label.copyWith(color: widget.theirs ? muted : accent)),
        const SizedBox(height: 14),
        _field('Name', s.name),
        _field('Username', s.username),
        _field('Website', s.url),
        _field('Notes', s.notes),
        _field('Modified', formatDate(s.modified.toInt())),
        Text('PASSWORD', style: label),
        Row(children: [
          Expanded(
            child: Text(
              _shown ? _password! : '••••••••••••',
              style: mono.copyWith(fontSize: 14, color: _shown ? accent : muted),
              overflow: TextOverflow.ellipsis,
            ),
          ),
          IconButton(
            onPressed: _reveal,
            tooltip: _shown ? 'Hide password' : 'Show password',
            icon: Icon(_shown ? Icons.visibility_off_outlined : Icons.visibility_outlined, size: 18),
            color: faint,
          ),
        ]),
        const SizedBox(height: 6),
        panelPrimaryButton('KEEP THIS ONE', Icons.check, widget.busy ? null : widget.onKeep),
      ]),
    );
  }
}

/// Called by Home once after each unlock: starts Wi-Fi sync, and syncs with GitHub in the background if a
/// repository is set (FEATURES 11). Never blocks Home; problems are a quiet toast or note, never a dialog.
Future<void> syncAfterUnlock(BuildContext context) async {
  unawaited(_startWifi(context));
  try {
    if (await rpv.githubRepoName() == null) return;
    final r = await _sync();
    if (context.mounted && r.conflicts > 0) _conflictToast(context, r.conflicts);
  } catch (e) {
    if (context.mounted) toast(context, 'Sync: ${errorText(e)}', color: danger, icon: Icons.sync_problem);
  }
}

/// Called by Home when the vault locks. Uploading on lock happens in Rust (api/sync.rs), because auto-lock locks
/// there without Dart; this only forgets what the last sync reported and ends Wi-Fi sync (Rust also ends it with the session).
// shortcut: no upload when the app closes (Windows close, Android pause), only on lock and Sync now; upgrade with a
// bridge call that does what `upload_on_lock` does, called from Home's AppLifecycleListener.
void syncOnLock() {
  _lastResult = null;
  _wifiLast.value = null;
  _stopWifi();
}
