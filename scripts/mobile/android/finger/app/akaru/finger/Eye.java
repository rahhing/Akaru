package app.akaru.finger;

import android.app.UiAutomation;
import android.graphics.Rect;
import android.os.Build;
import android.view.accessibility.AccessibilityNodeInfo;
import android.view.accessibility.AccessibilityNodeInfo.AccessibilityAction;
import android.view.accessibility.AccessibilityWindowInfo;
import java.util.ArrayDeque;
import java.util.Deque;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

final class Eye {
    private static final String SLIDER = "android.widget.SeekBar";

    private final UiAutomation automation;

    Eye(UiAutomation automation) {
        this.automation = automation;
    }

    JSONArray things() throws JSONException {
        return inWindows(false);
    }

    JSONArray keys() throws JSONException {
        return inWindows(true);
    }

    private JSONArray inWindows(boolean ofKeyboard) throws JSONException {
        JSONArray things = new JSONArray();
        Deque<AccessibilityNodeInfo> open = new ArrayDeque<>();

        forget();
        for (AccessibilityWindowInfo window : automation.getWindows()) {
            boolean isKeyboard = window.getType() == AccessibilityWindowInfo.TYPE_INPUT_METHOD;

            if (isKeyboard == ofKeyboard) {
                add(open, window.getRoot());
            }
        }

        while (!open.isEmpty()) {
            AccessibilityNodeInfo node = open.pop();

            things.put(describe(node));
            for (int place = node.getChildCount() - 1; place >= 0; place--) {
                add(open, node.getChild(place));
            }
        }

        return things;
    }

    private void forget() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            automation.clearCache();
        } else {
            automation.setServiceInfo(automation.getServiceInfo());
        }
    }

    JSONArray keyboard() {
        for (AccessibilityWindowInfo window : automation.getWindows()) {
            if (window.getType() == AccessibilityWindowInfo.TYPE_INPUT_METHOD) {
                Rect frame = new Rect();

                window.getBoundsInScreen(frame);

                return place(frame);
            }
        }

        return null;
    }

    private static void add(Deque<AccessibilityNodeInfo> open, AccessibilityNodeInfo node) {
        if (node != null) {
            open.push(node);
        }
    }

    private static JSONObject describe(AccessibilityNodeInfo node) throws JSONException {
        Rect frame = new Rect();

        node.getBoundsInScreen(frame);

        return new JSONObject()
                .put("name", words(node.getContentDescription()))
                .put("value", value(node))
                .put("kind", words(node.getClassName()))
                .put("package", words(node.getPackageName()))
                .put("frame", place(frame))
                .put("field", node.isEditable())
                .put("secret", node.isPassword())
                .put("offered", node.isClickable() || node.getActionList().contains(AccessibilityAction.ACTION_CLICK))
                .put("enabled", node.isEnabled())
                .put("focused", node.isFocused())
                .put("chosen", node.isSelected() || node.isChecked());
    }

    private static String value(AccessibilityNodeInfo node) {
        if (SLIDER.equals(words(node.getClassName())) && node.getRangeInfo() == null) {
            node.refresh();
        }

        AccessibilityNodeInfo.RangeInfo range = node.getRangeInfo();

        return range == null ? words(node.getText()) : String.valueOf(range.getCurrent());
    }

    private static String words(CharSequence words) {
        return words == null ? "" : words.toString();
    }

    private static JSONArray place(Rect frame) {
        return new JSONArray()
                .put(frame.left)
                .put(frame.top)
                .put(frame.width())
                .put(frame.height());
    }
}
