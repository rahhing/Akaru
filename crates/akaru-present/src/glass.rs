use std::cell::Cell;

use block2::RcBlock;
use objc2::{MainThreadMarker, MainThreadOnly, Message, rc::Retained, runtime::AnyClass};
use objc2_core_foundation::CGRect;
use objc2_ui_kit::{
    UIBlurEffect, UIBlurEffectStyle, UIColor, UICornerConfiguration, UICornerRadius, UIGlassEffect,
    UIGlassEffectStyle, UIView, UIViewAnimationOptions, UIViewAutoresizing, UIVisualEffect,
    UIVisualEffectView,
};

use crate::FrostRegion;

const APPEARING: f64 = 0.3;
const LEAVING: f64 = 0.15;
const AT_ONCE: f64 = 0.0;

pub(crate) fn is_offered() -> bool {
    AnyClass::get(c"UIGlassEffect").is_some()
}

#[derive(Clone, Copy, PartialEq)]
enum Look {
    Out,
    Frosted,
    Liquid { tint: f32 },
}

pub(crate) struct Sheet {
    view: Retained<UIVisualEffectView>,
    place: Cell<Option<(CGRect, f64)>>,
    strength: Cell<f32>,
    look: Cell<Look>,
    main: MainThreadMarker,
}

impl Sheet {
    pub(crate) fn on(stage: &UIView, main: MainThreadMarker) -> Self {
        let view = UIVisualEffectView::initWithEffect(UIVisualEffectView::alloc(main), None);

        view.setHidden(true);
        stage.addSubview(&view);

        Self {
            view,
            place: Cell::default(),
            strength: Cell::default(),
            look: Cell::new(Look::Out),
            main,
        }
    }

    pub(crate) fn show(&self, region: &FrostRegion, place: CGRect, radius: f64) {
        let strength = region.strength.min(1.0);
        let before = self.strength.replace(strength);

        self.lay(place, radius, region.liquid);
        self.view.setHidden(false);

        if !region.liquid {
            self.wear(Look::Frosted, AT_ONCE);
            self.view.setAlpha(f64::from(strength));
        } else if strength < before {
            self.wear(Look::Out, LEAVING);
        } else {
            let still = before == 0.0 && strength == 1.0;

            self.wear(
                Look::Liquid { tint: region.tint },
                if still { AT_ONCE } else { APPEARING },
            );
        }
    }

    pub(crate) fn remove(&self) {
        if self.strength.replace(0.0) > 0.0 {
            self.wear(Look::Out, AT_ONCE);
            self.view.setHidden(true);
        }
    }

    fn lay(&self, place: CGRect, radius: f64, liquid: bool) {
        if self.place.replace(Some((place, radius))) == Some((place, radius)) {
            return;
        }

        self.view.setFrame(place);

        if liquid {
            self.view.setCornerConfiguration(
                &UICornerConfiguration::configurationWithUniformRadius(
                    &UICornerRadius::fixedRadius(radius),
                ),
            );
        } else {
            self.view.setClipsToBounds(true);
            self.view.layer().setCornerRadius(radius);
        }
    }

    fn wear(&self, look: Look, duration: f64) {
        if self.look.replace(look) == look {
            return;
        }

        let effect = self.effect(look);

        if duration == AT_ONCE {
            self.view.setEffect(effect.as_deref());
            return;
        }

        let view = self.view.retain();
        let change = RcBlock::new(move || view.setEffect(effect.as_deref()));

        UIView::animateWithDuration_delay_options_animations_completion(
            duration,
            0.0,
            UIViewAnimationOptions::BeginFromCurrentState | UIViewAnimationOptions::CurveEaseOut,
            &change,
            None,
            self.main,
        );
    }

    fn effect(&self, look: Look) -> Option<Retained<UIVisualEffect>> {
        match look {
            Look::Out => None,
            Look::Frosted => Some(Retained::into_super(UIBlurEffect::effectWithStyle(
                UIBlurEffectStyle::SystemUltraThinMaterialDark,
                self.main,
            ))),

            Look::Liquid { tint } => {
                let glass = UIGlassEffect::effectWithStyle(UIGlassEffectStyle::Regular, self.main);

                glass.setTintColor(Some(
                    &UIColor::blackColor().colorWithAlphaComponent(f64::from(tint)),
                ));

                Some(Retained::into_super(glass))
            }
        }
    }
}

pub(crate) struct Shade {
    view: Retained<UIView>,
    depth: Cell<f32>,
}

impl Shade {
    pub(crate) fn on(stage: &UIView, main: MainThreadMarker) -> Self {
        let view = UIView::initWithFrame(UIView::alloc(main), stage.bounds());

        view.setAutoresizingMask(
            UIViewAutoresizing::FlexibleWidth | UIViewAutoresizing::FlexibleHeight,
        );
        view.setBackgroundColor(Some(&UIColor::blackColor()));
        view.setHidden(true);
        stage.addSubview(&view);

        Self {
            view,
            depth: Cell::default(),
        }
    }

    pub(crate) fn deepen(&self, depth: f32) {
        if self.depth.replace(depth) != depth {
            self.view.setAlpha(f64::from(depth));
            self.view.setHidden(depth == 0.0);
        }
    }
}
