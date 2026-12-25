package app.akaru.mobile;

import android.app.job.JobInfo;
import android.app.job.JobParameters;
import android.app.job.JobScheduler;
import android.app.job.JobService;
import android.content.ComponentName;
import android.content.Context;
import android.os.Handler;
import android.os.Looper;

public final class WifiJob extends JobService {
    private static final int JOB = 1;
    private static final Handler MAIN = new Handler(Looper.getMainLooper());

    private static boolean followed;
    private static WifiJob running;
    private static JobParameters held;

    static void schedule(Context context) {
        JobInfo job = new JobInfo.Builder(JOB, new ComponentName(context, WifiJob.class))
                .setRequiredNetworkType(JobInfo.NETWORK_TYPE_UNMETERED)
                .build();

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
            DownloadService.askToOpenAkaru(this);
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
