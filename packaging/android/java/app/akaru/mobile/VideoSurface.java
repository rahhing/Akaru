package app.akaru.mobile;

import android.app.Activity;
import android.graphics.PixelFormat;
import android.graphics.Rect;
import android.os.Build;
import android.view.Gravity;
import android.view.Surface;
import android.view.SurfaceHolder;
import android.view.SurfaceView;
import android.view.ViewGroup;
import android.widget.FrameLayout;

final class VideoSurface extends SurfaceView implements SurfaceHolder.Callback {
    private static final int BELOW_EVERYTHING = 0;
    private static final long KEPT_AFTER_LEAVING = 90_000;
    private static final long[] DRAWN_AGAIN_AFTER = {100, 500};

    private final Activity activity;
    private final Runnable lettingGo = this::letGo;
    private final Runnable drawingAgain = VideoSurface::drawAgain;

    private FilmLayer film;
    private FrameLayout.LayoutParams wanted = wholeWindow();
    private boolean fills;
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

    private static native void drawAgain();

    private static native void destroyed();

    static VideoSurface attach(Activity activity) {
        VideoSurface view = new VideoSurface(activity);
        ViewGroup window = (ViewGroup) activity.getWindow().getDecorView();

        window.addView(view, BELOW_EVERYTHING, wholeWindow());
        attached(view);

        return view;
    }

    void show(boolean wanted) {
        activity.runOnUiThread(() -> {
            setVisibility(GONE);
            letGo();

            if (wanted) {
                setVisibility(VISIBLE);
            }
        });
    }

    void move(int left, int top, int width, int height) {
        activity.runOnUiThread(() -> {
            wanted = place(left, top, width, height);
            settle();
        });
    }

    void fill(boolean fills) {
        this.fills = fills;
        settle();
    }

    private void settle() {
        setLayoutParams(fills ? wholeWindow() : wanted);
    }

    void expect(float picturesPerSecond) {
        activity.runOnUiThread(() -> {
            this.picturesPerSecond = picturesPerSecond;

            announce(film == null ? getHolder().getSurface() : film.surface());
        });
    }

    @Override
    public void surfaceCreated(SurfaceHolder holder) {
        removeCallbacks(lettingGo);

        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) {
            lend(holder.getSurface());
        } else if (film == null) {
            Rect size = holder.getSurfaceFrame();

            film = new FilmLayer(size.width(), size.height());
            film.lieOn(this);
            lend(film.surface());
        } else {
            film.lieOn(this);
        }
    }

    @Override
    public void surfaceChanged(SurfaceHolder holder, int format, int width, int height) {
        if (film != null) {
            film.resize(width, height);
        }

        changed(width, height);
        removeCallbacks(drawingAgain);

        for (long delay : DRAWN_AGAIN_AFTER) {
            postDelayed(drawingAgain, delay);
        }
    }

    @Override
    public void surfaceDestroyed(SurfaceHolder holder) {
        if (film == null) {
            destroyed();
            return;
        }

        film.liftOff();
        postDelayed(lettingGo, KEPT_AFTER_LEAVING);
    }

    @Override
    protected void onDetachedFromWindow() {
        super.onDetachedFromWindow();
        letGo();
    }

    private void lend(Surface surface) {
        announce(surface);
        created(surface);
    }

    private void letGo() {
        removeCallbacks(lettingGo);

        if (film == null) {
            return;
        }

        destroyed();
        film.release();
        film = null;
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

    private static FrameLayout.LayoutParams wholeWindow() {
        return place(
            0, 0, FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT);
    }

    private static FrameLayout.LayoutParams place(int left, int top, int width, int height) {
        FrameLayout.LayoutParams place =
            new FrameLayout.LayoutParams(width, height, Gravity.TOP | Gravity.LEFT);

        place.setMargins(left, top, 0, 0);

        return place;
    }
}
