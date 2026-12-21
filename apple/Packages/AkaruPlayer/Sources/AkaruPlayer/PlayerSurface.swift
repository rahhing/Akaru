import SwiftUI

#if canImport(UIKit)
import UIKit

public struct PlayerSurface: UIViewRepresentable {
    private let player: MPVPlayer

    public init(player: MPVPlayer) {
        self.player = player
    }

    public func makeUIView(context: Context) -> PlayerSurfaceView {
        let view = PlayerSurfaceView()
        view.attach(metalLayer: player.metalLayer)
        return view
    }

    public func updateUIView(_ uiView: PlayerSurfaceView, context: Context) {
        uiView.attach(metalLayer: player.metalLayer)
    }
}

public final class PlayerSurfaceView: UIView {
    private weak var hostedLayer: CALayer?

    override init(frame: CGRect) {
        super.init(frame: frame)
        backgroundColor = .black
        isOpaque = true
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) is unavailable")
    }

    func attach(metalLayer: CAMetalLayer) {
        if hostedLayer !== metalLayer {
            hostedLayer?.removeFromSuperlayer()
            metalLayer.backgroundColor = UIColor.black.cgColor
            metalLayer.framebufferOnly = true
            metalLayer.contentsGravity = .resizeAspect
            metalLayer.masksToBounds = true
            layer.addSublayer(metalLayer)
            hostedLayer = metalLayer
        }

        updateLayerFrame()
    }

    public override func layoutSubviews() {
        super.layoutSubviews()
        updateLayerFrame()
    }

    public override func didMoveToWindow() {
        super.didMoveToWindow()
        updateLayerFrame()
    }

    private func updateLayerFrame() {
        guard let hostedLayer else {
            return
        }

        let scale = window?.screen.nativeScale ?? traitCollection.displayScale

        CATransaction.begin()
        CATransaction.setDisableActions(true)
        hostedLayer.frame = bounds
        if scale > 0 {
            hostedLayer.contentsScale = scale
        }
        CATransaction.commit()
    }
}
#elseif canImport(AppKit)
import AppKit

public struct PlayerSurface: NSViewRepresentable {
    private let player: MPVPlayer

    public init(player: MPVPlayer) {
        self.player = player
    }

    public func makeNSView(context: Context) -> PlayerSurfaceView {
        let view = PlayerSurfaceView()
        view.attach(metalLayer: player.metalLayer)
        return view
    }

    public func updateNSView(_ nsView: PlayerSurfaceView, context: Context) {
        nsView.attach(metalLayer: player.metalLayer)
    }
}

public final class PlayerSurfaceView: NSView {
    private weak var hostedLayer: CALayer?

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layer?.backgroundColor = NSColor.black.cgColor
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) is unavailable")
    }

    func attach(metalLayer: CAMetalLayer) {
        wantsLayer = true
        if hostedLayer !== metalLayer {
            hostedLayer?.removeFromSuperlayer()
            metalLayer.backgroundColor = NSColor.black.cgColor
            metalLayer.framebufferOnly = true
            metalLayer.contentsGravity = .resizeAspect
            metalLayer.masksToBounds = true
            layer?.addSublayer(metalLayer)
            hostedLayer = metalLayer
        }

        updateLayerFrame()
    }

    public override func layout() {
        super.layout()
        updateLayerFrame()
    }

    public override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        updateLayerFrame()
    }

    private func updateLayerFrame() {
        guard let hostedLayer else {
            return
        }

        let scale = window?.backingScaleFactor ?? 2

        CATransaction.begin()
        CATransaction.setDisableActions(true)
        hostedLayer.frame = bounds
        if scale > 0 {
            hostedLayer.contentsScale = scale
        }
        CATransaction.commit()
    }
}
#endif
