use std::cell::OnceCell;

use objc2::rc::Retained;
use objc2_ui_kit::{
    UIImpactFeedbackGenerator, UIImpactFeedbackStyle, UINotificationFeedbackGenerator,
    UINotificationFeedbackType, UISelectionFeedbackGenerator, UIView,
};

use crate::MotorTap;

struct Motor {
    step: Retained<UISelectionFeedbackGenerator>,
    firm: Retained<UIImpactFeedbackGenerator>,
    fail: Retained<UINotificationFeedbackGenerator>,
}

thread_local! {
    static MOTOR: OnceCell<Motor> = const { OnceCell::new() };
}

pub fn tie_to(view: &UIView) {
    MOTOR.with(|motor| {
        motor.get_or_init(|| Motor {
            step: UISelectionFeedbackGenerator::feedbackGeneratorForView(view),
            firm: UIImpactFeedbackGenerator::feedbackGeneratorWithStyle_forView(
                UIImpactFeedbackStyle::Medium,
                view,
            ),
            fail: UINotificationFeedbackGenerator::feedbackGeneratorForView(view),
        });
    });
}

pub fn tap(strength: MotorTap) {
    MOTOR.with(|motor| {
        let Some(motor) = motor.get() else { return };

        match strength {
            MotorTap::Step => motor.step.selectionChanged(),
            MotorTap::Firm => motor.firm.impactOccurred(),
            MotorTap::Fail => motor
                .fail
                .notificationOccurred(UINotificationFeedbackType::Error),
        }
    });
}
