package app.akaru.mobile;

import android.app.PendingIntent;
import android.app.RemoteAction;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.graphics.drawable.Icon;

public final class PictureButton extends BroadcastReceiver {
    private static final int NONE = -1;
    private static final String BUTTON = "button";

    private enum Look {
        PREVIOUS(R.drawable.previous, "Previous channel"),
        BACK(R.drawable.back_10, "Back 10 seconds"),
        PLAY(R.drawable.play, "Play"),
        PAUSE(R.drawable.pause, "Pause"),
        FORWARD(R.drawable.forward_10, "Forward 10 seconds"),
        NEXT(R.drawable.next, "Next");

        final int icon;
        final String name;

        Look(int icon, String name) {
            this.icon = icon;
            this.name = name;
        }
    }

    private static native void pressed(int button);

    static RemoteAction show(Context context, int button) {
        Look look = Look.values()[button];
        Intent intent = new Intent(context, PictureButton.class)
                .addFlags(Intent.FLAG_RECEIVER_FOREGROUND)
                .putExtra(BUTTON, button);
        PendingIntent press = PendingIntent.getBroadcast(
                context,
                button,
                intent,
                PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);

        return new RemoteAction(
                Icon.createWithResource(context, look.icon), look.name, look.name, press);
    }

    @Override
    public void onReceive(Context context, Intent intent) {
        pressed(intent.getIntExtra(BUTTON, NONE));
    }
}
