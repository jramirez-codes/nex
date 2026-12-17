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
 * subclass of it. But when Android delivers a new intent to the root activity of a singleTask
 * task, it also makes that intent the task's identity, so the task's `baseIntent`
 * (`AppTask.getTaskInfo`, public API) then carries the new link. It is read when the activity
 * resumes and when its window regains focus (a link from the notification shade while nex
 * stays resumed), and handed over when it differs from the last one seen.
 *
 * Known limit: the same link tapped twice in a row while nex runs only opens the first time,
 * because the task's intent doesn't change.
 *
 * The first link, when `install` runs, comes from the activity's own intent and the task's. A
 * task link other than the activity's own is newer (tapped after nex's process died, which
 * restores the activity's original intent): that one is handed over, not the stale one.
 * Otherwise the activity's own link is. A reopen from recents opens nothing, even when the
 * task's last link came while nex ran after it was started from its icon (the activity's own
 * intent is then the launcher's). A recreated activity replaces the old one's lifecycle callback.
 *
 * Known limit: after Android killed nex's process, opening nex from the launcher recreates the
 * activity with the link it was first started with, which opens that agent again (nothing tells
 * such a relaunch from a new tap of the same link).
 */
public final class NexLinks {
    private NexLinks() {}

    /** A nex:// link nex was opened with. Called on any thread. */
    static native void opened(String uri);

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
            // A task link other than the activity's own is newer, tapped after the process died.
            boolean newer = task != null && !task.equals(root);
            // A reopen from recents is no new tap and opens nothing, whatever link the task last
            // carried: started from the icon and then linked while running, the activity's own
            // intent is the launcher's (no link) while the task's is the last link. The one
            // exception: an activity whose own intent is a link, relaunched from recents, whose
            // task got a newer link after the process died.
            String first = fromHistory ? (root != null && newer ? task : null) : (newer ? task : root);
            last = task;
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
                        check(activity);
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
                                        check(activity);
                                    }
                                }
                            });
                    } catch (RuntimeException e) {
                        Log.w("nex", "links: " + e);
                    }
                }
            });
        } catch (RuntimeException e) {
            Log.w("nex", "links: " + e);
        }
    }

    /** Hands over the task's link if it changed since the last look. */
    static void check(Activity activity) {
        try {
            String now = taskLink(activity);
            if (now != null && !now.equals(last)) {
                opened(now);
            }
            last = now;
        } catch (RuntimeException e) {
            Log.w("nex", "links: " + e);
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
                return link(info.baseIntent);
            }
        }
        return null;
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
