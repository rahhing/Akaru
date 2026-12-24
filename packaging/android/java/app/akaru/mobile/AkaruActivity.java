package app.akaru.mobile;

import android.app.NativeActivity;
import android.os.Bundle;

public final class AkaruActivity extends NativeActivity {
    static {
        System.loadLibrary("akaru");
    }

    @Override
    protected void onCreate(Bundle state) {
        DeviceState.follow(this);
        super.onCreate(state);
    }
}
