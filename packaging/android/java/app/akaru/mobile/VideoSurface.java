package app.akaru.mobile;

import android.app.Activity;
import android.graphics.PixelFormat;
import android.os.Build;
import android.view.Gravity;
import android.view.Surface;
import android.view.SurfaceHolder;
import android.view.SurfaceView;
import android.view.ViewGroup;
import android.widget.FrameLayout;

final class VideoSurface extends SurfaceView implements SurfaceHolder.Callback {
    private static final int BELOW_EVERYTHING = 0;

    private final Activity activity;

    private float picturesPerSecond;

    private VideoSurface(Activity activity) {
        super(activity);
        this.activity = activity;

        setVisibility(GONE);
        setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);
        getHolder().setFormat(PixelFormat.RGBX_8888);
        getHolder().addCallback(this);
    }

    static native void attached(VideoSurface view);

    static native void detached();

    private static native void created(Surface surface);

    private static native void changed(int width, int height);

    private static native void destroyed();

    static void attach(Activity activity) {
        VideoSurface view = new VideoSurface(activity);
        ViewGroup window = (ViewGroup) activity.getWindow().getDecorView();

        window.addView(view, BELOW_EVERYTHING, place(0, 0, FrameLayout.LayoutParams.MATCH_PARENT,
            FrameLayout.LayoutParams.MATCH_PARENT));
        attached(view);
    }

    void show(boolean wanted) {
        activity.runOnUiThread(() -> {
            setVisibility(GONE);

            if (wanted) {
                setVisibility(VISIBLE);
            }
        });
    }

    void move(int left, int top, int width, int height) {
        activity.runOnUiThread(() -> setLayoutParams(place(left, top, width, height)));
    }

    void expect(float picturesPerSecond) {
        activity.runOnUiThread(() -> {
            this.picturesPerSecond = picturesPerSecond;

            announce(getHolder().getSurface());
        });
    }

    @Override
    public void surfaceCreated(SurfaceHolder holder) {
        announce(holder.getSurface());
        created(holder.getSurface());
    }

    @Override
    public void surfaceChanged(SurfaceHolder holder, int format, int width, int height) {
        changed(width, height);
    }

    @Override
    public void surfaceDestroyed(SurfaceHolder holder) {
        destroyed();
    }

    private void announce(Surface surface) {
        if (!surface.isValid()) {
            return;
        }

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            surface.setFrameRate(
                    picturesPerSecond,
                    Surface.FRAME_RATE_COMPATIBILITY_FIXED_SOURCE,
                    Surface.CHANGE_FRAME_RATE_ONLY_IF_SEAMLESS);
        } else if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            surface.setFrameRate(
                    picturesPerSecond, Surface.FRAME_RATE_COMPATIBILITY_FIXED_SOURCE);
        }
    }

    private static FrameLayout.LayoutParams place(int left, int top, int width, int height) {
        FrameLayout.LayoutParams place =
            new FrameLayout.LayoutParams(width, height, Gravity.TOP | Gravity.LEFT);

        place.setMargins(left, top, 0, 0);

        return place;
    }
}
