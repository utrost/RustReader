package org.rustreader.app;

import android.app.Activity;
import android.app.AlertDialog;
import android.os.Handler;
import android.os.Looper;
import java.util.function.IntPredicate;

/** Native extraction reports a one-based section. Only longer ranges need a dialog. */
final class RangeProgress implements IntPredicate {
  private final Activity activity;
  private final String unit;
  private final int first, last;
  private final Handler handler = new Handler(Looper.getMainLooper());
  private volatile int section;
  private volatile boolean cancelled;
  private AlertDialog dialog;
  private final Runnable update = this::update;

  RangeProgress(Activity activity, boolean pdf, int first, int last) {
    this.activity = activity;
    this.unit = pdf ? "Page" : "Chapter";
    this.first = this.section = first;
    this.last = last;
    handler.postDelayed(update, 350);
  }

  public boolean test(int current) {
    section = current;
    return !cancelled;
  }

  private void update() {
    if (cancelled || activity.isFinishing() || activity.isDestroyed()) return;
    if (dialog == null) {
      show();
      return;
    }
    dialog.setMessage(SectionRange.progress(unit, first, section, last));
    handler.postDelayed(update, 175);
  }

  void show() {
    handler.removeCallbacks(update);
    if (cancelled || activity.isFinishing() || activity.isDestroyed()) return;
    if (dialog == null) {
      dialog =
          new AlertDialog.Builder(activity)
              .setTitle("Preparing text")
              .setNegativeButton("Cancel", (d, w) -> cancel())
              .setPositiveButton("Keep reading", (d, w) -> handler.removeCallbacks(update))
              .setOnCancelListener(d -> cancel())
              .create();
    }
    dialog.setMessage(SectionRange.progress(unit, first, section, last));
    dialog.show();
    handler.postDelayed(update, 175);
  }

  void cancel() {
    cancelled = true;
    finish();
  }

  /** Called on the UI thread, immediately before displaying the result. */
  boolean finish() {
    handler.removeCallbacks(update);
    if (dialog != null) {
      dialog.dismiss();
      dialog = null;
    }
    return !cancelled && !activity.isFinishing() && !activity.isDestroyed();
  }
}
