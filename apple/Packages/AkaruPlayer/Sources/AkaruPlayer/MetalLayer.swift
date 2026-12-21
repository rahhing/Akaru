import QuartzCore

private struct LayerReference: Sendable {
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
                let reference = LayerReference(layer: self)

                DispatchQueue.main.sync {
                    reference.layer.setExtendedDynamicRange(newValue)
                }
            }
        }
    }

    private func setExtendedDynamicRange(_ enabled: Bool) {
        super.wantsExtendedDynamicRangeContent = enabled
    }
}
