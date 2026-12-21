import QuartzCore

private struct UncheckedLayerBox: @unchecked Sendable {
    let layer: AkaruMetalLayer
}

final class AkaruMetalLayer: CAMetalLayer, @unchecked Sendable {
    override var drawableSize: CGSize {
        get {
            super.drawableSize
        }
        set {
            if Int(newValue.width) > 1 && Int(newValue.height) > 1 {
                super.drawableSize = newValue
            }
        }
    }

    override var wantsExtendedDynamicRangeContent: Bool {
        get {
            super.wantsExtendedDynamicRangeContent
        }
        set {
            if Thread.isMainThread {
                super.wantsExtendedDynamicRangeContent = newValue
            } else {
                let box = UncheckedLayerBox(layer: self)
                DispatchQueue.main.sync {
                    box.layer.setExtendedDynamicRange(newValue)
                }
            }
        }
    }

    private func setExtendedDynamicRange(_ enabled: Bool) {
        super.wantsExtendedDynamicRangeContent = enabled
    }
}
