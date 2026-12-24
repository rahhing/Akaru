package app.akaru.mobile;

import android.app.Activity;
import android.app.AppOpsManager;
import android.app.PictureInPictureParams;
import android.app.RemoteAction;
import android.content.pm.PackageManager;
import android.graphics.Rect;
import android.graphics.drawable.Icon;
import android.os.Build;
import android.os.Process;
import android.util.Rational;
import android.view.View;
import java.util.List;

final class PictureInPicture {
    private static final Rational WIDEST = new Rational(239, 100);
    private static final Rational TALLEST = new Rational(100, 239);
    private static final boolean ENTERS_BY_ITSELF =
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.S;

    private final Activity activity;

    private PictureInPictureParams film;
    private boolean playing;

    PictureInPicture(Activity activity) {
        this.activity = activity;
    }

    static native void changed(boolean small);

    @SuppressWarnings("deprecation")
    boolean isOffered() {
        boolean known = activity.getPackageManager()
                .hasSystemFeature(PackageManager.FEATURE_PICTURE_IN_PICTURE);
        int permission = activity.getSystemService(AppOpsManager.class).checkOpNoThrow(
                AppOpsManager.OPSTR_PICTURE_IN_PICTURE,
                Process.myUid(),
                activity.getPackageName());

        return known && permission == AppOpsManager.MODE_ALLOWED;
    }

    void follow(boolean plays, int width, int height, int left, int top, int right, int bottom) {
        activity.runOnUiThread(() -> {
            PictureInPictureParams.Builder next = new PictureInPictureParams.Builder()
                    .setAspectRatio(shape(width, height))
                    .setSourceRectHint(new Rect(left, top, right, bottom))
                    .setActions(List.of(
                            button(R.drawable.back_10, "Back 10 seconds", PictureButton.BACK),
                            plays
                                    ? button(R.drawable.pause, "Pause", PictureButton.PAUSE)
                                    : button(R.drawable.play, "Play", PictureButton.PLAY),
                            button(
                                    R.drawable.forward_10,
                                    "Forward 10 seconds",
                                    PictureButton.FORWARD)));

            if (ENTERS_BY_ITSELF) {
                next.setAutoEnterEnabled(plays);
            }

            playing = plays;
            film = next.build();
            activity.setPictureInPictureParams(film);
        });
    }

    void forget() {
        activity.runOnUiThread(() -> {
            playing = false;
            film = null;

            if (ENTERS_BY_ITSELF) {
                activity.setPictureInPictureParams(
                        new PictureInPictureParams.Builder().setAutoEnterEnabled(false).build());
            }
            if (activity.isInPictureInPictureMode()) {
                activity.moveTaskToBack(true);
            }
        });
    }

    void enter() {
        activity.runOnUiThread(() -> {
            if (film != null) {
                activity.enterPictureInPictureMode(film);
            }
        });
    }

    void leaveAkaru() {
        if (playing && !ENTERS_BY_ITSELF && isOffered()) {
            enter();
        }
    }

    void change(boolean small) {
        if (small) {
            changed(true);
        } else {
            activity.getWindow().getDecorView().addOnLayoutChangeListener(new Grown());
        }
    }

    void focus() {
        if (!activity.isInPictureInPictureMode()) {
            changed(false);
        }
    }

    private RemoteAction button(int icon, String name, int button) {
        return new RemoteAction(
                Icon.createWithResource(activity, icon),
                name,
                name,
                PictureButton.press(activity, button));
    }

    private static Rational shape(int width, int height) {
        Rational shape = new Rational(width, height);

        if (shape.compareTo(WIDEST) > 0) {
            return WIDEST;
        }

        return shape.compareTo(TALLEST) < 0 ? TALLEST : shape;
    }

    private static final class Grown implements View.OnLayoutChangeListener {
        @Override
        public void onLayoutChange(
                View window,
                int left,
                int top,
                int right,
                int bottom,
                int leftBefore,
                int topBefore,
                int rightBefore,
                int bottomBefore) {
            window.removeOnLayoutChangeListener(this);
            changed(false);
        }
    }
}
