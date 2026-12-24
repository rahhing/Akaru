package app.akaru.mobile;

import android.app.NativeActivity;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.system.ErrnoException;
import android.system.Os;
import android.util.Log;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;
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

    private static native void screenReaderConnects();

    private static native void slintIsThere(Class<?> slint);

    private static native void wentBack();

    @Override
    protected void onCreate(Bundle state) {
        nameTemporaryFolder();
        DeviceState.follow(this);
        super.onCreate(state);
        VideoSurface.attach(this);
    }

    @Override
    protected void onDestroy() {
        VideoSurface.detached();
        super.onDestroy();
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
            Class<?> view = views.getChildAt(place).getClass();

            if (view.getName().equals(SLINT_INPUT)) {
                try {
                    slintIsThere(view.getClassLoader().loadClass(SLINT));
                } catch (ClassNotFoundException error) {
                    Log.w("Akaru", "Slint has changed", error);
                }
            }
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
