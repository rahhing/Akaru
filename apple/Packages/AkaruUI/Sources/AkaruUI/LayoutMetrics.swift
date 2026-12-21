import CoreGraphics

public enum AkaruLayoutMetrics {
    public static func gutter(width: CGFloat) -> CGFloat {
        min(max(width * 0.032, 18), 68)
    }

    public static func shelfGap(width: CGFloat) -> CGFloat {
        min(max(width * 0.019, 22), 36)
    }

    public static func featureEnd(viewport: CGFloat) -> CGFloat {
        min(max(viewport * 0.43, 320), 465)
    }

    public static func columns(width: CGFloat, target: CGFloat, gap: CGFloat, limit: Int) -> Int {
        let raw = Int(floor((width + gap) / (target + gap)))
        return min(max(raw, 1), limit)
    }

    public static func posterBodyHeight(width: CGFloat) -> CGFloat {
        width / AkaruTokens.posterAspect
    }

    public static func posterCardHeight(width: CGFloat) -> CGFloat {
        posterBodyHeight(width: width) + AkaruTokens.posterCaptionHeight
    }

    public static func episodePerView(viewportWidth: CGFloat) -> Int {
        let raw = Int(floor((viewportWidth + AkaruTokens.episodeGap) / (250 + AkaruTokens.episodeGap)))
        return min(max(raw, 1), 6)
    }

    public static func episodeWidthForRail(width: CGFloat) -> CGFloat {
        let count = CGFloat(episodePerView(viewportWidth: width))
        return max(0, (width - (count - 1) * AkaruTokens.episodeGap) / count)
    }

    public static func episodeCardHeight(width: CGFloat) -> CGFloat {
        width / AkaruTokens.episodeAspect + AkaruTokens.episodeCaptionHeight
    }

    public static func gridColumns(width: CGFloat, mediaCardScale: CGFloat = 1) -> Int {
        let base: Int
        if width >= 2000 {
            base = 8
        } else if width >= 1850 {
            base = 7
        } else if width >= 1750 {
            base = 6
        } else if width >= 1320 {
            base = 5
        } else if width >= 1080 {
            base = 4
        } else if width >= 768 {
            base = 3
        } else {
            base = 2
        }

        if mediaCardScale < 1 {
            let maximum = max(base, min(10, Int(floor(width / 140))))
            return min(maximum, max(base + 1, Int((CGFloat(base) / mediaCardScale).rounded())))
        }
        if mediaCardScale > 1 {
            return max(2, min(base - 1, Int((CGFloat(base) / mediaCardScale).rounded())))
        }
        return base
    }

    public static func gridCardWidth(width: CGFloat, columns: Int) -> CGFloat {
        (width - CGFloat(max(columns - 1, 0)) * AkaruTokens.gridGap) / CGFloat(max(columns, 1))
    }

    public static func gridPitch(width: CGFloat, columns: Int) -> CGFloat {
        posterCardHeight(width: gridCardWidth(width: width, columns: columns)) + AkaruTokens.gridGap
    }
}
