import Foundation
import Testing
@testable import AkaruPlayer

@Suite
struct AkaruPlayerTests {
    @Test
    func encodesPerFileOptionsWithEscapedHeadersAndStart() {
        let encoded = MPVUtilities.encodePerFileOptions(
            startPosition: 42.5,
            title: "Episode 1",
            httpHeaders: [
                "Authorization": "Bearer abc",
                "X-Custom": "a,b\\c",
            ]
        )

        let expectedHeader = "Authorization: Bearer abc,X-Custom: a\\,b\\\\c"
        #expect(encoded.contains("start=%6%42.500"))
        #expect(encoded.contains("force-media-title=%9%Episode 1"))
        #expect(encoded.contains("http-header-fields=%\(expectedHeader.utf8.count)%\(expectedHeader)"))
    }

    @Test
    func formatsTimestampsAndRemainingTime() {
        #expect(MPVUtilities.formatTimestamp(0) == "00:00")
        #expect(MPVUtilities.formatTimestamp(65) == "01:05")
        #expect(MPVUtilities.formatTimestamp(3661) == "1:01:01")
        #expect(MPVUtilities.formatRemaining(30, duration: 90) == "-01:00")
        #expect(MPVUtilities.formatRemaining(10, duration: 0) == "00:00")
    }

    @Test
    func buildsSeekSegmentsFromChaptersAndMarkers() {
        let chapters = [
            PlayerChapter(id: 0, title: "Part A", startTime: 0),
            PlayerChapter(id: 1, title: "Part B", startTime: 50),
        ]
        let markers = [
            PlayerMarker(title: "Intro", startTime: 10, endTime: 25, kind: .intro),
        ]

        let segments = MPVUtilities.buildSeekSegments(duration: 100, chapters: chapters, markers: markers)

        #expect(segments.count == 4)
        #expect(segments[1].isCue)
        #expect(segments[1].title == "Intro")
        #expect(!segments[2].isCue)
    }

    @Test
    @MainActor
    func closingTwiceReleasesThePlayerAndReportsOnce() {
        weak var released: MPVPlayer?
        var reasons: [PlayerProgressEvent.Reason] = []
        var closes = 0

        do {
            let player = MPVPlayer()

            released = player
            player.onProgress = { reasons.append($0.reason) }
            player.onClose = { closes += 1 }

            player.close()
            player.close()

            #expect(player.status == .closed)
        }

        #expect(reasons == [.close])
        #expect(closes == 1)
        #expect(released == nil)
    }

    @Test
    @MainActor
    func initializesMPVPlayerCleanly() {
        let player = MPVPlayer()
        #expect(player.errorMessage == nil)
        #expect(player.status == .idle)
        player.teardown()
        #expect(player.status == .closed)
    }
}
