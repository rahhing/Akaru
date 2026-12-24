use jni::{JValue, errors::Error, jni_sig, jni_str};

use super::{APP, with_activity};
use crate::MotorTap;

const LONG_PRESS: i32 = 0;
const CLOCK_TICK: i32 = 4;
const REJECT: i32 = 17;

pub fn tap(strength: MotorTap) {
    if let Err(error) = perform(strength) {
        eprintln!("akaru-slint: the motor did not move: {error}");
    }
}

fn perform(strength: MotorTap) -> Result<(), Error> {
    let Some(app) = APP.get() else {
        return Ok(());
    };
    let kind = match strength {
        MotorTap::Step => CLOCK_TICK,
        MotorTap::Firm => LONG_PRESS,
        MotorTap::Fail => REJECT,
    };

    with_activity(app, |env, activity| {
        let window = env
            .call_method(
                activity,
                jni_str!("getWindow"),
                jni_sig!("()Landroid/view/Window;"),
                &[],
            )?
            .l()?;
        let view = env
            .call_method(
                &window,
                jni_str!("getDecorView"),
                jni_sig!("()Landroid/view/View;"),
                &[],
            )?
            .l()?;

        env.call_method(
            &view,
            jni_str!("performHapticFeedback"),
            jni_sig!("(I)Z"),
            &[JValue::Int(kind)],
        )?
        .z()?;

        Ok(())
    })
}
