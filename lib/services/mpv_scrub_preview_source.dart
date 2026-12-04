import 'dart:async';
import 'dart:ffi';
import 'dart:io';
import 'dart:isolate';
import 'dart:typed_data';

import 'package:ffi/ffi.dart';

import '../media/media_part_timeline.dart';
import '../utils/app_logger.dart';
import 'scrub_preview_source.dart';

/// A lazily opened, silent libmpv instance for media without server previews.
/// Only one frame is decoded at a time; pointer movement replaces pending work.
class MpvScrubPreviewSource implements ScrubPreviewSource {
  MpvScrubPreviewSource({
    required this.uri,
    required this.headers,
    required this.onFrame,
    this.timeline,
    this.aspectRatio = 16 / 9,
    this.duration,
  });

  final String uri;
  final Map<String, String> headers;
  final void Function() onFrame;
  final MediaPartTimeline? timeline;
  final double aspectRatio;
  final Duration? duration;
  final Map<int, BytesScrubFrame> _cache = {};
  Timer? _timer;
  ReceivePort? _port;
  Isolate? _isolate;
  SendPort? _worker;
  int? _wanted;
  static const _intervalMs = 2000;
  static const _cacheLimit = 160;
  bool _busy = false;
  bool _disposed = false;
  bool _failed = false;

  @override
  bool get isAvailable => !_disposed && !_failed;

  @override
  ScrubFrame? getFrame(Duration time) {
    if (!isAvailable || (timeline != null && !timeline!.covers(time))) return null;
    final local = time - (timeline?.current.start ?? Duration.zero);
    final length = (timeline?.current.duration ?? duration)?.inMilliseconds;
    // Seeking exactly to EOF can end the file before a frame is available.
    final lastMs = length != null && length > 0 ? length - 1 : 0x7fffffff;
    final key = (local.inMilliseconds.clamp(0, lastMs) ~/ _intervalMs) * _intervalMs;
    if (_wanted != key) {
      _wanted = key;
      _timer?.cancel();
      _timer = Timer(Duration(milliseconds: _cache.containsKey(key) ? 160 : 20), _request);
    }
    final frame = _cache.remove(key);
    if (frame != null) {
      _cache[key] = frame;
      return frame;
    }
    return null;
  }

  int? _nextRequest() {
    final wanted = _wanted;
    if (wanted == null) return null;
    if (!_cache.containsKey(wanted)) return wanted;
    final length = (timeline?.current.duration ?? duration)?.inMilliseconds;
    // Warm the two neighbouring timestamps after the requested frame arrives.
    // Don't seek past EOF or keep scanning the whole file in the background.
    for (final offset in const [_intervalMs, -_intervalMs]) {
      final candidate = wanted + offset;
      if (candidate >= 0 && (length == null || candidate < length) && !_cache.containsKey(candidate)) {
        return candidate;
      }
    }
    return null;
  }

  Future<void> _request() async {
    if (_disposed || _failed || _busy || _nextRequest() == null) return;
    _busy = true;
    try {
      if (_worker == null) {
        final port = _port = ReceivePort();
        final ready = Completer<SendPort>();
        port.listen((message) {
          if (message is SendPort) {
            if (_disposed) message.send(null);
            if (!ready.isCompleted) ready.complete(message);
          } else if (message is List) {
            _busy = false;
            final key = message[0] as int;
            final bytes = message[1] as Uint8List?;
            if (bytes != null && !_disposed) {
              _cache[key] = BytesScrubFrame(bytes, aspectRatio: aspectRatio);
              while (_cache.length > _cacheLimit) {
                _cache.remove(_cache.keys.first);
              }
              if (_wanted == key) onFrame();
            } else if (bytes == null) {
              _failed = true;
              if (!_disposed) appLogger.w('Could not decode an mpv timeline preview');
            }
            if (!_disposed && !_failed && _nextRequest() != null) {
              _timer?.cancel();
              _timer = Timer(Duration(milliseconds: _cache.containsKey(_wanted) ? 160 : 0), _request);
            }
          }
        });
        _isolate = await Isolate.spawn(_mpvPreviewWorker, [port.sendPort, uri, headers]);
        _worker = await ready.future.timeout(const Duration(seconds: 10));
      }
      if (_disposed) {
        _worker?.send(null);
        _port?.close();
        return;
      }
      final next = _nextRequest();
      if (next != null) {
        _worker!.send(next);
      } else {
        _busy = false;
      }
    } catch (_) {
      _failed = true;
      if (!_disposed) appLogger.w('Could not start the mpv timeline preview worker');
      _busy = false;
      _port?.close();
      _isolate?.kill();
    }
  }

  @override
  void dispose() {
    _disposed = true;
    _timer?.cancel();
    _cache.clear();
    _worker?.send(null);
    if (_worker != null) _port?.close();
  }
}

final class _MpvEvent extends Struct {
  @Int32()
  external int eventId;
  @Int32()
  external int error;
  @Uint64()
  external int replyUserdata;
  external Pointer<Void> data;
}

typedef _CreateNative = Pointer<Void> Function();
typedef _CreateDart = Pointer<Void> Function();
typedef _InitNative = Int32 Function(Pointer<Void>);
typedef _InitDart = int Function(Pointer<Void>);
typedef _OptionNative = Int32 Function(Pointer<Void>, Pointer<Utf8>, Pointer<Utf8>);
typedef _OptionDart = int Function(Pointer<Void>, Pointer<Utf8>, Pointer<Utf8>);
typedef _CommandNative = Int32 Function(Pointer<Void>, Pointer<Pointer<Utf8>>);
typedef _CommandDart = int Function(Pointer<Void>, Pointer<Pointer<Utf8>>);
typedef _WaitNative = Pointer<_MpvEvent> Function(Pointer<Void>, Double);
typedef _WaitDart = Pointer<_MpvEvent> Function(Pointer<Void>, double);

void _mpvPreviewWorker(List<Object?> args) async {
  final reply = args[0] as SendPort;
  final uri = args[1] as String;
  final headers = Map<String, String>.from(args[2] as Map);
  final inbox = ReceivePort();
  reply.send(inbox.sendPort);
  Pointer<Void> handle = nullptr;
  Directory? directory;
  try {
    DynamicLibrary library;
    if (Platform.isLinux) {
      library = DynamicLibrary.open('libmpv.so.2');
    } else if (Platform.isWindows) {
      library = DynamicLibrary.open('libmpv-2.dll');
    } else {
      library = DynamicLibrary.process();
    }
    final create = library.lookupFunction<_CreateNative, _CreateDart>('mpv_create');
    final initialize = library.lookupFunction<_InitNative, _InitDart>('mpv_initialize');
    final option = library.lookupFunction<_OptionNative, _OptionDart>('mpv_set_option_string');
    final command = library.lookupFunction<_CommandNative, _CommandDart>('mpv_command');
    final wait = library.lookupFunction<_WaitNative, _WaitDart>('mpv_wait_event');
    final destroy = library.lookupFunction<Void Function(Pointer<Void>), void Function(Pointer<Void>)>(
      'mpv_terminate_destroy',
    );
    handle = create();
    if (handle == nullptr) throw StateError('mpv_create failed');
    void setOption(String name, String value) {
      final n = name.toNativeUtf8();
      final v = value.toNativeUtf8();
      try {
        if (option(handle, n, v) < 0) throw StateError('mpv option failed: $name');
      } finally {
        calloc.free(n);
        calloc.free(v);
      }
    }

    void run(List<String> values) {
      final array = calloc<Pointer<Utf8>>(values.length + 1);
      try {
        for (var i = 0; i < values.length; i++) {
          array[i] = values[i].toNativeUtf8();
        }
        if (command(handle, array) < 0) throw StateError('mpv command failed');
      } finally {
        for (var i = 0; i < values.length; i++) {
          calloc.free(array[i]);
        }
        calloc.free(array);
      }
    }

    void waitForFrame() {
      final deadline = DateTime.now().add(const Duration(seconds: 12));
      while (DateTime.now().isBefore(deadline)) {
        final event = wait(handle, 0.1).ref.eventId;
        if (event == 21) return; // MPV_EVENT_PLAYBACK_RESTART
        if (event == 7) throw StateError('mpv ended before a preview frame');
      }
      throw TimeoutException('mpv preview timed out');
    }

    setOption('config', 'no');
    setOption('vo', 'null');
    setOption('ao', 'null');
    setOption('audio', 'no');
    setOption('sub', 'no');
    setOption('pause', 'yes');
    setOption('idle', 'yes');
    setOption('hwdec', 'no');
    setOption('vf', 'scale=320:-2');
    setOption('screenshot-format', 'jpg');
    if (headers.isNotEmpty) {
      // mpv's string-list parser treats commas as separators.
      final fields = headers.entries.map((e) => '${e.key}: ${e.value}'.replaceAll(',', r'\,')).join(',');
      setOption('http-header-fields', fields);
    }
    if (initialize(handle) < 0) throw StateError('mpv initialization failed');
    directory = await Directory.systemTemp.createTemp('satra-preview-');
    final path = '${directory.path}${Platform.pathSeparator}frame.jpg';
    var loaded = false;
    await for (final message in inbox) {
      if (message == null) break;
      final key = message as int;
      try {
        if (!loaded) {
          run(['loadfile', uri]);
          waitForFrame();
          loaded = true;
        }
        // Clear prior notifications so only this seek's completion is used.
        while (wait(handle, 0).ref.eventId != 0) {}
        run(['seek', (key / 1000).toString(), 'absolute+exact']);
        waitForFrame();
        run(['screenshot-to-file', path, 'video']);
        final bytes = await File(path).readAsBytes();
        await File(path).delete();
        reply.send([key, bytes]);
      } catch (_) {
        reply.send([key, null]);
        break;
      }
    }
    destroy(handle);
    handle = nullptr;
  } catch (_) {
    // Do not log stream URLs or authentication headers.
    reply.send([-1, null]);
  } finally {
    inbox.close();
    if (handle != nullptr) {
      try {
        final library = Platform.isLinux
            ? DynamicLibrary.open('libmpv.so.2')
            : Platform.isWindows
            ? DynamicLibrary.open('libmpv-2.dll')
            : DynamicLibrary.process();
        library.lookupFunction<Void Function(Pointer<Void>), void Function(Pointer<Void>)>('mpv_terminate_destroy')(
          handle,
        );
      } catch (_) {}
    }
    if (directory != null) {
      try {
        await directory.delete(recursive: true);
      } catch (_) {}
    }
  }
}
