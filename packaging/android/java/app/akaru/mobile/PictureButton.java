package app.akaru.mobile;

import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;

public final class PictureButton extends BroadcastReceiver {
    static final int BACK = 0;
    static final int PLAY = 1;
    static final int PAUSE = 2;
    static final int FORWARD = 3;

    private static final String BUTTON = "button";

    private static native void pressed(int button);

    static PendingIntent press(Context context, int button) {
        Intent intent = new Intent(context, PictureButton.class)
                .addFlags(Intent.FLAG_RECEIVER_FOREGROUND)
                .putExtra(BUTTON, button);

        return PendingIntent.getBroadcast(
                context,
                button,
                intent,
                PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
    }

    @Override
    public void onReceive(Context context, Intent intent) {
        pressed(intent.getIntExtra(BUTTON, PAUSE));
    }
}
