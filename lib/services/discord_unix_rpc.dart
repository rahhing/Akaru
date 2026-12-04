import 'dart:async';
import 'dart:io';

import 'package:dart_discord_presence/dart_discord_presence.dart';

// Reuse the pinned RPC package's wire format with an explicit socket path.
// ignore: implementation_imports
import 'package:dart_discord_presence/src/ipc/ipc_frame.dart';
// ignore: implementation_imports
import 'package:dart_discord_presence/src/protocol/command_builder.dart';
// ignore: implementation_imports
import 'package:dart_discord_presence/src/protocol/response_parser.dart';

/// The package's default Unix transport stops at the first connectable socket.
/// Stable, Canary and PTB can each listen on a different socket.
Map<String, DiscordRPC Function()> discoverDiscordClients() {
  if (Platform.isWindows) return {'desktop': DiscordRPC.new};

  final env = Platform.environment;
  final runtime = env['XDG_RUNTIME_DIR'];
  final directories = {
    if (runtime != null && runtime.isNotEmpty) ...[
      runtime,
      if (Platform.isLinux) ...['$runtime/app/com.discordapp.Discord', '$runtime/snap.discord'],
    ],
    for (final name in ['TMPDIR', 'TMP', 'TEMP'])
      if (env[name]?.isNotEmpty ?? false) env[name]!,
    '/tmp',
  };

  final clients = <String, DiscordRPC Function()>{};
  for (final directory in directories) {
    for (var index = 0; index < 10; index++) {
      try {
        // A sandbox launcher can expose the same socket through a symlink.
        final path = Link('$directory/discord-ipc-$index').resolveSymbolicLinksSync();
        clients[path] = () => _DiscordUnixRPC(path);
      } on FileSystemException {
        // No endpoint here.
      }
    }
  }
  return clients;
}

class _DiscordUnixRPC extends DiscordRPC {
  _DiscordUnixRPC(this._path);

  final String _path;
  final _decoder = IpcFrameDecoder();
  final _events = StreamController<DiscordEvent>.broadcast();
  final _handshake = Completer<void>()..future.ignore();
  Socket? _socket;
  bool _closed = false;
  bool _ready = false;

  @override
  Stream<DiscordReadyEvent> get onReady => _events.stream.where((event) => event is DiscordReadyEvent).cast();

  @override
  Stream<DiscordDisconnectedEvent> get onDisconnected =>
      _events.stream.where((event) => event is DiscordDisconnectedEvent).cast();

  @override
  Stream<DiscordErrorEvent> get onError => _events.stream.where((event) => event is DiscordErrorEvent).cast();

  @override
  Future<void> initialize(String applicationId) async {
    const timeout = Duration(seconds: 5);
    final socket = await Socket.connect(InternetAddress(_path, type: InternetAddressType.unix), 0, timeout: timeout);
    if (_closed) {
      socket.destroy();
      return;
    }
    _socket = socket;
    socket.done.ignore();
    socket
        .expand(_decoder.add)
        .listen(_handleFrame, onError: _connectionLost, onDone: () => _connectionLost('Socket closed'));
    _send(IpcFrame.fromJson(DiscordOpcode.handshake, CommandBuilder.handshake(applicationId)));
    await _handshake.future.timeout(timeout);
  }

  void _handleFrame(IpcFrame frame) {
    try {
      switch (frame.opcode) {
        case DiscordOpcode.ping:
          _send(IpcFrame(opcode: DiscordOpcode.pong, payload: frame.payload));
        case DiscordOpcode.close:
          _connectionLost('Discord closed the connection');
        case DiscordOpcode.frame:
          if (_closed) return;
          final event = ResponseParser.parseResponse(frame.jsonPayload);
          if (event == null) return;
          if (!_handshake.isCompleted) {
            if (event is DiscordReadyEvent) {
              _ready = true;
              _handshake.complete();
            } else if (event is DiscordErrorEvent) {
              _handshake.completeError(DiscordConnectionException(event.message, event.errorCode));
            }
          }
          _events.add(event);
        case DiscordOpcode.handshake:
        case DiscordOpcode.pong:
          break;
      }
    } catch (error) {
      _connectionLost(error);
    }
  }

  void _connectionLost(Object error) {
    if (_closed) return;
    if (_ready) _events.add(DiscordDisconnectedEvent(errorCode: 0, message: error.toString()));
    unawaited(dispose());
  }

  void _send(IpcFrame frame) {
    final socket = _socket;
    if (socket == null) throw const DiscordStateException('Connection not open');
    socket.add(frame.toBytes());
  }

  @override
  Future<void> setPresence(DiscordPresence presence) async {
    final command = CommandBuilder.setActivity(presence);
    final args = command['args'] as Map<String, dynamic>;
    final activity = args['activity'] as Map<String, dynamic>;
    activity['name'] = 'Satra';
    _send(IpcFrame.fromJson(DiscordOpcode.frame, command));
  }

  @override
  Future<void> clearPresence() async {
    _send(IpcFrame.fromJson(DiscordOpcode.frame, CommandBuilder.setActivity(null)));
  }

  @override
  Future<void> dispose() async {
    if (_closed) return;
    _closed = true;
    _socket?.destroy();
    _socket = null;
    if (!_handshake.isCompleted) {
      _handshake.completeError(const DiscordConnectionException('Connection closed before ready'));
    }
    await _events.close();
    await super.dispose();
  }
}
