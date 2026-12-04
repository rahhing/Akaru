import 'dart:async';
import 'dart:ffi';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:satra/services/mpv_scrub_preview_source.dart';
import 'package:satra/services/scrub_preview_source.dart';

bool get _hasTestTools {
  if (!Platform.isLinux || !File('/usr/bin/ffmpeg').existsSync()) return false;
  try {
    DynamicLibrary.open('libmpv.so.2');
    return true;
  } catch (_) {
    return false;
  }
}

void main() {
  test('libmpv extracts and caches a frame without a playback player', () async {
    final directory = await Directory.systemTemp.createTemp('satra-preview-test-');
    addTearDown(() => directory.delete(recursive: true));
    final file = '${directory.path}/video.mp4';
    final generated = await Process.run('ffmpeg', [
      '-v',
      'error',
      '-f',
      'lavfi',
      '-i',
      'testsrc=size=320x180:rate=10',
      '-t',
      '6',
      '-c:v',
      'mpeg4',
      '-y',
      file,
    ]);
    expect(generated.exitCode, 0, reason: generated.stderr.toString());
    final ready = Completer<void>();
    final source = MpvScrubPreviewSource(
      uri: file,
      headers: const {},
      onFrame: () {
        if (!ready.isCompleted) ready.complete();
      },
    );
    addTearDown(source.dispose);
    expect(source.getFrame(const Duration(seconds: 2)), isNull);
    await ready.future.timeout(const Duration(seconds: 20));
    final frame = source.getFrame(const Duration(seconds: 2));
    expect(frame, isA<BytesScrubFrame>());
    expect((frame! as BytesScrubFrame).bytes.length, greaterThan(100));
    expect(source.getFrame(const Duration(milliseconds: 2500)), same(frame));
  }, skip: !_hasTestTools ? 'Requires Linux libmpv and ffmpeg' : false);
}
