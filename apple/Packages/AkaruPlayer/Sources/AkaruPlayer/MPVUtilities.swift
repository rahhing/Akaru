import Foundation
import Libmpv

public enum MPVUtilities {
    public static func encodePerFileOptions(
        startPosition: TimeInterval,
        title: String?,
        httpHeaders: [String: String]
    ) -> String {
        var options: [(String, String)] = []

        if startPosition > 0 {
            options.append(("start", String(format: "%.3f", startPosition)))
        }

        if let title, !title.isEmpty {
            options.append(("force-media-title", title))
        }

        if !httpHeaders.isEmpty {
            let escaped = httpHeaders
                .sorted { $0.key.localizedCaseInsensitiveCompare($1.key) == .orderedAscending }
                .map { key, value in
                    "\(key): \(value)"
                        .replacingOccurrences(of: "\\", with: "\\\\")
                        .replacingOccurrences(of: ",", with: "\\,")
                }
                .joined(separator: ",")

            options.append(("http-header-fields", escaped))
        }

        return options
            .map { key, value in
                "\(key)=%\(value.utf8.count)%\(value)"
            }
            .joined(separator: ",")
    }

    public static func formatTimestamp(_ seconds: TimeInterval) -> String {
        let clamped = max(0, Int(seconds.rounded(.down)))
        let hours = clamped / 3600
        let minutes = (clamped % 3600) / 60
        let secs = clamped % 60

        if hours > 0 {
            return String(format: "%d:%02d:%02d", hours, minutes, secs)
        }

        return String(format: "%02d:%02d", minutes, secs)
    }

    public static func formatRemaining(_ position: TimeInterval, duration: TimeInterval) -> String {
        guard duration > 0 else {
            return "00:00"
        }

        let remaining = max(0, duration - position)

        return "-\(formatTimestamp(remaining))"
    }

    public static func buildSeekSegments(
        duration: TimeInterval,
        chapters: [PlayerChapter],
        markers: [PlayerMarker]
    ) -> [PlayerSeekSegment] {
        guard duration > 0 else {
            return []
        }

        var boundaries: Set<TimeInterval> = [0, duration]

        for chapter in chapters {
            let clamped = min(max(0, chapter.startTime), duration)
            boundaries.insert(clamped)
        }

        for marker in markers {
            let start = min(max(0, marker.startTime), duration)
            let end = min(max(0, marker.endTime), duration)
            if end > start {
                boundaries.insert(start)
                boundaries.insert(end)
            }
        }

        let sorted = boundaries.sorted()

        guard sorted.count >= 2 else {
            return []
        }

        var segments: [PlayerSeekSegment] = []

        for index in 0..<(sorted.count - 1) {
            let start = sorted[index]
            let end = sorted[index + 1]
            let midpoint = (start + end) * 0.5

            if end - start <= 0.01 {
                continue
            }

            let matchingMarker = markers.first { marker in
                midpoint >= marker.startTime && midpoint <= marker.endTime
            }

            let matchingChapter = chapters.last { chapter in
                chapter.startTime <= midpoint + 0.001
            }

            segments.append(
                PlayerSeekSegment(
                    id: index,
                    startFraction: min(max(0, start / duration), 1),
                    endFraction: min(max(0, end / duration), 1),
                    isCue: matchingMarker != nil,
                    title: matchingMarker?.title ?? matchingChapter?.title ?? ""
                )
            )
        }

        return segments
    }

    static func parseTrackList(_ node: mpv_node) -> [PlayerTrack] {
        guard node.format == MPV_FORMAT_NODE_ARRAY, let list = node.u.list?.pointee else {
            return []
        }

        var tracks: [PlayerTrack] = []

        for index in 0..<Int(list.num) {
            let entry = list.values[index]
            guard let map = nodeMap(entry) else {
                continue
            }

            guard let idValue = intValue(map["id"]),
                  let typeText = stringValue(map["type"]),
                  let kind = trackKind(typeText) else {
                continue
            }

            tracks.append(
                PlayerTrack(
                    id: idValue,
                    kind: kind,
                    title: nonEmptyString(map["title"]),
                    language: nonEmptyString(map["lang"]),
                    codec: nonEmptyString(map["codec"]),
                    isDefault: boolValue(map["default"]),
                    isForced: boolValue(map["forced"]),
                    isExternal: boolValue(map["external"]),
                    isSelected: boolValue(map["selected"]),
                    isAlbumArt: boolValue(map["albumart"]) || boolValue(map["image"]),
                    channels: intValue(map["demux-channel-count"])
                )
            )
        }

        return tracks
    }

    static func parseChapters(_ node: mpv_node) -> [PlayerChapter] {
        guard node.format == MPV_FORMAT_NODE_ARRAY, let list = node.u.list?.pointee else {
            return []
        }

        var chapters: [PlayerChapter] = []

        for index in 0..<Int(list.num) {
            let entry = list.values[index]
            guard let map = nodeMap(entry) else {
                continue
            }

            guard let time = doubleValue(map["time"]) else {
                continue
            }

            let title = nonEmptyString(map["title"]) ?? "Chapter \(index + 1)"

            chapters.append(PlayerChapter(id: index, title: title, startTime: time))
        }

        return chapters.sorted { $0.startTime < $1.startTime }
    }

    private static func trackKind(_ raw: String) -> PlayerTrack.Kind? {
        switch raw {
        case "video":
            return .video
        case "audio":
            return .audio
        case "sub":
            return .subtitle
        default:
            return nil
        }
    }

    private static func nodeMap(_ node: mpv_node) -> [String: mpv_node]? {
        guard node.format == MPV_FORMAT_NODE_MAP,
              let list = node.u.list?.pointee,
              let keys = list.keys,
              let values = list.values else {
            return nil
        }

        var result: [String: mpv_node] = [:]

        for index in 0..<Int(list.num) {
            guard let keyPointer = keys[index] else {
                continue
            }

            let key = String(cString: keyPointer)
            result[key] = values[index]
        }

        return result
    }

    private static func stringValue(_ node: mpv_node?) -> String? {
        guard let node, node.format == MPV_FORMAT_STRING, let pointer = node.u.string else {
            return nil
        }

        return String(cString: pointer)
    }

    private static func nonEmptyString(_ node: mpv_node?) -> String? {
        guard let text = stringValue(node), !text.isEmpty else {
            return nil
        }

        return text
    }

    private static func intValue(_ node: mpv_node?) -> Int? {
        guard let node else {
            return nil
        }

        switch node.format {
        case MPV_FORMAT_INT64:
            return Int(node.u.int64)
        case MPV_FORMAT_DOUBLE:
            return Int(node.u.double_)
        default:
            return nil
        }
    }

    private static func doubleValue(_ node: mpv_node?) -> Double? {
        guard let node else {
            return nil
        }

        switch node.format {
        case MPV_FORMAT_DOUBLE:
            return node.u.double_.isFinite ? node.u.double_ : nil
        case MPV_FORMAT_INT64:
            return Double(node.u.int64)
        default:
            return nil
        }
    }

    private static func boolValue(_ node: mpv_node?) -> Bool {
        guard let node else {
            return false
        }

        switch node.format {
        case MPV_FORMAT_FLAG:
            return node.u.flag != 0
        case MPV_FORMAT_INT64:
            return node.u.int64 != 0
        default:
            return false
        }
    }
}
