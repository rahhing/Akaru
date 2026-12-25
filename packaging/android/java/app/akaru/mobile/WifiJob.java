package app.akaru.mobile;

import android.app.job.JobInfo;
import android.app.job.JobParameters;
import android.app.job.JobScheduler;
import android.app.job.JobService;
import android.content.ComponentName;
import android.content.Context;
import android.os.Handler;
import android.os.Looper;
import android.os.PersistableBundle;

public final class WifiJob extends JobService {
    private static final int JOB = 1;
    private static final String WITHOUT_AKARU = "without Akaru";
    private static final Handler MAIN = new Handler(Looper.getMainLooper());

    private static boolean followed;
    private static WifiJob running;
    private static JobParameters held;

    static void schedule(Context context, long wait, boolean anyNetwork, String withoutAkaru) {
        PersistableBundle words = new PersistableBundle();
        words.putString(WITHOUT_AKARU, withoutAkaru);

        JobInfo.Builder plan = new JobInfo.Builder(JOB, new ComponentName(context, WifiJob.class))
                .setRequiredNetworkType(
                        anyNetwork ? JobInfo.NETWORK_TYPE_ANY : JobInfo.NETWORK_TYPE_UNMETERED)
                .setExtras(words);

        if (wait > 0) {
            plan.setMinimumLatency(wait);
        }

        JobInfo job = plan.build();

        MAIN.post(() -> {
            followed = true;
            jobs(context).schedule(job);
        });
    }

    static void cancel(Context context) {
        MAIN.post(() -> jobs(context).cancel(JOB));
    }

    static void finish(boolean again) {
        MAIN.post(() -> {
            if (running != null) {
                running.jobFinished(held, again);
                forget();
            }
        });
    }

    private static JobScheduler jobs(Context context) {
        return context.getSystemService(JobScheduler.class);
    }

    private static void forget() {
        running = null;
        held = null;
    }

    @Override
    public boolean onStartJob(JobParameters job) {
        if (!followed) {
            DownloadService.askToOpenAkaru(this, job.getExtras().getString(WITHOUT_AKARU));
            return false;
        }

        running = this;
        held = job;
        DownloadService.asked(DownloadService.JOB_BEGAN);
        return true;
    }

    @Override
    public boolean onStopJob(JobParameters job) {
        forget();
        DownloadService.asked(DownloadService.JOB_STOPPED);
        return true;
    }
}
