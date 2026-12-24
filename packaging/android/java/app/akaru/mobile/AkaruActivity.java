package app.akaru.mobile;

import android.app.NativeActivity;
import android.app.PictureInPictureUiState;
import android.content.res.Configuration;
import android.graphics.Rect;
import android.os.Build;
import android.os.Bundle;
import android.view.SurfaceHolder;
import android.view.WindowManager;

public final class AkaruActivity extends NativeActivity {
    static {
        System.loadLibrary("akaru");
    }

    private final PictureInPicture picture = new PictureInPicture(this);

    int smallWindowButtons() {
        return PictureInPicture.isKnown(this)
                ? Math.max(1, getMaxNumPictureInPictureActions())
                : 0;
    }

    void followFilm(
            boolean opensByItself,
            int width,
            int height,
            int left,
            int top,
            int right,
            int bottom,
            int[] buttons) {
        picture.follow(
                opensByItself, width, height, new Rect(left, top, right, bottom), buttons);
    }

    void forgetFilm() {
        picture.forget();
    }

    void openSmallWindow() {
        picture.open();
    }

    void closeSmallWindow() {
        picture.close();
    }

    void keepScreenOn(boolean on) {
        int kept = WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON;

        runOnUiThread(() -> getWindow().setFlags(on ? kept : 0, kept));
    }

    @Override
    protected void onCreate(Bundle state) {
        DeviceState.follow(this);

        super.onCreate(state);

        picture.show(VideoSurface.attach(this));
    }

    @Override
    protected void onStart() {
        super.onStart();

        picture.started();
    }

    @Override
    protected void onResume() {
        super.onResume();

        picture.resumed();
    }

    @Override
    protected void onUserLeaveHint() {
        super.onUserLeaveHint();

        picture.leaves();
    }

    @Override
    protected void onPause() {
        picture.paused();

        super.onPause();
    }

    @Override
    protected void onStop() {
        super.onStop();

        picture.stopped();
    }

    @Override
    protected void onDestroy() {
        VideoSurface.detached();

        super.onDestroy();
    }

    @Override
    public void onPictureInPictureModeChanged(boolean small, Configuration configuration) {
        super.onPictureInPictureModeChanged(small, configuration);

        picture.changed(small);
    }

    @Override
    public void onPictureInPictureUiStateChanged(PictureInPictureUiState state) {
        super.onPictureInPictureUiStateChanged(state);

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.VANILLA_ICE_CREAM
                && state.isTransitioningToPip()) {
            picture.shrinks();
        }
    }

    @Override
    public void surfaceChanged(SurfaceHolder holder, int format, int width, int height) {
        if (!picture.isSmall()) {
            super.surfaceChanged(holder, format, width, height);
        }
    }

    @Override
    public void onGlobalLayout() {
        if (!picture.isSmall()) {
            super.onGlobalLayout();
        }
    }

    @Override
    @SuppressWarnings("deprecation")
    public void onBackPressed() {
        moveTaskToBack(true);
    }
}
