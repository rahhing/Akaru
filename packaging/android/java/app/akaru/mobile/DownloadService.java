package app.akaru.mobile;

import android.app.Notification;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.content.pm.ServiceInfo;
import android.graphics.drawable.Icon;
import android.net.wifi.WifiManager;
import android.os.Build;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.os.PowerManager;

public final class DownloadService extends Service {
    static final int BEGIN = -1;
    static final int PAUSE = 0;
    static final int STOP = 1;
    static final int GO_ON = 2;
    static final int OUT_OF_TIME = 3;
    static final int REFUSED = 4;
    static final int JOB_BEGAN = 5;
    static final int JOB_STOPPED = 6;

    private static final int NOTICE = 2;
    private static final int RESTING = 3;
    private static final int WHOLE = 1000;
    private static final Handler MAIN = new Handler(Looper.getMainLooper());

    private static DownloadService running;
    private static Notification notice;
    private static boolean wanted;

    private PowerManager.WakeLock awake;
    private WifiManager.WifiLock wifi;

    static native void asked(int wish);

    static boolean isScreenOn(Context context) {
        return context.getSystemService(PowerManager.class).isInteractive();
    }

    static void stay(Context context, String title, String detail, int progress) {
        Notification next = notice(context, title, detail)
                .setOngoing(true)
                .setProgress(WHOLE, Math.max(progress, 0), progress < 0)
                .addAction(button(context, R.drawable.pause, "Pause", PAUSE, ""))
                .addAction(button(context, R.drawable.stop, "Stop", STOP, ""))
                .build();

        MAIN.post(() -> {
            notice = next;
            wanted = true;

            if (running != null) {
                running.show();
                return;
            }

            try {
                context.startForegroundService(new Intent(context, DownloadService.class));
            } catch (IllegalStateException refused) {
                asked(REFUSED);
            }
        });
    }

    static void showAgain() {
        if (running != null) {
            running.show();
        }
    }

    static void leave() {
        MAIN.post(() -> {
            wanted = false;

            if (running != null) {
                running.end();
            }
        });
    }

    static void rest(Context context, String title, String detail, String withoutAkaru) {
        Notification.Builder resting = notice(context, title, detail).setAutoCancel(true);

        if (!withoutAkaru.isEmpty()) {
            resting.addAction(button(context, R.drawable.play, "Resume", GO_ON, withoutAkaru));
        }

        leave();
        MAIN.post(() -> Notices.manager(context).notify(RESTING, resting.build()));
    }

    static void tellWithoutService(
            Context context, String title, String detail, boolean moves, int progress) {
        Notification.Builder resting = notice(context, title, detail).setAutoCancel(true);

        if (moves) {
            resting.setProgress(WHOLE, Math.max(progress, 0), progress < 0)
                    .addAction(button(context, R.drawable.pause, "Pause", PAUSE, ""));
        }

        resting.addAction(button(context, R.drawable.stop, "Stop", STOP, ""));
        MAIN.post(() -> Notices.manager(context).notify(RESTING, resting.build()));
    }

    static void askToOpenAkaru(Context context, String words) {
        Notices.manager(context).notify(
                RESTING,
                notice(context, "Downloads", words)
                        .setContentIntent(Notices.openDownloads(context))
                        .setAutoCancel(true)
                        .build());
    }

    static void forget(Context context) {
        MAIN.post(() -> Notices.manager(context).cancel(RESTING));
    }

    private static Notification.Builder notice(Context context, String title, String detail) {
        return new Notification.Builder(context, Notices.DOWNLOADS)
                .setSmallIcon(R.drawable.notice)
                .setContentTitle(title)
                .setContentText(detail)
                .setCategory(Notification.CATEGORY_PROGRESS)
                .setContentIntent(Notices.openAkaru(context))
                .setOnlyAlertOnce(true)
                .setShowWhen(false);
    }

    private static Notification.Action button(
            Context context, int icon, String name, int wish, String withoutAkaru) {
        Intent intent = new Intent(context, DownloadService.class)
                .setAction("wish " + wish)
                .putExtra("wish", wish)
                .putExtra("without Akaru", withoutAkaru);
        PendingIntent pressed = PendingIntent.getService(
                context, 0, intent, PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);

        return new Notification.Action.Builder(
                Icon.createWithResource(context, icon), name, pressed).build();
    }

    @Override
    @SuppressWarnings("deprecation")
    public void onCreate() {
        Notices.addChannel(this, Notices.DOWNLOADS, "Downloads");

        awake = getSystemService(PowerManager.class)
                .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "akaru:downloads");
        wifi = getSystemService(WifiManager.class)
                .createWifiLock(WifiManager.WIFI_MODE_FULL_HIGH_PERF, "akaru:downloads");
        awake.setReferenceCounted(false);
        wifi.setReferenceCounted(false);
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int id) {
        int wish = intent.getIntExtra("wish", BEGIN);

        if (notice == null) {
            answerWithoutAkaru(wish, intent.getStringExtra("without Akaru"));
            stopSelf();
            return START_NOT_STICKY;
        }

        if (wish == BEGIN || wish == GO_ON) {
            wanted |= wish == GO_ON;
            running = this;
            show();
        }
        if (wish != BEGIN) {
            asked(wish);
        }
        if (!wanted) {
            end();
        }

        return START_NOT_STICKY;
    }

    @Override
    public void onTimeout(int id, int type) {
        end();
        asked(OUT_OF_TIME);
    }

    @Override
    public void onDestroy() {
        if (running == this) {
            running = null;
        }

        awake.release();
        wifi.release();
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }

    private void answerWithoutAkaru(int wish, String words) {
        if (wish == GO_ON) {
            Notices.manager(this).notify(
                    RESTING, notice(this, "Downloads", words).setAutoCancel(true).build());
        } else {
            WifiJob.cancel(this);
            forget(this);
        }
    }

    private void show() {
        awake.acquire();
        wifi.acquire();

        try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                startForeground(NOTICE, notice, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC);
            } else {
                startForeground(NOTICE, notice);
            }
            if (wanted) {
                Notices.manager(this).cancel(RESTING);
            }
        } catch (IllegalStateException refused) {
            end();
            asked(REFUSED);
        }
    }

    private void end() {
        running = null;
        awake.release();
        wifi.release();
        stopForeground(STOP_FOREGROUND_REMOVE);
        stopSelf();
    }
}
