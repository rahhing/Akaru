package app.akaru.mobile;

import android.app.Notification;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.content.pm.ServiceInfo;
import android.os.Build;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.os.PowerManager;
import android.util.Log;

public final class PlaybackService extends Service {
    private static final int NOTICE = 1;
    private static final long UNTIL_THE_NEXT_TRACK = 20_000;
    private static final Handler MAIN = new Handler(Looper.getMainLooper());

    private static PlaybackService running;
    private static Notification notice;
    private static boolean wanted;
    private static boolean playing;

    private PowerManager.WakeLock awake;

    static void stay(Context context, Notification next, boolean plays) {
        MAIN.post(() -> {
            notice = next;
            playing = plays;
            wanted = true;

            if (running != null) {
                running.show();
                return;
            }

            try {
                context.startForegroundService(new Intent(context, PlaybackService.class));
            } catch (IllegalStateException refused) {
                Log.w("Akaru", "the sound has no service", refused);
            }
        });
    }

    static void leave() {
        MediaControls.IN_ORDER.execute(() -> MAIN.post(() -> {
            wanted = false;

            if (running != null) {
                running.end();
            }
        }));
    }

    static void waitForMore(Context context, String title) {
        Notification waiting = new Notification.Builder(context, Notices.PLAYBACK)
                .setSmallIcon(R.drawable.notice)
                .setContentTitle(title)
                .setContentIntent(Notices.openAkaru(context))
                .setShowWhen(false)
                .build();

        MediaControls.IN_ORDER.execute(() -> MAIN.post(() -> {
            if (running != null) {
                notice = waiting;
                playing = false;
                running.show();
            }
        }));
    }

    static PendingIntent button(Context context, long owner, int button) {
        Intent intent = new Intent(context, PlaybackService.class)
                .setAction("button " + button)
                .putExtra("owner", owner)
                .putExtra("button", button);

        return PendingIntent.getService(
                context, 0, intent, PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
    }

    @Override
    public void onCreate() {
        Notices.addChannel(this, Notices.PLAYBACK, "Music and Read Aloud");

        awake = getSystemService(PowerManager.class)
                .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "akaru:playback");
        awake.setReferenceCounted(false);
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int id) {
        if (notice == null) {
            stopSelf();
            return START_NOT_STICKY;
        }

        running = this;

        if (intent.hasExtra("button")) {
            MediaControls.pressed(
                    intent.getLongExtra("owner", 0), intent.getIntExtra("button", 0));
        } else {
            show();
        }
        if (!wanted) {
            end();
        }

        return START_NOT_STICKY;
    }

    @Override
    public void onDestroy() {
        if (running == this) {
            running = null;
        }

        awake.release();
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }

    private void show() {
        if (playing) {
            awake.acquire();
        } else if (awake.isHeld()) {
            awake.acquire(UNTIL_THE_NEXT_TRACK);
        }

        try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                startForeground(
                        NOTICE, notice, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK);
            } else {
                startForeground(NOTICE, notice);
            }
        } catch (IllegalStateException refused) {
            Log.w("Akaru", "the sound has no service", refused);
        }
    }

    private void end() {
        running = null;
        awake.release();
        stopForeground(STOP_FOREGROUND_REMOVE);
        stopSelf();
    }
}
