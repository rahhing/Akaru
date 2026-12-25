package app.akaru.mobile;

import android.app.Activity;
import android.app.AppOpsManager;
import android.app.KeyguardManager;
import android.app.PictureInPictureParams;
import android.content.ActivityNotFoundException;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.graphics.Rect;
import android.net.Uri;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.os.PowerManager;
import android.os.Process;
import android.provider.Settings;
import android.util.Log;
import android.util.Rational;
import android.view.View;
import android.view.Window;
import java.util.List;
import java.util.stream.Collectors;
import java.util.stream.IntStream;

final class PictureInPicture implements View.OnLayoutChangeListener {
    private static final int SHRINKING = 0;
    private static final int SMALL = 1;
    private static final int LARGE = 2;
    private static final int STARTED = 3;
    private static final int RESUMED = 4;
    private static final int PAUSED = 5;
    private static final int STOPPED = 6;
    private static final int REFUSED = 7;
    private static final int FORBIDDEN = 8;

    private static final boolean SYSTEM_OPENS_IT =
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.S;
    private static final boolean STAYS_WITHOUT_A_SURFACE =
            Build.VERSION.SDK_INT < Build.VERSION_CODES.Q;
    private static final Rational USUAL = new Rational(16, 9);
    private static final String ITS_PAGE = "android.settings.PICTURE_IN_PICTURE_SETTINGS";
    private static final long GROWN_AT_LAST = 600;
    private static final long GROWS_BY_ITSELF = 400;

    private final Activity activity;
    private final Runnable catchUp;
    private final Handler main = new Handler(Looper.getMainLooper());
    private final Runnable grown = this::grown;
    private final Runnable grow = this::grow;

    private VideoSurface surface;
    private PictureInPictureParams film;
    private boolean opensByItself;
    private boolean entered;
    private boolean small;
    private boolean growing;
    private boolean leaving;
    private boolean stopped;

    PictureInPicture(Activity activity, Runnable catchUp) {
        this.activity = activity;
        this.catchUp = catchUp;
    }

    private static native void heard(int sign);

    static boolean isKnown(Context context) {
        return context.getPackageManager()
                .hasSystemFeature(PackageManager.FEATURE_PICTURE_IN_PICTURE);
    }

    void show(VideoSurface surface) {
        this.surface = surface;
    }

    boolean isSmall() {
        return small;
    }

    boolean changesSize() {
        return small || growing;
    }

    void follow(boolean opensByItself, Rational shape, Rect picture, int[] buttons) {
        activity.runOnUiThread(() -> {
            this.opensByItself = opensByItself;
            film = describe(shape, picture, buttons);

            if (!tell(film)) {
                film = describe(USUAL, picture, buttons);
                tell(film);
            }
        });
    }

    void forget() {
        activity.runOnUiThread(() -> {
            opensByItself = false;
            film = null;

            if (SYSTEM_OPENS_IT) {
                tell(new PictureInPictureParams.Builder().setAutoEnterEnabled(false).build());
            }
        });
    }

    void open() {
        activity.runOnUiThread(() -> {
            if (isForbidden()) {
                ask();
            } else if (!enter()) {
                heard(REFUSED);
            }
        });
    }

    void close() {
        activity.runOnUiThread(() -> {
            if (small) {
                activity.moveTaskToBack(true);
            }
        });
    }

    void started() {
        stopped = false;

        if (STAYS_WITHOUT_A_SURFACE && activity.isInMultiWindowMode()) {
            askForASurface();
        }

        heard(STARTED);
    }

    private void askForASurface() {
        Window window = activity.getWindow();

        window.setAttributes(window.getAttributes());
    }

    void resumed() {
        leaving = false;
        entered = false;
        heard(RESUMED);
    }

    void leaves() {
        leaving = true;

        if (!SYSTEM_OPENS_IT) {
            enterByItself();
        }
    }

    void paused() {
        if (leaving || !SYSTEM_OPENS_IT) {
            enterByItself();
        }

        heard(PAUSED);
    }

    void stopped() {
        stopped = true;
        entered = false;
        grown();
        heard(STOPPED);
    }

    void shrinks() {
        heard(SHRINKING);
    }

    void openedAgain() {
        if (small) {
            main.postDelayed(grow, GROWS_BY_ITSELF);
        }
    }

    boolean asksToGrow(Intent intent) {
        return (intent.getFlags() & Intent.FLAG_ACTIVITY_REORDER_TO_FRONT) != 0;
    }

    private void grow() {
        if (small) {
            activity.startActivity(new Intent(activity, activity.getClass())
                    .addFlags(Intent.FLAG_ACTIVITY_REORDER_TO_FRONT));
        }
    }

    void changed(boolean small) {
        this.small = small;
        entered = false;

        if (small) {
            stopWaiting();
            surface.fill(true);
            heard(SMALL);
            return;
        }

        growing = true;

        if (stopped) {
            grown();
        } else {
            activity.getWindow().getDecorView().addOnLayoutChangeListener(this);
            main.postDelayed(grown, GROWN_AT_LAST);
        }
    }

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
        if (right - left != rightBefore - leftBefore || bottom - top != bottomBefore - topBefore) {
            main.post(grown);
        }
    }

    private void grown() {
        if (growing) {
            stopWaiting();
            surface.fill(false);
            heard(LARGE);
            catchUp.run();
        }
    }

    private void stopWaiting() {
        growing = false;
        main.removeCallbacks(grown);
        activity.getWindow().getDecorView().removeOnLayoutChangeListener(this);
    }

    private void enterByItself() {
        boolean isLeft = !activity.isFinishing()
                && !activity.isChangingConfigurations()
                && !activity.isInMultiWindowMode()
                && activity.getSystemService(PowerManager.class).isInteractive()
                && !activity.getSystemService(KeyguardManager.class).isKeyguardLocked();

        if (opensByItself && isLeft && !isForbidden()) {
            enter();
        }
    }

    private boolean enter() {
        if (entered || small || activity.isInPictureInPictureMode()) {
            return true;
        }
        if (film == null) {
            return false;
        }

        try {
            entered = activity.enterPictureInPictureMode(film);
        } catch (IllegalStateException | IllegalArgumentException refused) {
            Log.w("Akaru", "the small window did not open", refused);
        }

        return entered;
    }

    private boolean tell(PictureInPictureParams params) {
        try {
            activity.setPictureInPictureParams(params);
            return true;
        } catch (IllegalStateException | IllegalArgumentException refused) {
            Log.w("Akaru", "the small window was not described", refused);
            return false;
        }
    }

    private PictureInPictureParams describe(Rational shape, Rect picture, int[] buttons) {
        PictureInPictureParams.Builder params = new PictureInPictureParams.Builder()
                .setAspectRatio(shape)
                .setSourceRectHint(picture)
                .setActions(IntStream.of(buttons)
                        .mapToObj(button -> PictureButton.show(activity, button))
                        .collect(Collectors.toList()));

        if (SYSTEM_OPENS_IT) {
            params.setAutoEnterEnabled(opensByItself).setSeamlessResizeEnabled(true);
        }

        return params.build();
    }

    @SuppressWarnings("deprecation")
    private boolean isForbidden() {
        int answer = activity.getSystemService(AppOpsManager.class).checkOpNoThrow(
                AppOpsManager.OPSTR_PICTURE_IN_PICTURE,
                Process.myUid(),
                activity.getPackageName());

        return answer == AppOpsManager.MODE_IGNORED || answer == AppOpsManager.MODE_ERRORED;
    }

    private void ask() {
        Uri akaru = Uri.fromParts("package", activity.getPackageName(), null);

        for (String page : List.of(ITS_PAGE, Settings.ACTION_APPLICATION_DETAILS_SETTINGS)) {
            try {
                activity.startActivity(new Intent(page, akaru));
                return;
            } catch (ActivityNotFoundException | SecurityException missing) {
                Log.w("Akaru", "this phone has no such page", missing);
            }
        }

        heard(FORBIDDEN);
    }
}
