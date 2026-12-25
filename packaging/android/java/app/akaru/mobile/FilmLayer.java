package app.akaru.mobile;

import android.annotation.TargetApi;
import android.graphics.PixelFormat;
import android.os.Build;
import android.view.Surface;
import android.view.SurfaceControl;
import android.view.SurfaceView;

@TargetApi(Build.VERSION_CODES.Q)
final class FilmLayer {
    private static final int ABOVE_THE_VIEW = 1;

    private final SurfaceControl layer;
    private final Surface surface;

    FilmLayer(int width, int height) {
        layer = new SurfaceControl.Builder()
                .setName("Film")
                .setFormat(PixelFormat.RGBX_8888)
                .setBufferSize(width, height)
                .build();
        surface = new Surface(layer);
    }

    Surface surface() {
        return surface;
    }

    void lieOn(SurfaceView view) {
        try (SurfaceControl.Transaction change = new SurfaceControl.Transaction()) {
            change.reparent(layer, view.getSurfaceControl())
                    .setLayer(layer, ABOVE_THE_VIEW)
                    .setVisibility(layer, true)
                    .apply();
        }
    }

    void resize(int width, int height) {
        try (SurfaceControl.Transaction change = new SurfaceControl.Transaction()) {
            change.setBufferSize(layer, width, height).apply();
        }
    }

    void liftOff() {
        try (SurfaceControl.Transaction change = new SurfaceControl.Transaction()) {
            change.reparent(layer, null).apply();
        }
    }

    void release() {
        liftOff();
        surface.release();
        layer.release();
    }
}
