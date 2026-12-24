package app.akaru.mobile;

import android.app.NativeActivity;
import android.os.Bundle;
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

    @Override
    @SuppressWarnings("deprecation")
    public void onBackPressed() {
        moveTaskToBack(true);
    }
}
