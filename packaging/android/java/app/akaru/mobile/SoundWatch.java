package app.akaru.mobile;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.media.AudioAttributes;
import android.media.AudioFocusRequest;
import android.media.AudioManager;

final class SoundWatch extends BroadcastReceiver implements AudioManager.OnAudioFocusChangeListener {
    private final Context context;
    private final AudioManager audio;

    private AudioFocusRequest request;
    private boolean listening;

    SoundWatch(Context context) {
        this.context = context.getApplicationContext();

        audio = this.context.getSystemService(AudioManager.class);
    }

    static native void focusChanged(int change);

    static native void unplugged();

    int take(boolean speech) {
        AudioAttributes attributes = new AudioAttributes.Builder()
                .setUsage(AudioAttributes.USAGE_MEDIA)
                .setContentType(speech
                        ? AudioAttributes.CONTENT_TYPE_SPEECH
                        : AudioAttributes.CONTENT_TYPE_MUSIC)
                .build();

        leave();
        request = new AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
                .setAudioAttributes(attributes)
                .setWillPauseWhenDucked(speech)
                .setAcceptsDelayedFocusGain(true)
                .setOnAudioFocusChangeListener(this)
                .build();

        if (!listening) {
            context.registerReceiver(
                    this, new IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY));
            listening = true;
        }

        return audio.requestAudioFocus(request);
    }

    void leave() {
        if (request != null) {
            audio.abandonAudioFocusRequest(request);
            request = null;
        }
        if (listening) {
            context.unregisterReceiver(this);
            listening = false;
        }
    }

    @Override
    public void onAudioFocusChange(int change) {
        focusChanged(change);
    }

    @Override
    public void onReceive(Context context, Intent intent) {
        unplugged();
    }
}
