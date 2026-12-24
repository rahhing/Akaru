package app.akaru.mobile;

import android.app.NativeActivity;
import android.app.PictureInPictureUiState;
import android.content.Intent;
import android.content.res.Configuration;
import android.graphics.PixelFormat;
import android.graphics.Rect;
import android.os.Build;
import android.os.Bundle;
import android.view.SurfaceHolder;
import android.view.View;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.window.OnBackInvokedDispatcher;

public final class AkaruActivity extends NativeActivity {
    @SuppressWarnings("deprecation")
    private static final int WITHOUT_BARS = View.SYSTEM_UI_FLAG_FULLSCREEN
            | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
            | View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY;

    static {
        System.loadLibrary("akaru");
    }

    private final PictureInPicture picture = new PictureInPicture(this, this::catchUp);

    private SurfaceHolder missed;

    private static native void screenReaderConnects();

    private static native void wentBack();

    @Override
    protected void onCreate(Bundle state) {
        DeviceState.follow(this);
        super.onCreate(state);
        picture.show(VideoSurface.attach(this));
    }

    @Override
    protected void onStart() {
        super.onStart();
        picture.started();
    }

    @Override
    protected void onResume() {
        super.onResume();
        picture.resumed();
    }

    @Override
    protected void onUserLeaveHint() {
        super.onUserLeaveHint();
        picture.leaves();
    }

    @Override
    protected void onPause() {
        picture.paused();
        super.onPause();
    }

    @Override
    protected void onStop() {
        super.onStop();
        picture.stopped();
    }

    @Override
    protected void onDestroy() {
        VideoSurface.detached();
        super.onDestroy();
    }

    @Override
    public void onPictureInPictureModeChanged(boolean small, Configuration configuration) {
        super.onPictureInPictureModeChanged(small, configuration);
        picture.changed(small);
    }

    @Override
    public void onPictureInPictureUiStateChanged(PictureInPictureUiState state) {
        super.onPictureInPictureUiStateChanged(state);

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.VANILLA_ICE_CREAM
                && state.isTransitioningToPip()) {
            picture.shrinks();
        }
    }

    @Override
    public void surfaceChanged(SurfaceHolder holder, int format, int width, int height) {
        if (picture.isSmall()) {
            missed = holder;
        } else {
            missed = null;
            super.surfaceChanged(holder, format, width, height);
        }
    }

    @Override
    public void onGlobalLayout() {
        if (!picture.isSmall()) {
            super.onGlobalLayout();
        }
    }

    private void catchUp() {
        if (missed != null) {
            Rect size = missed.getSurfaceFrame();

            surfaceChanged(missed, PixelFormat.TRANSLUCENT, size.width(), size.height());
        }

        onGlobalLayout();
    }

    int smallWindowButtons() {
        return PictureInPicture.isKnown(this)
                ? Math.max(1, getMaxNumPictureInPictureActions())
                : 0;
    }

    void followFilm(
            boolean opensByItself,
            int width,
            int height,
            int left,
            int top,
            int right,
            int bottom,
            int[] buttons) {
        picture.follow(
                opensByItself, width, height, new Rect(left, top, right, bottom), buttons);
    }

    void forgetFilm() {
        picture.forget();
    }

    void openSmallWindow() {
        picture.open();
    }

    void closeSmallWindow() {
        picture.close();
    }

    void connectScreenReader() {
        screenReaderConnects();
    }

    boolean listenForBack() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) {
            return false;
        }

        runOnUiThread(
                () ->
                        getOnBackInvokedDispatcher()
                                .registerOnBackInvokedCallback(
                                        OnBackInvokedDispatcher.PRIORITY_DEFAULT,
                                        AkaruActivity::wentBack));

        return true;
    }

    void keepScreenOn(boolean on) {
        int kept = WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON;

        runOnUiThread(() -> getWindow().setFlags(on ? kept : 0, kept));
    }

    void showBars(boolean shown) {
        runOnUiThread(() -> {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                showInsets(shown);
            } else {
                showBarsOfOldAndroid(shown);
            }
        });
    }

    private void showInsets(boolean shown) {
        WindowInsetsController bars = getWindow().getInsetsController();

        bars.setSystemBarsBehavior(
                WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);

        if (shown) {
            bars.show(WindowInsets.Type.systemBars());
        } else {
            bars.hide(WindowInsets.Type.systemBars());
        }
    }

    @SuppressWarnings("deprecation")
    private void showBarsOfOldAndroid(boolean shown) {
        View window = getWindow().getDecorView();
        int others = window.getSystemUiVisibility() & ~WITHOUT_BARS;

        window.setSystemUiVisibility(shown ? others : others | WITHOUT_BARS);
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
    }

    void leave() {
        runOnUiThread(this::finish);
    }

    @Override
    public void finish() {
        if (!moveTaskToBack(true)) {
            super.finish();
        }
    }
}
