package org.rustreader.app;

import android.app.Activity;
import android.app.Instrumentation;
import android.content.Intent;
import android.content.SharedPreferences;
import android.net.Uri;
import android.os.Bundle;
import android.os.SystemClock;
import android.view.View;
import android.view.ViewGroup;
import android.widget.TextView;
import java.io.File;
import java.util.Locale;
import java.util.concurrent.atomic.AtomicReference;

// Time actual layout and decoded illustrations through the installed EPUB reader.
public final class EpubBenchmark extends Instrumentation {
  private ReaderActivity activity;
  private ReadingPage surface;
  private TextView status;
  private Uri uri;
  private final StringBuilder rows = new StringBuilder();

  @Override
  public void onCreate(Bundle args) {
    super.onCreate(args);
    start();
  }

  @Override
  public void onStart() {
    Bundle result = new Bundle();
    try {
      File file = new File(getTargetContext().getExternalFilesDir(null), "benchmark.epub");
      if (!file.isFile())
        throw new IllegalStateException("Stage benchmark.epub in the app's external files");
      uri = Uri.fromFile(file);
      SharedPreferences prefs = Positions.app(getTargetContext());
      String previous = prefs.getString("last", null);
      try {
        for (int trial = 1; trial <= 3; trial++) {
          SharedPreferences.Editor legacy =
              getTargetContext().getSharedPreferences("reader", 0).edit();
          for (String field : new String[] {"spine", "offset", "figure", "font"})
            legacy.remove(uri + "#" + field);
          legacy.commit();
          SharedPreferences.Editor reset =
              Positions.book(getTargetContext(), uri.toString()).edit();
          for (String field : new String[] {"spine", "offset", "figure", "font"})
            reset.remove(field);
          reset.commit();
          trial(trial);
        }
      } finally {
        if (previous == null) prefs.edit().remove("last").commit();
        else prefs.edit().putString("last", previous).commit();
      }
      result.putString("timings", rows.toString());
      finish(Activity.RESULT_OK, result);
    } catch (Throwable e) {
      result.putString("error", android.util.Log.getStackTraceString(e));
      finish(Activity.RESULT_CANCELED, result);
    }
  }

  private void trial(int trial) {
    long start = System.nanoTime();
    launch();
    String location = awaitChange(null);
    record(trial, "open", start);
    start = System.nanoTime();
    for (int i = 1; i < 20; i++) {
      runOnMainSync(() -> activity.turn(true));
      location = awaitChange(location);
    }
    record(trial, "to20", start);
    String position = saved();
    start = System.nanoTime();
    runOnMainSync(() -> activity.setFontSize(28));
    awaitChange(null);
    record(trial, "reflow", start);
    if (!saved().equals(position)) throw new AssertionError("Reflow moved the reading anchor");
    close();
    start = System.nanoTime();
    launch();
    awaitChange(null);
    record(trial, "resume", start);
    if (!saved().equals(position)) throw new AssertionError("Resume moved the reading anchor");
    close();
  }

  private void launch() {
    activity =
        (ReaderActivity)
            startActivitySync(
                new Intent(getTargetContext(), ReaderActivity.class)
                    .setData(uri)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
    surface = null;
    status = null;
    runOnMainSync(() -> scan(activity.getWindow().getDecorView()));
    if (surface == null || status == null) throw new AssertionError("Missing EPUB reading surface");
  }

  private void scan(View view) {
    if (view instanceof ReadingPage) surface = (ReadingPage) view;
    if (view.getClass() == TextView.class) status = (TextView) view;
    if (view instanceof ViewGroup) {
      ViewGroup group = (ViewGroup) view;
      for (int i = 0; i < group.getChildCount(); i++) scan(group.getChildAt(i));
    }
  }

  private String saved() {
    SharedPreferences p = Positions.book(getTargetContext(), uri.toString());
    return p.getString("spine", "?") + "/" + p.getInt("offset", -1) + "/" + p.getInt("figure", -2);
  }

  private String awaitChange(String previous) {
    long end = SystemClock.uptimeMillis() + 30000;
    AtomicReference<String> current = new AtomicReference<>();
    while (SystemClock.uptimeMillis() < end) {
      runOnMainSync(
          () -> {
            String progress = status.getText().toString();
            if (progress.startsWith("Chapter ") && surface.getContentDescription() != null) {
              current.set(progress + "/" + surface.anchor() + "/" + surface.figure());
            }
          });
      if (current.get() != null && !current.get().equals(previous)) return current.get();
      SystemClock.sleep(5);
    }
    throw new AssertionError("No readable page after " + previous);
  }

  private void close() {
    ReaderActivity closing = activity;
    runOnMainSync(closing::finish);
    long end = SystemClock.uptimeMillis() + 10000;
    while (SystemClock.uptimeMillis() < end) {
      java.util.concurrent.atomic.AtomicBoolean done =
          new java.util.concurrent.atomic.AtomicBoolean();
      runOnMainSync(() -> done.set(closing.isDestroyed()));
      if (done.get()) return;
      SystemClock.sleep(10);
    }
    throw new AssertionError("Activity did not close");
  }

  private void record(int trial, String operation, long start) {
    rows.append(
        String.format(
            Locale.ROOT, "%d,%s,%.3f\n", trial, operation, (System.nanoTime() - start) / 1e6));
  }
}
