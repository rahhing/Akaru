package app.akaru.mobile;

import android.app.NativeActivity;
import android.app.PictureInPictureUiState;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.content.res.Configuration;
import android.graphics.PixelFormat;
import android.graphics.Rect;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.system.ErrnoException;
import android.system.Os;
import android.text.Editable;
import android.util.Log;
import android.util.Rational;
import android.view.SurfaceHolder;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.EditorInfo;
import android.window.OnBackInvokedDispatcher;

public final class AkaruActivity extends NativeActivity {
    private static final String SLINT = "dev.slint.android.SlintAndroidJavaHelper";
    private static final String SLINT_INPUT = "dev.slint.android.SlintInputView";
    private static final String AS_A_TAB = "android.support.customtabs.extra.SESSION";

    @SuppressWarnings("deprecation")
    private static final int WITHOUT_BARS = View.SYSTEM_UI_FLAG_FULLSCREEN
            | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
            | View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY;

    private volatile boolean signsIn;

    static {
        System.loadLibrary("akaru");
    }

    private final PictureInPicture smallWindow = new PictureInPicture(this, this::catchUp);

    private SurfaceHolder missed;

    private View slintInput;

    private static native boolean isNewest(int count);

    private static native void screenReaderConnects();

    private static native void slintIsThere(Class<?> slint);

    private static native void wentBack();

    @Override
    protected void onCreate(Bundle state) {
        nameTemporaryFolder();
        DeviceState.follow(this);
        super.onCreate(state);
        smallWindow.show(VideoSurface.attach(this));
    }

    @Override
    protected void onStart() {
        super.onStart();
        smallWindow.started();
    }

    @Override
    protected void onResume() {
        super.onResume();
        smallWindow.resumed();
    }

    @Override
    protected void onUserLeaveHint() {
        super.onUserLeaveHint();
        smallWindow.leaves();
    }

    @Override
    protected void onPause() {
        smallWindow.paused();
        super.onPause();
    }

    @Override
    protected void onStop() {
        super.onStop();
        smallWindow.stopped();
    }

    @Override
    protected void onDestroy() {
        VideoSurface.detached();
        super.onDestroy();
    }

    @Override
    public void onPictureInPictureModeChanged(boolean small, Configuration configuration) {
        super.onPictureInPictureModeChanged(small, configuration);
        smallWindow.changed(small);
    }

    @Override
    public void onPictureInPictureUiStateChanged(PictureInPictureUiState state) {
        super.onPictureInPictureUiStateChanged(state);

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.VANILLA_ICE_CREAM
                && state.isTransitioningToPip()) {
            smallWindow.shrinks();
        }
    }

    @Override
    public void surfaceChanged(SurfaceHolder holder, int format, int width, int height) {
        if (smallWindow.isSmall()) {
            missed = holder;
            surfaceRedrawNeeded(holder);
        } else {
            missed = null;
            super.surfaceChanged(holder, format, width, height);
        }
    }

    @Override
    public void surfaceDestroyed(SurfaceHolder holder) {
        missed = null;
        super.surfaceDestroyed(holder);
    }

    @Override
    public void surfaceRedrawNeeded(SurfaceHolder holder) {
        super.surfaceRedrawNeeded(holder);

        if (smallWindow.changesSize()) {
            super.surfaceRedrawNeeded(holder);
        }
    }

    @Override
    public void onGlobalLayout() {
        if (!smallWindow.isSmall()) {
            super.onGlobalLayout();
        }
    }

    private void catchUp() {
        if (missed != null && missed.getSurface().isValid()) {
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

    void followFilm(boolean opensByItself, int[] shape, int[] picture, int[] buttons) {
        smallWindow.follow(
                opensByItself,
                new Rational(shape[0], shape[1]),
                new Rect(picture[0], picture[1], picture[2], picture[3]),
                buttons);
    }

    void forgetFilm() {
        smallWindow.forget();
    }

    void openSmallWindow() {
        smallWindow.open();
    }

    void closeSmallWindow() {
        smallWindow.close();
    }

    private void nameTemporaryFolder() {
        try {
            Os.setenv("TMPDIR", getCacheDir().getPath(), true);
        } catch (ErrnoException error) {
            Log.w("Akaru", "The temporary folder has no name", error);
        }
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

    void listenForTyping() {
        runOnUiThread(this::findSlint);
    }

    private void findSlint() {
        ViewGroup views = findViewById(android.R.id.content);

        for (int place = 0; place < views.getChildCount(); place++) {
            View view = views.getChildAt(place);

            if (view.getClass().getName().equals(SLINT_INPUT)) {
                slintInput = view;
                try {
                    slintIsThere(view.getClass().getClassLoader().loadClass(SLINT));
                } catch (ClassNotFoundException error) {
                    Log.w("Akaru", "Slint has changed", error);
                }
            }
        }
    }

    void holdWord(String text, int from, int to, int count) {
        runOnUiThread(
                () -> {
                    if (slintInput != null && isNewest(count)) {
                        holdWordIn(slintInput, text, from, to);
                    }
                });
    }

    private static void holdWordIn(View field, String text, int from, int to) {
        BaseInputConnection typing =
                (BaseInputConnection) field.onCreateInputConnection(new EditorInfo());
        Editable written = typing.getEditable();
        boolean isLost = BaseInputConnection.getComposingSpanStart(written) != from
                || BaseInputConnection.getComposingSpanEnd(written) != to;

        if (isLost && written.toString().equals(text)) {
            typing.setComposingRegion(from, to);
        }
    }

    void keepScreenOn(boolean on) {
        int kept = WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON;

        runOnUiThread(() -> getWindow().setFlags(on ? kept : 0, kept));
    }

    boolean openSignIn(String address) {
        Bundle tab = new Bundle();

        tab.putBinder(AS_A_TAB, null);
        try {
            startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(address)).putExtras(tab));
            signsIn = true;
        } catch (ActivityNotFoundException error) {
            return false;
        }

        return true;
    }

    void closeSignIn() {
        if (!signsIn) {
            return;
        }

        signsIn = false;
        startActivity(
                new Intent(this, AkaruActivity.class)
                        .addFlags(
                                Intent.FLAG_ACTIVITY_CLEAR_TOP | Intent.FLAG_ACTIVITY_SINGLE_TOP));
    }

    void end() {
        finishAndRemoveTask();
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
