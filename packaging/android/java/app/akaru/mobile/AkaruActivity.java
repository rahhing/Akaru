package app.akaru.mobile;

import android.app.NativeActivity;

public final class AkaruActivity extends NativeActivity {
    static {
        System.loadLibrary("akaru");
    }
}
