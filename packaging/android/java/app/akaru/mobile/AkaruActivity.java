package app.akaru.mobile;

import android.app.NativeActivity;
import android.content.Intent;
import android.view.WindowManager;

public final class AkaruActivity extends NativeActivity {
    static {
        System.loadLibrary("akaru");
    }

    void keepScreenOn(boolean on) {
        int kept = WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON;

        runOnUiThread(() -> getWindow().setFlags(on ? kept : 0, kept));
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
