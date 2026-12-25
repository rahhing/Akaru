package app.akaru.mobile;

import android.content.BroadcastReceiver;
import android.content.ComponentCallbacks2;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.res.Configuration;
import android.net.ConnectivityManager;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.os.Build;
import android.os.PowerManager;
import android.util.Log;

final class DeviceState extends BroadcastReceiver implements ComponentCallbacks2 {
    private static DeviceState following;

    private final ConnectivityManager connections;
    private final PowerManager power;

    private boolean hearsOfNetworks;
    private boolean isCutOff;

    private DeviceState(Context context) {
        connections = context.getSystemService(ConnectivityManager.class);
        power = context.getSystemService(PowerManager.class);
        isCutOff = connections.getActiveNetwork() == null;
    }

    static synchronized void follow(Context activity) {
        if (following != null) {
            return;
        }

        Context app = activity.getApplicationContext();
        IntentFilter changes = new IntentFilter(PowerManager.ACTION_POWER_SAVE_MODE_CHANGED);

        changes.addAction(ConnectivityManager.ACTION_RESTRICT_BACKGROUND_CHANGED);

        following = new DeviceState(app);
        app.registerReceiver(following, changes);
        app.registerComponentCallbacks(following);
        following.followNetworks();

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            Warmth.follow(following.power);
        }

        savesPower(following.power.isPowerSaveMode());
        following.tellNetwork();
    }

    static synchronized void lookAgain() {
        if (following != null && !following.hearsOfNetworks) {
            following.tellNetwork();
        }
    }

    private void followNetworks() {
        try {
            connections.registerDefaultNetworkCallback(new Networks());
            hearsOfNetworks = true;
        } catch (SecurityException refused) {
            isCutOff = false;
            Log.w("Akaru", "Android does not tell about networks", refused);
        }
    }

    @Override
    public void onReceive(Context context, Intent change) {
        savesPower(power.isPowerSaveMode());
        tellNetwork();
    }

    @Override
    @SuppressWarnings("deprecation")
    public void onTrimMemory(int level) {
        if (level >= TRIM_MEMORY_RUNNING_LOW && level != TRIM_MEMORY_UI_HIDDEN) {
            runsShortOfMemory();
        }
    }

    @Override
    @SuppressWarnings("deprecation")
    public void onLowMemory() {
        runsShortOfMemory();
    }

    @Override
    public void onConfigurationChanged(Configuration configuration) {
    }

    private synchronized void tellNetwork() {
        if (isCutOff) {
            losesNetwork();
        } else {
            tellNetwork(connections.isActiveNetworkMetered());
        }
    }

    private void tellNetwork(boolean metered) {
        int saver = connections.getRestrictBackgroundStatus();
        boolean spares = saver == ConnectivityManager.RESTRICT_BACKGROUND_STATUS_ENABLED;

        usesNetwork(metered, metered && spares);
    }

    private synchronized void useNetwork(boolean metered) {
        isCutOff = false;
        tellNetwork(metered);
    }

    private synchronized void loseNetwork() {
        isCutOff = true;
        losesNetwork();
    }

    static native void savesPower(boolean saving);

    static native void runsHot(boolean hot);

    static native void losesNetwork();

    static native void usesNetwork(boolean metered, boolean lowData);

    static native void runsShortOfMemory();

    private final class Networks extends ConnectivityManager.NetworkCallback {
        @Override
        public void onCapabilitiesChanged(Network network, NetworkCapabilities abilities) {
            useNetwork(!abilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED));
        }

        @Override
        public void onLost(Network network) {
            loseNetwork();
        }
    }

    private static final class Warmth implements PowerManager.OnThermalStatusChangedListener {
        static void follow(PowerManager power) {
            Warmth warmth = new Warmth();

            power.addThermalStatusListener(warmth);
            warmth.onThermalStatusChanged(power.getCurrentThermalStatus());
        }

        @Override
        public void onThermalStatusChanged(int status) {
            runsHot(status >= PowerManager.THERMAL_STATUS_MODERATE);
        }
    }
}
