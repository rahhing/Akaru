package app.akaru.mobile;

import android.content.Context;
import android.icu.util.ULocale;
import android.os.Bundle;
import android.os.LocaleList;
import android.speech.tts.TextToSpeech;
import android.speech.tts.UtteranceProgressListener;
import android.speech.tts.Voice;
import java.io.File;
import java.util.HashMap;
import java.util.Map;
import java.util.Set;

final class SpeechEngine extends UtteranceProgressListener implements TextToSpeech.OnInitListener {
    private static final File NOWHERE = new File("/dev/null");
    private static final int DONE = 0;
    private static final int STOPPED = 1;

    private final long number;
    private final TextToSpeech engine;
    private final Map<String, Voice> voices = new HashMap<>();

    private String speaking;

    SpeechEngine(Context context, long number) {
        this.number = number;

        engine = new TextToSpeech(context, this);
        engine.setOnUtteranceProgressListener(this);
    }

    static native void ready(long engine, boolean works);

    static native void began(long line, int rate, int format, int channels);

    static native void heard(long line, byte[] sound);

    static native void reached(long line, int first, int second, int third);

    static native void ended(long line, int code);

    static String[] languages() {
        LocaleList languages = LocaleList.getDefault();
        String[] tags = new String[languages.size()];

        for (int place = 0; place < tags.length; place++) {
            tags[place] = ULocale.forLocale(languages.get(place)).toLanguageTag();
        }

        return tags;
    }

    boolean exists() {
        return !engine.getEngines().isEmpty();
    }

    String[] list() {
        Set<Voice> known = engine.getVoices();

        voices.clear();

        if (known == null) {
            return new String[0];
        }

        String[] rows = new String[known.size()];
        int row = 0;

        for (Voice voice : known) {
            ULocale locale = ULocale.forLocale(voice.getLocale());
            Set<String> features = voice.getFeatures();

            voices.put(voice.getName(), voice);
            rows[row++] = String.join(
                    "\t",
                    voice.getName(),
                    locale.toLanguageTag(),
                    locale.getDisplayLanguage(ULocale.ENGLISH),
                    locale.getDisplayCountry(ULocale.ENGLISH),
                    Integer.toString(voice.getQuality()),
                    Boolean.toString(voice.isNetworkConnectionRequired()),
                    features == null ? "" : String.join(" ", features));
        }

        return rows;
    }

    boolean speak(long line, String name, String text) {
        if (!name.equals(speaking)) {
            if (voices.isEmpty()) {
                list();
            }

            Voice voice = voices.get(name);

            if (voice == null || engine.setVoice(voice) != TextToSpeech.SUCCESS) {
                return false;
            }
            speaking = name;
        }
        engine.setSpeechRate(1);
        engine.setPitch(1);

        return engine.synthesizeToFile(text, new Bundle(), NOWHERE, Long.toString(line))
                == TextToSpeech.SUCCESS;
    }

    void stop() {
        engine.stop();
    }

    void close() {
        engine.shutdown();
    }

    @Override
    public void onInit(int status) {
        ready(number, status == TextToSpeech.SUCCESS);
    }

    @Override
    public void onStart(String line) {
    }

    @Override
    public void onBeginSynthesis(String line, int rate, int format, int channels) {
        began(Long.parseLong(line), rate, format, channels);
    }

    @Override
    public void onAudioAvailable(String line, byte[] sound) {
        heard(Long.parseLong(line), sound);
    }

    @Override
    public void onRangeStart(String line, int start, int end, int frame) {
        reached(Long.parseLong(line), start, end, frame);
    }

    @Override
    public void onDone(String line) {
        ended(Long.parseLong(line), DONE);
    }

    @Override
    public void onStop(String line, boolean interrupted) {
        ended(Long.parseLong(line), STOPPED);
    }

    @Override
    public void onError(String line) {
        ended(Long.parseLong(line), TextToSpeech.ERROR);
    }

    @Override
    public void onError(String line, int code) {
        ended(Long.parseLong(line), code);
    }
}
