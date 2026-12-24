package app.akaru.mobile;

import android.app.NativeActivity;
import android.content.Intent;
import android.os.Build;
import android.os.Bundle;
import android.view.View;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;

public final class AkaruActivity extends NativeActivity {
    @SuppressWarnings("deprecation")
    private static final int WITHOUT_BARS = View.SYSTEM_UI_FLAG_FULLSCREEN
            | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
            | View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY;

    static {
        System.loadLibrary("akaru");
    }

    @Override
    protected void onCreate(Bundle state) {
        DeviceState.follow(this);
        super.onCreate(state);
        VideoSurface.attach(this);
    }

    @Override
    protected void onDestroy() {
        VideoSurface.detached();
        super.onDestroy();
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

    @Override
    @SuppressWarnings("deprecation")
    public void onBackPressed() {
        moveTaskToBack(true);
    }
}
