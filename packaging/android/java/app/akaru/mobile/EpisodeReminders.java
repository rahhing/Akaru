package app.akaru.mobile;

import android.Manifest;
import android.app.Activity;
import android.app.AlarmManager;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.net.Uri;
import android.os.Build;
import android.provider.Settings;
import android.util.Log;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

public final class EpisodeReminders extends BroadcastReceiver {
    private static final String CHANNEL = "episodes";
    private static final String SCHEME = "akaru-title";
    private static final String PLANNED = "planned";
    private static final int NOTICE = 3;
    private static final int PERMISSION = 3;
    private static final long TEN_MINUTES = 10 * 60 * 1000;

    @Override
    public void onReceive(Context context, Intent intent) {
        showWhatIsOut(context);
    }

    static synchronized void replaceAll(Context context, String reminders) {
        showWhatIsOut(context);
        store(context).edit().putString(PLANNED, reminders).apply();
        showWhatIsOut(context);
    }

    static boolean mayNotify(Context context) {
        return notices(context).areNotificationsEnabled();
    }

    static boolean ask(Activity activity) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU || mayNotify(activity)) {
            return false;
        }

        activity.runOnUiThread(() -> activity.requestPermissions(
                new String[] {Manifest.permission.POST_NOTIFICATIONS}, PERMISSION));
        return true;
    }

    static void openSettings(Context context) {
        context.startActivity(new Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS)
                .setFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                .putExtra(Settings.EXTRA_APP_PACKAGE, context.getPackageName()));
    }

    static String takeOpened(Activity activity) {
        Uri opened = activity.getIntent().getData();

        if (opened == null || !SCHEME.equals(opened.getScheme())) {
            return null;
        }

        activity.setIntent(new Intent());
        return opened.getSchemeSpecificPart();
    }

    private static synchronized void showWhatIsOut(Context context) {
        JSONArray later = new JSONArray();
        long next = Long.MAX_VALUE;

        try {
            JSONArray planned = new JSONArray(store(context).getString(PLANNED, "[]"));

            for (int index = 0; index < planned.length(); index++) {
                JSONObject reminder = planned.getJSONObject(index);
                long at = reminder.getLong("at");

                if (at <= System.currentTimeMillis()) {
                    show(context, reminder, at);
                } else {
                    later.put(reminder);
                    next = Math.min(next, at);
                }
            }
        } catch (JSONException unreadable) {
            Log.w("Akaru", "the reminders can't be read", unreadable);
        }

        store(context).edit().putString(PLANNED, later.toString()).apply();
        wakeAt(context, next);
    }

    private static void wakeAt(Context context, long next) {
        AlarmManager alarms = context.getSystemService(AlarmManager.class);
        PendingIntent awake = wake(context, 0);
        PendingIntent asleep = wake(context, 1);

        if (next == Long.MAX_VALUE) {
            alarms.cancel(awake);
            alarms.cancel(asleep);
        } else {
            alarms.setWindow(AlarmManager.RTC_WAKEUP, next, TEN_MINUTES, awake);
            alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, next, asleep);
        }
    }

    private static PendingIntent wake(Context context, int phone) {
        return PendingIntent.getBroadcast(
                context, phone, new Intent(context, EpisodeReminders.class), PendingIntent.FLAG_IMMUTABLE);
    }

    private static void show(Context context, JSONObject reminder, long at) throws JSONException {
        String text = reminder.getString("text");
        Intent title = new Intent(context, AkaruActivity.class)
                .setAction(Intent.ACTION_MAIN)
                .addCategory(Intent.CATEGORY_LAUNCHER)
                .setData(Uri.fromParts(SCHEME, reminder.getString("link"), null));

        notices(context).createNotificationChannel(new NotificationChannel(
                CHANNEL, "New episodes", NotificationManager.IMPORTANCE_DEFAULT));
        notices(context).notify(
                reminder.getString("name"),
                NOTICE,
                new Notification.Builder(context, CHANNEL)
                        .setSmallIcon(R.drawable.notice)
                        .setContentTitle(reminder.getString("heading"))
                        .setContentText(text)
                        .setStyle(new Notification.BigTextStyle().bigText(text))
                        .setCategory(Notification.CATEGORY_REMINDER)
                        .setContentIntent(PendingIntent.getActivity(
                                context, 0, title, PendingIntent.FLAG_IMMUTABLE))
                        .setAutoCancel(true)
                        .setWhen(at)
                        .setShowWhen(true)
                        .build());
    }

    private static NotificationManager notices(Context context) {
        return context.getSystemService(NotificationManager.class);
    }

    private static SharedPreferences store(Context context) {
        return context.getSharedPreferences(CHANNEL, Context.MODE_PRIVATE);
    }
}
