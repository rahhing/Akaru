import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:satra/main.dart' as app;
import 'package:satra/mpv/mpv.dart';
import 'package:satra/mpv/player/player_native.dart';
import 'package:satra/mpv/player/video_rect_support.dart';
import 'package:satra/services/settings_service.dart';
import 'package:satra/utils/platform_detector.dart';

import '../test_helpers/prefs.dart';

typedef _RecordedRect = ({int left, int top, int right, int bottom, double devicePixelRatio});

class _RecordingRectPlayer extends PlayerNative with VideoRectSupport {
  final List<_RecordedRect> rects = [];

  @override
  Future<void> setVideoRect({
    required int left,
    required int top,
    required int right,
    required int bottom,
    required double devicePixelRatio,
  }) async {
    rects.add((left: left, top: top, right: right, bottom: bottom, devicePixelRatio: devicePixelRatio));
  }
}

void main() {
  setUp(() async {
    resetSharedPreferencesForTest();
    SettingsService.resetForTesting();
    TvDetectionService.debugSetAppleTVOverride(false);
    TvDetectionService.debugSetAutomotiveOverride(false);
    PlatformDetector.debugSetIsDesktopOSOverride(true);
    await SettingsService.getInstance();
  });

  tearDown(() {
    TvDetectionService.debugSetAppleTVOverride(null);
    TvDetectionService.debugSetAutomotiveOverride(null);
    PlatformDetector.debugSetIsDesktopOSOverride(null);
    SettingsService.resetForTesting();
  });

  testWidgets('FormFactorScale does not inflate native video devicePixelRatio or misplace non-origin bounds', (
    tester,
  ) async {
    // Reproduces a 2560x1440@1x Wayland output paired with a 4K primary display
    // (or manual 2x UI scale): FormFactorScale halves logical MediaQuery size to
    // 1280x720 and doubles MediaQuery.devicePixelRatio to 2.0, while the native
    // window surface remains 2560x1440 at hardware DPR 1.0.
    tester.view.physicalSize = const Size(2560, 1440);
    tester.view.devicePixelRatio = 1.0;
    tester.view.display.size = const Size(3840, 2160);
    addTearDown(tester.view.reset);
    addTearDown(tester.view.display.reset);

    final player = _RecordingRectPlayer();
    await tester.pumpWidget(
      MaterialApp(
        theme: ThemeData(platform: TargetPlatform.linux),
        home: app.FormFactorScale(
          child: Video(player: player),
        ),
      ),
    );
    await tester.pump();

    expect(
      player.rects.last,
      (left: 0, top: 0, right: 2560, bottom: 1440, devicePixelRatio: 1.0),
    );

    // Changing UI scale to 1.75 (non-terminating float division) must keep the
    // full-window physical rect exact and never leak synthetic DPR into native.
    await SettingsService.instance.write(SettingsService.desktopUiScale, 1.75);
    await tester.pumpAndSettle();
    expect(
      player.rects.last,
      (left: 0, top: 0, right: 2560, bottom: 1440, devicePixelRatio: 1.0),
    );

    // Non-origin inset Video under 2x UI scale maps both origin and size
    // through FormFactorScale's Transform.scale into physical window pixels.
    await SettingsService.instance.write(SettingsService.desktopUiScale, 2.0);
    await tester.pumpWidget(
      MaterialApp(
        theme: ThemeData(platform: TargetPlatform.linux),
        home: app.FormFactorScale(
          child: Stack(
            children: [
              Positioned(
                left: 50,
                top: 30,
                width: 400,
                height: 225,
                child: Video(player: player),
              ),
            ],
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(
      player.rects.last,
      (left: 100, top: 60, right: 900, bottom: 510, devicePixelRatio: 1.0),
    );
  });

  testWidgets('moving between 1x and 2x outputs with identical logical bounds updates native video rect', (
    tester,
  ) async {
    // DP-1: 2560x1440 physical @ DPR 1.0 -> 2560x1440 logical.
    // DP-2: 5120x2880 physical @ DPR 2.0 -> 2560x1440 logical.
    // LayoutBuilder constraints stay identical (2560x1440 -> 2048x1152 after
    // 1.25x DesktopUiScale), so Video must still observe the metric/DPR change
    // and push the new 5120x2880@2x rect instead of leaving the 2560x1440
    // buffer in the top-left 50%x50% quadrant.
    tester.view.physicalSize = const Size(2560, 1440);
    tester.view.devicePixelRatio = 1.0;
    tester.view.display.size = const Size(2560, 1440);
    addTearDown(tester.view.reset);
    addTearDown(tester.view.display.reset);

    final player = _RecordingRectPlayer();
    await tester.pumpWidget(
      MaterialApp(
        theme: ThemeData(platform: TargetPlatform.linux),
        home: app.FormFactorScale(
          child: Video(player: player),
        ),
      ),
    );
    await tester.pump();
    expect(
      player.rects.last,
      (left: 0, top: 0, right: 2560, bottom: 1440, devicePixelRatio: 1.0),
    );

    // Move window to 2x output with identical 2560x1440 logical bounds.
    tester.view.physicalSize = const Size(5120, 2880);
    tester.view.devicePixelRatio = 2.0;
    tester.view.display.size = const Size(5120, 2880);
    await tester.pump();

    expect(
      player.rects.last,
      (left: 0, top: 0, right: 5120, bottom: 2880, devicePixelRatio: 2.0),
    );

    // Move back to 1x output with identical logical bounds.
    tester.view.physicalSize = const Size(2560, 1440);
    tester.view.devicePixelRatio = 1.0;
    tester.view.display.size = const Size(2560, 1440);
    await tester.pump();

    expect(
      player.rects.last,
      (left: 0, top: 0, right: 2560, bottom: 1440, devicePixelRatio: 1.0),
    );
  });
}
