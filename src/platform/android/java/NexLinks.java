package io.github.jramirez_codes.nex;

import android.app.Activity;
import android.app.ActivityManager;
import android.app.Application;
import android.content.Intent;
import android.os.Bundle;
import android.util.Log;
import android.view.ViewTreeObserver;

/**
 * Hands the nex:// links nex is opened with to native code (`opened`).
 *
 * Cold start: the activity's own intent is the link (`getIntent`). Warm start: NativeActivity
 * ignores `onNewIntent` (it doesn't even call `setIntent`), and the APK can't hold a Java
 * subclass of it. The task's `baseIntent` (`AppTask.getTaskInfo`, public API) is read when the
 * activity resumes and when its window regains focus, and its link handed over when it differs
 * from the last one seen. NOTE: a phone test showed that a new intent delivered to the running
 * activity of a task started from the launcher does NOT change the task's `baseIntent`, so a
 * warm link isn't seen that way: a reliable warm path needs another route (see PR 282). Every
 * link seen or dropped, and why, is logged under the tag `nex`.
 *
 * Known limit: the same link tapped twice in a row while nex runs only opens the first time,
 * because the task's intent doesn't change.
 *
 * The first link, when `install` runs, comes from the activity's own intent and the task's. A
 * task link other than the activity's own is newer (tapped after nex's process died, which
 * restores the activity's original intent): that one is handed over, not the stale one.
 * Otherwise the activity's own link is. A reopen from recents opens nothing, whatever link the
 * task last carried. A recreated activity replaces the old one's lifecycle callback.
 *
 * Known limit: after Android killed nex's process, opening nex from the launcher recreates the
 * activity with the link it was first started with, which opens that agent again (nothing tells
 * such a relaunch from a new tap of the same link).
 */
public final class NexLinks {
    private NexLinks() {}

    /** A nex:// link nex was opened with. Called on any thread. */
    static native void opened(String uri);

    /** The log tag nex's own messages use (`adb logcat -s nex`). */
    private static final String TAG = "nex";

    /** The task's link as last seen (may be null). */
    private static String last;
    /** The lifecycle callback of the latest install, replaced when the activity is recreated. */
    private static Application.ActivityLifecycleCallbacks callbacks;

    /** Reads the cold-start link and starts watching for later ones. */
    public static void install(final Activity activity) {
        try {
            Intent intent = activity.getIntent();
            String root = link(intent);
            boolean fromHistory = intent != null && (intent.getFlags() & Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) != 0;
            String task = taskLink(activity);
            // A reopen from recents (the only launch that sets FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY)
            // is no new tap and opens nothing, whatever link the task last carried. Otherwise a
            // task link other than the activity's own is newer (tapped after the process died,
            // which brings back the activity's original intent): that one, not the stale one.
            String first = fromHistory ? null : (task != null && !task.equals(root) ? task : root);
            last = task;
            Log.i(TAG, "links: start: activity " + describe(intent) + ", task link " + task
                + (fromHistory ? ", reopened from recents: no link" : first != null ? ", opening " + first : ", no link"));
            if (first != null) {
                opened(first);
            }
            if (callbacks != null) {
                activity.getApplication().unregisterActivityLifecycleCallbacks(callbacks);
            }
            callbacks = new Application.ActivityLifecycleCallbacks() {
                @Override public void onActivityCreated(Activity a, Bundle state) {}
                @Override public void onActivityStarted(Activity a) {}
                @Override public void onActivityResumed(Activity a) {
                    if (a == activity) {
                        check(activity, "resumed");
                    }
                }
                @Override public void onActivityPaused(Activity a) {}
                @Override public void onActivityStopped(Activity a) {}
                @Override public void onActivitySaveInstanceState(Activity a, Bundle state) {}
                @Override public void onActivityDestroyed(Activity a) {}
            };
            activity.getApplication().registerActivityLifecycleCallbacks(callbacks);
            activity.runOnUiThread(new Runnable() {
                @Override public void run() {
                    try {
                        activity.getWindow().getDecorView().getViewTreeObserver()
                            .addOnWindowFocusChangeListener(new ViewTreeObserver.OnWindowFocusChangeListener() {
                                @Override public void onWindowFocusChanged(boolean hasFocus) {
                                    if (hasFocus) {
                                        check(activity, "focus");
                                    }
                                }
                            });
                    } catch (RuntimeException e) {
                        Log.w(TAG, "links: " + e);
                    }
                }
            });
        } catch (RuntimeException e) {
            Log.w(TAG, "links: " + e);
        }
    }

    /** Hands over the task's link if it changed since the last look (`why`: what prompted
     *  the look, for the log). */
    static void check(Activity activity, String why) {
        try {
            String now = taskLink(activity);
            if (now == null) {
                Log.i(TAG, "links: " + why + ": the task has no link (activity " + describe(activity.getIntent()) + ")");
            } else if (now.equals(last)) {
                Log.i(TAG, "links: " + why + ": the task's link is the one already seen, dropped: " + now);
            } else {
                Log.i(TAG, "links: " + why + ": opening the task's link " + now);
                opened(now);
            }
            last = now;
        } catch (RuntimeException e) {
            Log.w(TAG, "links: " + e);
        }
    }

    /** The nex:// link in the base intent of this activity's task, or null. */
    private static String taskLink(Activity activity) {
        ActivityManager am = activity.getSystemService(ActivityManager.class);
        if (am == null) {
            return null;
        }
        for (ActivityManager.AppTask t : am.getAppTasks()) {
            ActivityManager.RecentTaskInfo info = t.getTaskInfo();
            if (info.id == activity.getTaskId()) {
                Log.i(TAG, "links: task " + info.id + " base intent " + describe(info.baseIntent));
                return link(info.baseIntent);
            }
        }
        Log.i(TAG, "links: no task " + activity.getTaskId() + " among the app's tasks");
        return null;
    }

    /** An intent as the log shows it: action, data and flags. */
    private static String describe(Intent intent) {
        if (intent == null) {
            return "(none)";
        }
        return "{" + intent.getAction() + " " + intent.getData() + " flags=0x" + Integer.toHexString(intent.getFlags()) + "}";
    }

    /** The nex:// link `intent` opens, or null if it isn't one. */
    private static String link(Intent intent) {
        if (intent == null || !Intent.ACTION_VIEW.equals(intent.getAction()) || intent.getData() == null) {
            return null;
        }
        String scheme = intent.getData().getScheme();
        if (scheme == null || !scheme.equalsIgnoreCase("nex")) {
            return null;
        }
        return intent.getData().toString();
    }
}
