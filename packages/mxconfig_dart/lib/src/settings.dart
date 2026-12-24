/// The settings API, split by `mxconfig.dart` and `testing.dart`.
library;

import 'dart:async';
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart'
    as frb show Int64List;

import 'runtime.dart';
import 'rust/api.dart';
import 'rust/api/source.dart' as source;
import 'rust/api/source.dart' show DetachCause;

export 'rust/api.dart'
    show Change, Describe, Diagnostic, GroupInfo, KeyInfo, MxconfigException;
export 'rust/api/source.dart' show DetachCause;

part 'source.dart';

/// An open namespace.
class Settings {
  Settings._(this._inner, this._source) : namespace = _inner.namespace();

  final MxSettings _inner;
  final _Source _source;
  final String namespace;

  /// The app the daemon checks manifests for, such as `org.example.player`.
  ///
  /// Needed only by an app that reads shared settings and does not open
  /// exactly one app namespace of its own. Set it before the first open.
  static String? appId;

  /// Open a namespace with [schema], the one this app was built with.
  static Future<Settings> open(String namespace,
      {required String schema, String? libraryPath}) async {
    await ensureInitialized(libraryPath);
    final from = _Source.standard;
    if (appId case final app?) from.rust.setApp(app: app);
    from.rust.embed(namespace: namespace, schema: schema);
    return from.open(from.rust.request(namespace: namespace));
  }

  /// Fail unless [manifestToml] grants the access.
  void authorize(String manifestToml, {bool write = false}) =>
      _inner.authorize(manifestToml: manifestToml, write: write);

  /// Raised by each batch of changes. A daemon restart starts it over.
  int get revision => _inner.revision().toInt();

  /// The value of [key], or `null` when it is unset.
  String? getString(String key) => _inner.getString(key: key);

  int? getInt(String key) => _inner.getInt(key: key)?.toInt();

  double? getDouble(String key) => _inner.getDouble(key: key);

  bool? getBool(String key) => _inner.getBool(key: key);

  /// The value as TOML text. Used for arrays and maps.
  String? getToml(String key) => _inner.getToml(key: key);

  /// An array of strings or datetimes, or `null` when it is unset or isn't one.
  List<String>? getStrings(String key) => _inner.getStrings(key: key);

  List<int>? getInts(String key) => _inner.getInts(key: key)?.inner;

  List<double>? getDoubles(String key) => _inner.getDoubles(key: key);

  List<bool>? getBools(String key) => _inner.getBools(key: key);

  /// Write [value] to [key]. The new value arrives on [watch], and a
  /// failure on [watchWriteFailed].
  void setString(String key, String value) =>
      edit().setString(key, value).write();

  void setInt(String key, int value) => edit().setInt(key, value).write();

  void setDouble(String key, double value) =>
      edit().setDouble(key, value).write();

  void setBool(String key, bool value) => edit().setBool(key, value).write();

  void setStrings(String key, List<String> values) =>
      edit().setStrings(key, values).write();

  void setInts(String key, List<int> values) =>
      edit().setInts(key, values).write();

  void setDoubles(String key, List<double> values) =>
      edit().setDoubles(key, values).write();

  void setBools(String key, List<bool> values) =>
      edit().setBools(key, values).write();

  /// Write a TOML value such as `35` or `[1, 2]` to [key].
  /// Throws if [value] isn't TOML.
  void setToml(String key, String value) => edit().setToml(key, value).write();

  /// Unset [key], so a lower layer or the default applies.
  void clear(String key) => edit().clear(key).write();

  /// Edits to several keys, written together as one batch.
  SettingsEdit edit() => SettingsEdit._(this);

  /// Start a write, then send it on.
  void _write(void Function() start) {
    start();
    _source.drain();
  }

  /// The bytes of asset [id], or `null` when nothing sets it.
  Uint8List? asset(String id) => _inner.asset(id: id);

  /// Write the user's copy of asset [id].
  void setAsset(String id, Uint8List bytes) =>
      _write(() => _inner.setAsset(id: id, bytes: bytes));

  /// Copy the file at [path] as the user's copy of asset [id].
  /// Throws if it can't be opened.
  void setAssetFromFile(String id, String path) =>
      _write(() => _inner.setAssetFile(id: id, path: path));

  /// Remove the user's copy of asset [id], so a lower layer applies.
  void removeAsset(String id) => _write(() => _inner.removeAsset(id: id));

  /// Problems found while opening, migrating and reading.
  List<Diagnostic> get diagnostics => _inner.diagnostics();

  /// The schema, for settings UIs.
  Describe get describe => _inner.describe();

  /// Every value and asset change to this namespace.
  Stream<_Event> get _events =>
      _source._events.stream.where((e) => e.namespace == namespace);

  /// Every change to the namespace.
  Stream<Change> watch() => watchTyped((change) => change, (_) => null);

  /// Every change, decoded by [values] and [assets]. Others are dropped.
  Stream<T> watchTyped<T>(
          T? Function(Change) values, T? Function(String) assets) =>
      _events
          .map((e) => e.change != null ? values(e.change!) : assets(e.asset!))
          .where((typed) => typed != null)
          .cast<T>();

  /// The id of each asset whose file changed.
  Stream<String> watchAssets() => watchTyped((_) => null, (id) => id);

  /// Fires when this handle stops following its namespace, saying why.
  Stream<DetachCause> watchDetached() => _source._detached.stream
      .where((detached) => detached.$1 == namespace)
      .map((detached) => detached.$2);

  /// Fires for each write to this namespace that failed.
  Stream<WriteFailure> watchWriteFailed() => _source._failed.stream
      .where((failed) => failed.$1 == namespace)
      .map((failed) => failed.$2);

  /// What this handle holds, and whether it can write. Check it once opened.
  SettingsState get state => SettingsState._of(_inner.state());

  /// Release the native handle. Its subscription ends once no handle needs it.
  void dispose() {
    _inner.dispose();
    _source.drain();
  }
}

/// Open [schemaToml] over [userDir] alone, on a source of its own. For tests.
Future<Settings> openIn({
  required String userDir,
  required String schemaToml,
  String? libraryPath,
}) async {
  await ensureInitialized(libraryPath);
  final from = _Source(source.MxSource.withUserDir(userDir: userDir));
  final inner = from.rust.openSchema(schemaToml: schemaToml);
  // Draining once starts watching the namespace's files.
  from.drain();
  return Settings._(inner, from);
}

/// Send later [Settings.open] calls, and so generated clients, to [userDir]
/// alone. For tests.
Future<void> useUserDir(String userDir, {String? libraryPath}) async {
  await ensureInitialized(libraryPath);
  _Source.standard = _Source(source.MxSource.withUserDir(userDir: userDir));
}

/// Edits to several keys, written together by [write]. Each edit writes once.
class SettingsEdit {
  SettingsEdit._(this._settings);

  final Settings _settings;
  final MxEdits _edits = MxEdits();

  SettingsEdit setString(String key, String value) =>
      this.._edits.setString(key: key, value: value);

  SettingsEdit setInt(String key, int value) =>
      this.._edits.setInt(key: key, value: value);

  SettingsEdit setDouble(String key, double value) =>
      this.._edits.setDouble(key: key, value: value);

  SettingsEdit setBool(String key, bool value) =>
      this.._edits.setBool(key: key, value: value);

  SettingsEdit setStrings(String key, List<String> values) =>
      this.._edits.setStrings(key: key, values: values);

  SettingsEdit setInts(String key, List<int> values) =>
      this.._edits.setInts(key: key, values: frb.Int64List.fromList(values));

  SettingsEdit setDoubles(String key, List<double> values) =>
      this.._edits.setDoubles(key: key, values: values);

  SettingsEdit setBools(String key, List<bool> values) =>
      this.._edits.setBools(key: key, values: values);

  /// Set a TOML value such as `35` or `[1, 2]`. Throws if [value] isn't TOML.
  SettingsEdit setToml(String key, String value) =>
      this.._edits.setToml(key: key, value: value);

  SettingsEdit clear(String key) => this.._edits.clear(key: key);

  /// Write the edits as one batch. The result arrives as changes, or one
  /// failed write.
  void write() {
    _settings._write(() => _settings._inner.write(edits: _edits));
    _edits.dispose();
  }
}

/// A write that failed: why, and what it touched.
final class WriteFailure {
  const WriteFailure._(this.error, this.current, this.asset);

  final MxconfigException error;

  /// The value each key the write touched holds now.
  final List<Change> current;

  /// The asset the write touched, if it wrote one.
  final String? asset;
}

/// What a handle holds, and whether it can write.
sealed class SettingsState {
  const SettingsState();

  static SettingsState _of(MxState state) => switch (state.kind) {
        MxStateKind.live => const LiveState(),
        MxStateKind.readOnly => ReadOnlyState(state.version!),
        MxStateKind.defaults =>
          DefaultsState(state.unserved!, served: state.version),
        MxStateKind.detached => DetachedState(state.detach!),
      };
}

/// The namespace's real values. Writes can go through.
final class LiveState extends SettingsState {
  const LiveState();
}

/// Real values, but schema version [holder] holds the namespace. Writes fail.
final class ReadOnlyState extends SettingsState {
  const ReadOnlyState(this.holder);

  final int holder;
}

/// The schema's defaults, because no daemon serves the namespace. Writes fail.
final class DefaultsState extends SettingsState {
  const DefaultsState(this.why, {this.served});

  final Unserved why;

  /// The version mxconfigd serves, when [why] is [Unserved.version].
  final int? served;
}

/// No longer following the namespace. The last values stay. Writes fail.
final class DetachedState extends SettingsState {
  const DetachedState(this.cause);

  final DetachCause cause;
}

/// Why a shared namespace holds its schema defaults.
typedef Unserved = MxUnserved;
