package app.akaru.mobile;

import android.app.NativeActivity;
import android.os.Build;
import android.os.Bundle;
import android.system.ErrnoException;
import android.system.Os;
import android.util.Log;
import android.view.ViewGroup;
import android.view.WindowManager;
import android.window.OnBackInvokedDispatcher;

public final class AkaruActivity extends NativeActivity {
    private static final String SLINT = "dev.slint.android.SlintAndroidJavaHelper";
    private static final String SLINT_INPUT = "dev.slint.android.SlintInputView";

    static {
        System.loadLibrary("akaru");
    }

    private static native void screenReaderConnects();

    private static native void slintIsThere(Class<?> slint);

    private static native void wentBack();

    @Override
    protected void onCreate(Bundle kept) {
        nameTemporaryFolder();
        super.onCreate(kept);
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

    void end() {
        finishAndRemoveTask();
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
