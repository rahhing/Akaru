package app.akaru.mobile;

import android.Manifest;
import android.app.Activity;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.net.Uri;
import android.os.Build;

final class Notices {
    static final String PLAYBACK = "playback";
    static final String DOWNLOADS = "downloads";

    private static final int PERMISSION = 1;

    private Notices() {}

    static void addChannel(Context context, String id, String name) {
        NotificationChannel channel =
                new NotificationChannel(id, name, NotificationManager.IMPORTANCE_LOW);

        channel.setShowBadge(false);
        manager(context).createNotificationChannel(channel);
    }

    static NotificationManager manager(Context context) {
        return context.getSystemService(NotificationManager.class);
    }

    static PendingIntent openAkaru(Context context) {
        Intent intent = new Intent(context, AkaruActivity.class)
                .setAction(Intent.ACTION_MAIN)
                .addCategory(Intent.CATEGORY_LAUNCHER);

        return PendingIntent.getActivity(context, 0, intent, PendingIntent.FLAG_IMMUTABLE);
    }

    static PendingIntent openDownloads(Context context) {
        Intent intent = new Intent(context, AkaruActivity.class)
                .setAction(Intent.ACTION_VIEW)
                .setData(Uri.parse("akaru://downloads"));

        return PendingIntent.getActivity(context, 0, intent, PendingIntent.FLAG_IMMUTABLE);
    }

    static void askOnce(Activity activity) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) {
            return;
        }

        activity.runOnUiThread(() -> {
            String permission = Manifest.permission.POST_NOTIFICATIONS;
            boolean granted = activity.checkSelfPermission(permission)
                    == PackageManager.PERMISSION_GRANTED;

            if (!granted && !activity.shouldShowRequestPermissionRationale(permission)) {
                activity.requestPermissions(new String[] {permission}, PERMISSION);
            }
        });
    }
}
