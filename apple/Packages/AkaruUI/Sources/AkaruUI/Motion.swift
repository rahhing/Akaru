import SwiftUI

public enum AkaruMotion {
    public static let press: Double = AkaruTokens.press
    public static let fadeFast: Double = AkaruTokens.fadeFast
    public static let zoom: Double = AkaruTokens.zoom
    public static let modal: Double = AkaruTokens.modal
    public static let menu: Double = AkaruTokens.menu
    public static let rail: Double = AkaruTokens.rail
    public static let dots: Double = AkaruTokens.dots
    public static let tabPanel: Double = AkaruTokens.tabPanel
    public static let drawer: Double = AkaruTokens.drawer
    public static let bannerFade: Double = AkaruTokens.bannerFade
    public static let bannerDelay: Double = AkaruTokens.bannerDelay
    public static let homeBannerDim: Double = AkaruTokens.homeBannerDim
    public static let titleBannerDim: Double = AkaruTokens.titleBannerDim
    public static let heroFade: Double = AkaruTokens.heroFade
    public static let heroSwap: Double = AkaruTokens.heroSwap
    public static let heroInterval: Double = AkaruTokens.heroInterval
    public static let heroTrailerDelay: Double = AkaruTokens.heroTrailerDelay
    public static let carouselInterval: Double = AkaruTokens.carouselInterval
    public static let continueInterval: Double = AkaruTokens.continueInterval
    public static let tooltipDelay: Double = AkaruTokens.tooltipDelay
    public static let popupCloseDelay: Double = AkaruTokens.popupCloseDelay
    public static let revealStagger: Double = AkaruTokens.revealStagger
    public static let revealWord: Double = AkaruTokens.revealWord
    public static let miniPlayer: Double = AkaruTokens.miniPlayer

    public static let springPillDuration: Double = 0.3
    public static let springPageDuration: Double = 0.42
    public static let springHeroDuration: Double = 0.75
    public static let railExpandIntentDelay: Double = 0.16
    public static let railCollapseDelay: Double = 0.22
    public static let railExpandWidthDuration: Double = 0.26
    public static let railCollapseWidthDuration: Double = 0.2
    public static let railCoastDuration: Double = 0.22
    public static let toggleSwitchTrackDuration: Double = 0.14
    public static let toggleSwitchThumbDuration: Double = 0.15

    public static let hoverScaleButton: CGFloat = AkaruTokens.hoverScaleButton
    public static let hoverScaleIconButton: CGFloat = AkaruTokens.hoverScaleIconButton
    public static let pressScaleButton: CGFloat = AkaruTokens.pressScaleButton
    public static let pressScaleIconButton: CGFloat = AkaruTokens.pressScaleIconButton
    public static let posterZoom: CGFloat = AkaruTokens.posterZoom
    public static let iconTiltScale: CGFloat = AkaruTokens.iconTiltScale
    public static let iconTiltDegrees: Double = AkaruTokens.iconTiltDegrees

    public static let easePress: Animation = .timingCurve(
        Double(AkaruTokens.easePress.0),
        Double(AkaruTokens.easePress.1),
        Double(AkaruTokens.easePress.2),
        Double(AkaruTokens.easePress.3),
        duration: press
    )

    public static let easeMiniPlayer: Animation = .timingCurve(
        Double(AkaruTokens.easeMiniPlayer.0),
        Double(AkaruTokens.easeMiniPlayer.1),
        Double(AkaruTokens.easeMiniPlayer.2),
        Double(AkaruTokens.easeMiniPlayer.3),
        duration: miniPlayer
    )

    public static let springPill: Animation = .interpolatingSpring(
        mass: AkaruTokens.springPill.mass,
        stiffness: AkaruTokens.springPill.stiffness,
        damping: AkaruTokens.springPill.damping
    )

    public static let springPage: Animation = .interpolatingSpring(
        mass: AkaruTokens.springPage.mass,
        stiffness: AkaruTokens.springPage.stiffness,
        damping: AkaruTokens.springPage.damping
    )

    public static let springHero: Animation = .interpolatingSpring(
        mass: AkaruTokens.springHero.mass,
        stiffness: AkaruTokens.springHero.stiffness,
        damping: AkaruTokens.springHero.damping
    )

    public static let fadeFastAnimation: Animation = .easeInOut(duration: fadeFast)
    public static let zoomAnimation: Animation = .easeOut(duration: zoom)
    public static let dotsAnimation: Animation = .easeInOut(duration: dots)
    public static let homeBannerDimAnimation: Animation = .easeInOut(duration: homeBannerDim)

    public static func resolving(_ animation: Animation, reducedMotion: Bool) -> Animation? {
        reducedMotion ? nil : animation
    }
}
