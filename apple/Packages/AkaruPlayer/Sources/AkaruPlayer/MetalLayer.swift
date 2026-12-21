import QuartzCore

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
                DispatchQueue.main.sync {
                    self.setExtendedDynamicRange(newValue)
                }
            }
        }
    }

    private func setExtendedDynamicRange(_ enabled: Bool) {
        super.wantsExtendedDynamicRangeContent = enabled
    }
}
