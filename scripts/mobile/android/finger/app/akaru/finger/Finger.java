package app.akaru.finger;

import android.accessibilityservice.AccessibilityServiceInfo;
import android.app.Instrumentation;
import android.app.UiAutomation;
import android.net.LocalServerSocket;
import android.net.LocalSocket;
import android.os.Bundle;
import java.io.BufferedReader;
import java.io.BufferedWriter;
import java.io.IOException;
import java.io.InputStreamReader;
import java.io.OutputStreamWriter;
import java.nio.charset.StandardCharsets;
import org.json.JSONException;
import org.json.JSONObject;

public final class Finger extends Instrumentation {
    private static final String PLACE = "akaru-finger";

    @Override
    public void onCreate(Bundle arguments) {
        super.onCreate(arguments);
        start();
    }

    @Override
    public void onStart() {
        UiAutomation automation =
                getUiAutomation(UiAutomation.FLAG_DONT_SUPPRESS_ACCESSIBILITY_SERVICES);
        AccessibilityServiceInfo service = automation.getServiceInfo();

        service.flags |= AccessibilityServiceInfo.FLAG_RETRIEVE_INTERACTIVE_WINDOWS;
        automation.setServiceInfo(service);

        Hand hand = new Hand(this, automation);
        Eye eye = new Eye(automation);

        try (LocalServerSocket door = new LocalServerSocket(PLACE)) {
            while (true) {
                try (LocalSocket visitor = door.accept()) {
                    answer(visitor, hand, eye);
                } catch (IOException gone) {
                    continue;
                }
            }
        } catch (IOException closed) {
            finish(1, new Bundle());
        }
    }

    private static void answer(LocalSocket visitor, Hand hand, Eye eye) throws IOException {
        BufferedReader questions = new BufferedReader(
                new InputStreamReader(visitor.getInputStream(), StandardCharsets.UTF_8));
        BufferedWriter answers = new BufferedWriter(
                new OutputStreamWriter(visitor.getOutputStream(), StandardCharsets.UTF_8));

        for (String line = questions.readLine(); line != null; line = questions.readLine()) {
            answers.write(reply(line, hand, eye).toString());
            answers.newLine();
            answers.flush();
        }
    }

    private static JSONObject reply(String line, Hand hand, Eye eye) {
        JSONObject reply = new JSONObject();

        try {
            JSONObject wish = new JSONObject(line);

            switch (wish.getString("do")) {
                case "look" -> reply.put("things", eye.things()).put("keyboard", eye.keyboard());
                case "keys" -> reply.put("keys", eye.keys());
                case "touch" -> hand.touch(wish.getJSONArray("fingers"));
                case "type" -> hand.type(wish.getString("text"));
                case "press" -> hand.press(wish.getInt("key"));
                case "turn" -> hand.turn(wish.getInt("side"));
                default -> reply.put("refused", line);
            }
        } catch (JSONException | IllegalStateException problem) {
            return new JSONObject(java.util.Map.of("refused", String.valueOf(problem)));
        }

        return reply;
    }
}
