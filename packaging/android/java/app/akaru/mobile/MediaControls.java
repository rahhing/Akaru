package app.akaru.mobile;

import android.app.Notification;
import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.drawable.Icon;
import android.media.MediaMetadata;
import android.media.session.MediaSession;
import android.media.session.PlaybackState;
import android.os.Handler;
import android.os.Looper;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.stream.IntStream;

final class MediaControls extends MediaSession.Callback {
    static final int PLAY = 0;
    static final int PAUSE = 1;
    static final int STOP = 2;
    static final int NEXT = 3;
    static final int PREVIOUS = 4;
    static final int DISMISS = 5;
    static final int FORWARD = 6;
    static final int REWIND = 7;

    static final ExecutorService IN_ORDER = Executors.newSingleThreadExecutor();

    private static final int PICTURE_SIDE = 640;

    private final Context context;
    private final long owner;
    private final MediaSession session;

    private String title = "";
    private String artist = "";
    private String album = "";
    private Bitmap picture;
    private boolean playing;
    private long actions;

    MediaControls(Context context, long owner) {
        this.context = context.getApplicationContext();
        this.owner = owner;

        session = new MediaSession(this.context, "Akaru");
        session.setCallback(this, new Handler(Looper.getMainLooper()));
        session.setSessionActivity(Notices.openAkaru(this.context));
    }

    static native void pressed(long owner, int button);

    static native void sought(long owner, long milliseconds);

    void describe(String title, String artist, String album, String file, long milliseconds) {
        IN_ORDER.execute(() -> {
            this.title = title;
            this.artist = artist;
            this.album = album;
            picture = file.isEmpty() ? null : read(file);

            session.setMetadata(new MediaMetadata.Builder()
                    .putString(MediaMetadata.METADATA_KEY_TITLE, title)
                    .putString(MediaMetadata.METADATA_KEY_ARTIST, artist)
                    .putString(MediaMetadata.METADATA_KEY_ALBUM, album)
                    .putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, picture)
                    .putLong(MediaMetadata.METADATA_KEY_DURATION, milliseconds)
                    .build());
        });
    }

    void tell(boolean playing, long actions, long milliseconds, float speed) {
        IN_ORDER.execute(() -> {
            this.playing = playing;
            this.actions = actions;

            session.setPlaybackState(new PlaybackState.Builder()
                    .setActions(actions)
                    .setState(
                            playing ? PlaybackState.STATE_PLAYING : PlaybackState.STATE_PAUSED,
                            milliseconds,
                            playing ? speed : 0)
                    .build());
        });
    }

    void answer(boolean active) {
        IN_ORDER.execute(() -> session.setActive(active));
    }

    void stay() {
        IN_ORDER.execute(() -> PlaybackService.stay(context, notice(), playing));
    }

    void close() {
        IN_ORDER.execute(session::release);
    }

    @Override
    public void onPlay() {
        pressed(owner, PLAY);
    }

    @Override
    public void onPause() {
        pressed(owner, PAUSE);
    }

    @Override
    public void onStop() {
        pressed(owner, STOP);
    }

    @Override
    public void onSkipToNext() {
        pressed(owner, NEXT);
    }

    @Override
    public void onSkipToPrevious() {
        pressed(owner, PREVIOUS);
    }

    @Override
    public void onFastForward() {
        pressed(owner, FORWARD);
    }

    @Override
    public void onRewind() {
        pressed(owner, REWIND);
    }

    @Override
    public void onSeekTo(long milliseconds) {
        sought(owner, milliseconds);
    }

    private Notification notice() {
        Notification.Builder notice = new Notification.Builder(context, Notices.PLAYBACK)
                .setSmallIcon(R.drawable.notice)
                .setContentTitle(title)
                .setContentText(artist)
                .setSubText(album)
                .setLargeIcon(picture)
                .setCategory(Notification.CATEGORY_TRANSPORT)
                .setContentIntent(Notices.openAkaru(context))
                .setDeleteIntent(PlaybackService.button(context, owner, DISMISS))
                .setVisibility(Notification.VISIBILITY_PUBLIC)
                .setOngoing(playing)
                .setShowWhen(false);
        int buttons = 0;

        if ((actions & PlaybackState.ACTION_SKIP_TO_PREVIOUS) != 0) {
            notice.addAction(button(R.drawable.previous, "Previous", PREVIOUS));
            buttons++;
        }

        notice.addAction(playing
                ? button(R.drawable.pause, "Pause", PAUSE)
                : button(R.drawable.play, "Play", PLAY));
        buttons++;

        if ((actions & PlaybackState.ACTION_SKIP_TO_NEXT) != 0) {
            notice.addAction(button(R.drawable.next, "Next", NEXT));
            buttons++;
        }

        return notice.setStyle(new Notification.MediaStyle()
                        .setMediaSession(session.getSessionToken())
                        .setShowActionsInCompactView(IntStream.range(0, buttons).toArray()))
                .build();
    }

    private Notification.Action button(int icon, String name, int button) {
        return new Notification.Action.Builder(
                Icon.createWithResource(context, icon),
                name,
                PlaybackService.button(context, owner, button)).build();
    }

    private static Bitmap read(String file) {
        BitmapFactory.Options options = new BitmapFactory.Options();

        options.inJustDecodeBounds = true;
        BitmapFactory.decodeFile(file, options);

        options.inSampleSize =
                Math.max(1, Math.max(options.outWidth, options.outHeight) / PICTURE_SIDE);
        options.inJustDecodeBounds = false;

        return BitmapFactory.decodeFile(file, options);
    }
}
