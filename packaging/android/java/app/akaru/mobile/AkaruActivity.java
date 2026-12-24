package app.akaru.mobile;

import android.app.NativeActivity;

public final class AkaruActivity extends NativeActivity {
    static {
        System.loadLibrary("akaru");
    }

    @Override
    @SuppressWarnings("deprecation")
    public void onBackPressed() {
        moveTaskToBack(true);
    }
}
