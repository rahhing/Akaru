import 'dart:async';

import 'package:dart_discord_presence/dart_discord_presence.dart';
import 'package:clock/clock.dart';
import 'package:flutter/foundation.dart';

import '../media/media_item.dart';
import '../media/media_kind.dart';
import '../media/media_server_client.dart';
import '../media/playback_timeline.dart';
import '../utils/app_logger.dart';
import '../utils/formatters.dart';
import '../utils/media_image_helper.dart';
import '../utils/platform_detector.dart';
import '../utils/media_server_http_client.dart';
import 'discord_unix_rpc.dart';
import 'satra_server.dart';
import 'settings_service.dart';

const Duration _defaultPosterCacheTtl = Duration(hours: 3);
const Duration _maxPosterCacheTtl = Duration(days: 365);

DateTime posterCacheExpiryFromResponse(Object? responseData, {required DateTime receivedAt}) {
  final expiresIn = switch (responseData) {
    {'expiresIn': final int seconds} => seconds,
    _ => null,
  };
  if (expiresIn == null) {
    return receivedAt.add(_defaultPosterCacheTtl);
  }
  if (expiresIn <= 0) {
    return receivedAt;
  }
  if (expiresIn > _maxPosterCacheTtl.inSeconds) {
    return receivedAt.add(_defaultPosterCacheTtl);
  }
  try {
    return receivedAt.add(Duration(seconds: expiresIn));
  } on RangeError {
    return receivedAt.add(_defaultPosterCacheTtl);
  }
}

class _CachedUrl {
  final String url;
  final DateTime expiresAt;

  _CachedUrl(this.url, this.expiresAt);

  bool get isExpired => DateTime.now().isAfter(expiresAt);
}

/// Service that manages Discord Rich Presence integration.
///
/// Desktop only (Windows, macOS, Linux). Shows a "Watching" activity for
/// video and a "Listening" activity for music tracks. Gracefully handles
/// Discord not running.
class DiscordRPCService {
  static const String _applicationId = '1453773470306402439';
  static const String _posterUploadUrl = '$satraServerBaseUrl/posters';
  static const int _maxPosterUploadBytes = 5 * 1024 * 1024;

  /// Cache of thumbnail paths to hosted poster URLs. Keyed by
  /// `<backendId>:<thumbPath>` so the same path on different backends doesn't
  /// collide.
  static final Map<String, _CachedUrl> _posterUrlCache = {};

  static DiscordRPCService? _instance;
  static DiscordRPCService? _testingInstance;
  static DiscordRPCService get instance => _testingInstance ?? (_instance ??= DiscordRPCService._());

  /// Routes [instance] to [service] so playback engines under test publish
  /// to a [forTesting] service instead of the real IPC singleton.
  @visibleForTesting
  static void debugOverrideInstance(DiscordRPCService? service) {
    _testingInstance = service;
  }

  final _clients = <String, DiscordRPC>{};
  final _readyClients = <DiscordRPC>{};
  final _subscriptions = <DiscordRPC, List<StreamSubscription<DiscordEvent>>>{};
  bool _isEnabled = false;
  bool _isInitialized = false;
  bool get isEnabled => _isEnabled;
  bool get isConnected => _readyClients.isNotEmpty;
  MediaItem? _currentMetadata;
  MediaServerClient? _currentClient;
  String? _cachedThumbnailUrl;
  Future<void>? _thumbnailUpload;
  bool _isPlaying = false;
  final PlaybackTimeline _timeline = PlaybackTimeline();
  double _playbackSpeed = 1.0;
  int _playbackRevision = 0;
  Timer? _discoveryTimer;
  DateTime? _lastPresenceUpdate;

  DiscordRPCService._() : _discoverClients = discoverDiscordClients;

  @visibleForTesting
  DiscordRPCService.forTesting({
    DiscordRPC Function()? rpcFactory,
    Map<String, DiscordRPC Function()> Function()? discoverClients,
  }) : _discoverClients = discoverClients ?? (() => {'test': rpcFactory!}),
       _isInitialized = true;

  final Map<String, DiscordRPC Function()> Function() _discoverClients;

  static bool get isAvailable {
    if (!PlatformDetector.isDesktopOS()) {
      return false;
    }
    return DiscordRPC.isAvailable;
  }

  /// Initialize the service. Call once at app startup (main.dart).
  Future<void> initialize() async {
    if (!isAvailable) {
      appLogger.d('Discord RPC not available on this platform');
      return;
    }

    if (_isInitialized) return;
    final settings = await SettingsService.getInstance();
    if (_isInitialized) return;
    _isInitialized = true;
    await setEnabled(settings.read(SettingsService.enableDiscordRPC));
  }

  Future<void> setEnabled(bool enabled) async {
    // Startup reads the latest stored value, including any earlier mutations.
    if (!_isInitialized || _isEnabled == enabled) return;

    _isEnabled = enabled;

    if (enabled) {
      _startDiscovery();
    } else {
      await _disconnect();
    }
  }

  /// Start showing presence for media playback. Works for any backend —
  /// thumbnail upload uses the neutral [MediaServerClient.thumbnailUrl] /
  /// [MediaServerClient.streamHeaders] surface.
  Future<void> startPlayback(MediaItem metadata, MediaServerClient client) async {
    ++_playbackRevision;
    _currentMetadata = metadata;
    _currentClient = client;
    _isPlaying = true;
    _timeline.reset(duration: metadata.durationMs != null ? Duration(milliseconds: metadata.durationMs!) : null);
    _cachedThumbnailUrl = null;
    _thumbnailUpload = null;
    _playbackSpeed = 1.0;
    _lastPresenceUpdate = null;

    if (isConnected) {
      // A caller restoring a paused track can pause it before the first publish.
      final revision = _playbackRevision;
      await Future<void>.value();
      if (revision == _playbackRevision && isConnected) await _publishPlayback();
    }
  }

  /// Update current playback position (for progress bar)
  void updatePosition(Duration position) {
    final secondsChanged = position.inSeconds != _timeline.position.inSeconds;
    final isSeek = _timeline.updatePosition(position);
    if (!_isPlaying && _currentMetadata != null && _currentMetadata!.kind != MediaKind.track && secondsChanged) {
      if (isConnected) unawaited(_updatePresence());
      return;
    }

    if (isConnected && _isPlaying && isSeek) {
      final now = clock.now();
      if (_lastPresenceUpdate == null || now.difference(_lastPresenceUpdate!) > const Duration(seconds: 1)) {
        _lastPresenceUpdate = now;
        _updatePresence();
      }
    }
  }

  /// Update current playback speed (for accurate remaining time calculation)
  void updatePlaybackSpeed(double speed) {
    if (!speed.isFinite || speed <= 0 || _playbackSpeed == speed) return;
    _playbackSpeed = speed;
    if (isConnected && _isPlaying) {
      _updatePresence();
    }
  }

  /// Resume from the player's position, excluding time spent paused.
  Future<void> resumePlayback({Duration? position}) async {
    if (_currentMetadata == null) return;
    if (position != null) _timeline.updatePosition(position);
    _isPlaying = true;

    if (isConnected) await _publishPlayback();
  }

  /// Videos retain a static paused status; music keeps its existing withdraw
  /// policy. Capture the final player position before replacing the timer.
  Future<void> pausePlayback({Duration? position}) async {
    if (position != null) _timeline.updatePosition(position);
    _isPlaying = false;

    if (isConnected) {
      await _updatePresence();
    }
  }

  Future<void> stopPlayback() async {
    _playbackRevision++;
    _currentMetadata = null;
    _currentClient = null;
    _isPlaying = false;
    _cachedThumbnailUrl = null;
    _thumbnailUpload = null;
    _playbackSpeed = 1.0;
    _lastPresenceUpdate = null;

    if (isConnected) {
      await clearPresence();
    }
  }

  Future<void> clearPresence() => _sendToClients((rpc) => rpc.clearPresence());

  /// Dispose the service (call on app shutdown).
  Future<void> dispose() => _disconnect();

  void _startDiscovery() {
    _discoveryTimer ??= Timer.periodic(const Duration(seconds: 30), (_) => unawaited(_connect()));
    unawaited(_connect());
  }

  Future<void> _connect() async {
    final endpoints = _discoverClients();
    await Future.wait([
      for (final entry in endpoints.entries)
        if (!_clients.containsKey(entry.key)) _connectClient(entry.key, entry.value()),
    ]);
  }

  Future<void> _connectClient(String endpoint, DiscordRPC rpc) async {
    _clients[endpoint] = rpc;

    _subscriptions[rpc] = [
      rpc.onReady.listen((_) {
        if (!identical(_clients[endpoint], rpc)) return;
        _readyClients.add(rpc);
        appLogger.i('Discord RPC connected ($endpoint)');
        unawaited(_publishPlayback(target: rpc));
      }),
      rpc.onDisconnected.listen((_) {
        if (!identical(_clients[endpoint], rpc)) return;
        appLogger.i('Discord RPC disconnected ($endpoint)');
        unawaited(_removeClient(endpoint, rpc));
      }),
      rpc.onError.listen((error) {
        appLogger.w('Discord RPC error ($endpoint): ${error.message}');
      }),
    ];

    try {
      await rpc.initialize(_applicationId);
    } catch (error) {
      if (!identical(_clients[endpoint], rpc)) return;
      appLogger.d('Failed to connect to Discord RPC ($endpoint)', error: error);
      await _removeClient(endpoint, rpc);
    }
  }

  Future<void> _disconnect() async {
    _discoveryTimer?.cancel();
    _discoveryTimer = null;
    await Future.wait([for (final entry in _clients.entries.toList()) _removeClient(entry.key, entry.value)]);
  }

  Future<void> _removeClient(String endpoint, DiscordRPC rpc) async {
    _clients.remove(endpoint);
    _readyClients.remove(rpc);
    final subscriptions = _subscriptions.remove(rpc)!;
    try {
      await Future.wait([...subscriptions.map((subscription) => subscription.cancel()), rpc.dispose()]);
    } catch (error) {
      appLogger.d('Error disposing Discord RPC ($endpoint)', error: error);
    }
  }

  Future<void> _publishPlayback({DiscordRPC? target}) async {
    final metadata = _currentMetadata;
    final client = _currentClient;
    if (metadata == null || client == null) return;

    final revision = _playbackRevision;
    final publish = _updatePresence(target: target);
    if (_cachedThumbnailUrl == null && (_isPlaying || metadata.kind != MediaKind.track)) {
      _thumbnailUpload ??= _publishThumbnail(revision, metadata, client);
    }
    await publish;
  }

  Future<void> _publishThumbnail(int revision, MediaItem metadata, MediaServerClient client) async {
    final thumbnailUrl = await _uploadThumbnail(metadata, client);
    if (revision != _playbackRevision || thumbnailUrl == null) return;

    _cachedThumbnailUrl = thumbnailUrl;
    await _updatePresence();
  }

  Future<void> _sendToClients(Future<void> Function(DiscordRPC) send, {DiscordRPC? target}) async {
    await Future.wait([
      for (final rpc in _readyClients)
        if (target == null || identical(target, rpc))
          send(rpc).catchError((Object error) {
            appLogger.d('Failed to update Discord presence', error: error);
          }),
    ]);
  }

  Future<String?> _uploadThumbnail(MediaItem metadata, MediaServerClient client) async {
    try {
      final thumbPath = _presenceThumbPath(metadata);
      if (thumbPath == null || thumbPath.isEmpty) return null;

      final cacheKey = '${client.backend.id}:$thumbPath';
      final cached = _posterUrlCache[cacheKey];
      if (cached != null && !cached.isExpired) {
        appLogger.d('Using cached poster URL for: $cacheKey');
        return cached.url;
      }

      final imageUrl = _buildTranscodedThumbnailUrl(metadata, client, thumbPath);
      if (imageUrl.isEmpty) return null;

      final imageBytes = await httpClient.getBytes(
        imageUrl,
        headers: client.streamHeaders,
        timeout: const Duration(seconds: 10),
      );
      if (imageBytes.isEmpty) return null;
      if (imageBytes.length > _maxPosterUploadBytes) {
        appLogger.d('Discord poster upload skipped: transcoded image is ${imageBytes.length} bytes');
        return null;
      }

      final uploadResponse = await httpClient.post(
        _posterUploadUrl,
        body: imageBytes,
        headers: {'Content-Type': 'application/octet-stream'},
        timeout: const Duration(seconds: 15),
      );

      final responseData = uploadResponse.data;
      final uploadedUrl = switch (responseData) {
        {'url': final String url} when uploadResponse.statusCode >= 200 && uploadResponse.statusCode < 300 => url,
        _ => null,
      };
      final hostedUrl = _absolutePosterUrl(uploadedUrl);
      if (hostedUrl != null) {
        final receivedAt = DateTime.now();
        final expiresAt = posterCacheExpiryFromResponse(responseData, receivedAt: receivedAt);
        if (expiresAt.isAfter(receivedAt)) {
          _posterUrlCache[cacheKey] = _CachedUrl(hostedUrl, expiresAt);
          appLogger.d('Uploaded and cached thumbnail until $expiresAt: $hostedUrl');
        } else {
          appLogger.d('Uploaded thumbnail without caching expired URL: $hostedUrl');
        }
        return hostedUrl;
      }
    } catch (e) {
      appLogger.d('Failed to upload thumbnail to Satra poster host', error: e);
    }
    return null;
  }

  /// The image Discord shows: series poster for episodes (falling back to the
  /// episode thumb), album art for tracks — never the artist portrait Plex
  /// puts in `grandparentThumb` — and the item's own poster otherwise.
  String? _presenceThumbPath(MediaItem metadata) {
    if (metadata.kind == MediaKind.track) return metadata.thumbPath;
    return metadata.grandparentThumbPath ?? metadata.thumbPath;
  }

  String _buildTranscodedThumbnailUrl(MediaItem metadata, MediaServerClient client, String thumbPath) {
    final (double maxWidth, double maxHeight, ImageType imageType) = switch (metadata.kind) {
      MediaKind.track => (512, 512, ImageType.square),
      MediaKind.episode when metadata.grandparentThumbPath == null => (960, 540, ImageType.thumb),
      _ => (512, 768, ImageType.poster),
    };
    return MediaImageHelper.getOptimizedImageUrl(
      client: client,
      thumbPath: thumbPath,
      maxWidth: maxWidth,
      maxHeight: maxHeight,
      // Discord renders this, not us: ask for exactly the pixels it wants.
      pixelRatio: 1,
      imageType: imageType,
    );
  }

  String? _absolutePosterUrl(String? url) {
    if (url == null || url.isEmpty) return null;
    final uri = Uri.tryParse(url);
    if (uri == null) return null;
    if (uri.hasScheme && (uri.scheme == 'http' || uri.scheme == 'https')) {
      return url;
    }
    if (uri.hasScheme || uri.hasAuthority || !url.startsWith('/posters/')) {
      return null;
    }
    return Uri.parse(_posterUploadUrl).resolve(url).toString();
  }

  Future<void> _updatePresence({DiscordRPC? target}) async {
    final metadata = _currentMetadata;
    if (!isConnected || metadata == null) return;

    if (!_isPlaying && metadata.kind == MediaKind.track) {
      await _sendToClients((rpc) => rpc.clearPresence(), target: target);
      return;
    }

    final details = _activityText(_buildDetails(metadata));
    final presence = DiscordPresence(
      type: metadata.kind == MediaKind.track ? DiscordActivityType.listening : DiscordActivityType.watching,
      details: details,
      state: _activityText(_isPlaying ? _buildState(metadata) : _buildPausedState(metadata)),
      timestamps: _buildTimestamps(),
      statusDisplayType: details == null ? null : DiscordStatusDisplayType.details,
      largeAsset: _cachedThumbnailUrl != null
          ? DiscordAsset(url: _cachedThumbnailUrl!, text: _activityText(_buildLargeImageText(metadata)))
          : null,
    );
    await _sendToClients((rpc) => rpc.setPresence(presence), target: target);
  }

  // Discord rejects the entire activity if an optional text field is outside
  // its 2–128 character range. Keep surrogate pairs intact when truncating.
  String? _activityText(String? value) {
    final text = value?.trim();
    if (text == null || text.length < 2) return null;
    if (text.length <= 128) return text;
    final lastUnit = text.codeUnitAt(127);
    return text.substring(0, lastUnit >= 0xD800 && lastUnit <= 0xDBFF ? 127 : 128);
  }

  Duration get _boundedPosition {
    final position = _timeline.position;
    if (position < Duration.zero) return Duration.zero;
    final duration = _timeline.duration;
    if (duration != null && duration > Duration.zero && position > duration) return duration;
    return position;
  }

  /// Paused video uses a static position; resume anchors the running timer
  /// to media time rather than counting the time spent paused.
  DiscordTimestamps? _buildTimestamps() {
    if (!_isPlaying) return null;
    final duration = _timeline.duration;
    final position = _boundedPosition.inMicroseconds;
    final start = clock.now().subtract(Duration(microseconds: (position / _playbackSpeed).round()));
    if (duration == null || duration <= Duration.zero) return DiscordTimestamps.started(start);
    final end = start.add(Duration(microseconds: (duration.inMicroseconds / _playbackSpeed).round()));
    return DiscordTimestamps.range(start, end);
  }

  String _buildPausedState(MediaItem metadata) {
    final position = formatDurationTimestamp(_boundedPosition);
    final duration = _timeline.duration;
    final progress = duration != null && duration > Duration.zero
        ? '$position / ${formatDurationTimestamp(duration)}'
        : position;
    final episode = metadata.kind == MediaKind.episode ? _buildState(metadata) : null;
    return 'Paused at $progress${episode == null || episode.isEmpty ? '' : ' · $episode'}';
  }

  /// Build the main "details" line (first line of presence)
  String _buildDetails(MediaItem metadata) {
    switch (metadata.kind) {
      case MediaKind.movie:
        final year = metadata.year != null ? ' (${metadata.year})' : '';
        return (metadata.title ?? '') + year;

      case MediaKind.episode:
        // Show: "Show Name" or just episode title if no show name
        return metadata.grandparentTitle ?? metadata.title ?? '';

      default:
        return metadata.title ?? '';
    }
  }

  /// Build the "state" line (second line of presence)
  String? _buildState(MediaItem metadata) {
    switch (metadata.kind) {
      case MediaKind.episode:
        // Format: "S1 E5 - Episode Title"
        final season = metadata.parentIndex;
        final episode = metadata.index;
        if (season != null && episode != null) {
          return 'S$season E$episode - ${metadata.title ?? ''}';
        }
        return metadata.title;

      case MediaKind.movie:
        return metadata.studio;

      case MediaKind.track:
        // Same artist the OS media session shows: the performing artist,
        // album artist as fallback.
        return metadata.trackArtistTitle;

      default:
        return null;
    }
  }

  /// Hover text for the large image: the album for a track, the series or
  /// title otherwise.
  String _buildLargeImageText(MediaItem metadata) {
    if (metadata.kind == MediaKind.track) {
      return metadata.albumTitle ?? metadata.trackArtistTitle ?? metadata.title ?? '';
    }
    return metadata.grandparentTitle ?? metadata.title ?? '';
  }
}
