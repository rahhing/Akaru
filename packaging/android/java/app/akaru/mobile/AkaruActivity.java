package app.akaru.mobile;

import android.annotation.TargetApi;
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
import android.util.Log;
import android.util.Rational;
import android.view.SurfaceHolder;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.window.OnBackInvokedDispatcher;
import dev.slint.android.SlintAndroidJavaHelper;
import java.util.List;
import java.util.Set;

public final class AkaruActivity extends NativeActivity {
    private static final String SLINT_INPUT = "dev.slint.android.SlintInputView";
    private static final Set<String> SCHEMES = Set.of("akaru", "akaru-link");
    private static final String AS_A_TAB = "android.support.customtabs.extra.SESSION";
    private static final float WITHOUT_A_SHADOW = -1000;
    private static final long LONGEST_WAIT_FOR_A_PICTURE = 3000;

    @SuppressWarnings("deprecation")
    private static final int WITHOUT_BARS = View.SYSTEM_UI_FLAG_FULLSCREEN
            | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
            | View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY;

    private volatile boolean signsIn;

    static {
        System.loadLibrary("akaru");
    }

    private final PictureInPicture smallWindow = new PictureInPicture(this, this::catchUp);

    private SurfaceHolder drawnOn;

    private SurfaceHolder missed;

    private Runnable waitingForAPicture;

    private int picturesToDraw;

    private View slintInput;

    private static native boolean isNewest(int count);

    private static native void screenReaderConnects();

    private static native void slintIsThere(Class<?> slint);

    private static native void wentBack();

    @Override
    protected void onCreate(Bundle state) {
        if (state != null || isFromTheListOfApps()) {
            forgetLink();
        }

        nameFolders();
        DeviceState.follow(this);
        super.onCreate(state);
        getWindow().getDecorView().setTranslationZ(WITHOUT_A_SHADOW);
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
        DeviceState.lookAgain();
        smallWindow.resumed();
    }

    @Override
    public void onRequestPermissionsResult(int asked, String[] permissions, int[] answers) {
        super.onRequestPermissionsResult(asked, permissions, answers);
        DownloadService.showAgain();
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
        noticeALostSurface();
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
    public void surfaceCreated(SurfaceHolder holder) {
        drawnOn = holder;
        super.surfaceCreated(holder);
    }

    @Override
    public void surfaceDestroyed(SurfaceHolder holder) {
        missed = null;
        endTheWait();

        if (drawnOn != null) {
            drawnOn = null;
            super.surfaceDestroyed(holder);
        }
    }

    private void noticeALostSurface() {
        if (drawnOn != null && !drawnOn.getSurface().isValid()) {
            Log.i("Akaru", "Android took the window without a word");
            surfaceDestroyed(drawnOn);
        }
    }

    @Override
    public void surfaceRedrawNeededAsync(SurfaceHolder holder, Runnable drawn) {
        endTheWait();
        waitingForAPicture = drawn;
        picturesToDraw = smallWindow.changesSize() ? 2 : 1;
        getWindow().getDecorView().postDelayed(() -> endTheWaitOf(drawn), LONGEST_WAIT_FOR_A_PICTURE);
        surfaceRedrawNeeded(holder);
    }

    void pictureIsDrawn() {
        runOnUiThread(this::countThePicture);
    }

    private void countThePicture() {
        picturesToDraw--;

        if (picturesToDraw <= 0) {
            endTheWait();
        }
    }

    private void endTheWaitOf(Runnable drawn) {
        if (waitingForAPicture == drawn) {
            endTheWait();
        }
    }

    private void endTheWait() {
        Runnable drawn = waitingForAPicture;

        waitingForAPicture = null;

        if (drawn != null) {
            drawn.run();
        }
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

    void holdTheEdge(int[] place) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) {
            return;
        }

        Rect held = new Rect(place[0], place[1], place[2], place[3]);

        runOnUiThread(() -> keepFromBack(held));
    }

    @TargetApi(Build.VERSION_CODES.Q)
    private void keepFromBack(Rect held) {
        if (getWindow().getDecorView().isAttachedToWindow()) {
            getWindow().setSystemGestureExclusionRects(held.isEmpty() ? List.of() : List.of(held));
        }
    }

    void openSmallWindow() {
        smallWindow.open();
    }

    void closeSmallWindow() {
        smallWindow.close();
    }

    private void nameFolders() {
        String folder = getCacheDir().getPath();

        try {
            Os.setenv("TMPDIR", folder, true);
            Os.setenv("FONTCONFIG_FILE", folder + "/fonts.list", true);
        } catch (ErrnoException error) {
            Log.w("Akaru", "The folder for temporary files has no name", error);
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
                meetSlint(view);
            }
        }
    }

    private void meetSlint(View input) {
        Class<?> ours = SlintAndroidJavaHelper.class;

        if (input.getClass().getClassLoader() != ours.getClassLoader()) {
            Log.e("Akaru", "Slint brought its own class for the keyboard");
            return;
        }

        slintInput = input;
        slintIsThere(ours);
        Log.i("Akaru", "The keyboard writes through Akaru's copy of Slint's class");
    }

    void typedIsWritten(int count) {
        runOnUiThread(
                () -> {
                    if (slintInput != null && isNewest(count)) {
                        SlintAndroidJavaHelper.textIsWritten(slintInput);
                    }
                });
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

        if (!smallWindow.asksToGrow(intent)) {
            setIntent(intent);
            smallWindow.openedAgain();
        }
    }

    String takeLink(int longest) {
        Uri link = getIntent().getData();

        if (link == null || link.getScheme() == null || !SCHEMES.contains(link.getScheme())) {
            return null;
        }

        String text = link.toString();

        forgetLink();
        return text.substring(0, Math.min(text.length(), longest));
    }

    private boolean isFromTheListOfApps() {
        return (getIntent().getFlags() & Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) != 0;
    }

    private void forgetLink() {
        setIntent(new Intent(getIntent()).setData(null));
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
