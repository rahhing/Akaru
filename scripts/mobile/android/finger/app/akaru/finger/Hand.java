package app.akaru.finger;

import android.app.Instrumentation;
import android.app.UiAutomation;
import android.os.SystemClock;
import android.view.InputDevice;
import android.view.KeyCharacterMap;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.MotionEvent.PointerCoords;
import android.view.MotionEvent.PointerProperties;
import org.json.JSONArray;
import org.json.JSONException;

final class Hand {
    private static final long STEP = 8;

    private final Instrumentation instrumentation;
    private final UiAutomation automation;

    Hand(Instrumentation instrumentation, UiAutomation automation) {
        this.instrumentation = instrumentation;
        this.automation = automation;
    }

    void touch(JSONArray fingers) throws JSONException {
        long start = SystemClock.uptimeMillis();
        int count = fingers.length();
        long length = 0;

        for (int finger = 0; finger < count; finger++) {
            JSONArray path = fingers.getJSONArray(finger);

            length = Math.max(length, path.getJSONArray(path.length() - 1).getLong(0));
        }

        for (int down = 0; down < count; down++) {
            send(start, down == 0 ? MotionEvent.ACTION_DOWN : pointer(MotionEvent.ACTION_POINTER_DOWN, down),
                    places(fingers, down + 1, 0));
        }
        for (long now = STEP; now < length; now += STEP) {
            SystemClock.sleep(Math.max(0, start + now - SystemClock.uptimeMillis()));
            send(start, MotionEvent.ACTION_MOVE, places(fingers, count, now));
        }
        SystemClock.sleep(Math.max(0, start + length - SystemClock.uptimeMillis()));
        for (int up = count; up > 0; up--) {
            send(start, up == 1 ? MotionEvent.ACTION_UP : pointer(MotionEvent.ACTION_POINTER_UP, up - 1),
                    places(fingers, up, length));
        }
    }

    void type(String text) {
        KeyCharacterMap keys = KeyCharacterMap.load(KeyCharacterMap.VIRTUAL_KEYBOARD);

        for (char letter : text.toCharArray()) {
            KeyEvent[] events = keys.getEvents(new char[] {letter});

            if (events == null) {
                throw new IllegalStateException("no key for " + letter);
            }
            for (KeyEvent event : events) {
                automation.injectInputEvent(event, true);
            }
        }
    }

    void press(int key) {
        instrumentation.sendKeyDownUpSync(key);
    }

    void turn(int side) {
        if (!automation.setRotation(side)) {
            throw new IllegalStateException("the device did not turn");
        }
    }

    private static int pointer(int action, int finger) {
        return action | finger << MotionEvent.ACTION_POINTER_INDEX_SHIFT;
    }

    private static PointerCoords[] places(JSONArray fingers, int count, long now)
            throws JSONException {
        PointerCoords[] places = new PointerCoords[count];

        for (int finger = 0; finger < count; finger++) {
            places[finger] = place(fingers.getJSONArray(finger), now);
        }

        return places;
    }

    private static PointerCoords place(JSONArray path, long now) throws JSONException {
        PointerCoords place = new PointerCoords();
        JSONArray from = path.getJSONArray(0);
        JSONArray to = from;

        for (int step = 0; step < path.length(); step++) {
            to = path.getJSONArray(step);
            if (to.getLong(0) >= now) {
                break;
            }
            from = to;
        }

        double span = to.getLong(0) - from.getLong(0);
        double share = span <= 0 ? 1 : Math.min(1, (now - from.getLong(0)) / span);

        place.x = (float) (from.getDouble(1) + share * (to.getDouble(1) - from.getDouble(1)));
        place.y = (float) (from.getDouble(2) + share * (to.getDouble(2) - from.getDouble(2)));
        place.pressure = 1;
        place.size = 1;

        return place;
    }

    private void send(long start, int action, PointerCoords[] places) {
        PointerProperties[] fingers = new PointerProperties[places.length];

        for (int finger = 0; finger < fingers.length; finger++) {
            fingers[finger] = new PointerProperties();
            fingers[finger].id = finger;
            fingers[finger].toolType = MotionEvent.TOOL_TYPE_FINGER;
        }

        MotionEvent event = MotionEvent.obtain(start, SystemClock.uptimeMillis(), action,
                places.length, fingers, places, 0, 0, 1, 1, 0, 0,
                InputDevice.SOURCE_TOUCHSCREEN, 0);

        automation.injectInputEvent(event, action != MotionEvent.ACTION_MOVE);
        event.recycle();
    }
}
